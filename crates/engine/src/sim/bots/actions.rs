//! Bot action orchestration and core helpers: deterministic ordering, finite
//! cash/budget helpers, two-sided market makers, flippers and snipers using
//! real engine operations.

use std::collections::BTreeSet;

use domain::Wallet;

use super::{
    BotFirm, archetype_cadence, fnv1a_local, regime_risk_multiplier_bps,
    regime_spread_multiplier_bps,
};
use crate::market::OrderSide;
use crate::market::requests::OrderRequest;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    pub(crate) fn bot_sync_market_pre(&mut self, actor_id: &str) {
        let market = self
            .venue_accounts
            .accounts
            .get(actor_id)
            .map_or(0, |account| account.market_cents);
        self.market
            .actor_cash
            .insert(actor_id.to_string(), market.max(0));
    }

    pub(crate) fn bot_sync_market_post(&mut self, actor_id: &str) {
        let market = self.actor_cash(actor_id).max(0);
        if let Some(account) = self.venue_accounts.accounts.get_mut(actor_id) {
            account.market_cents = market;
        }
    }

    pub(crate) fn bot_inventory_value_cents(&self, actor_id: &str) -> i64 {
        let mut total = 0i64;
        for instance in self.inventory.instances.values() {
            if instance.owner_id == actor_id {
                total = total.saturating_add(
                    crate::vault::pricing::instance_value_cents(self, instance).max(1),
                );
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == actor_id && stack.qty > 0 {
                let unit = crate::vault::pricing::stack_unit_value_cents(self, &stack.sku).max(1);
                total = total.saturating_add(
                    unit.saturating_mul(i64::try_from(stack.qty).unwrap_or(i64::MAX)),
                );
            }
        }
        total
    }

    pub(crate) fn bot_order_escrow_cents(&self, actor_id: &str) -> i64 {
        self.market
            .orders
            .values()
            .filter(|order| {
                order.owner_id == actor_id
                    && order.status.is_open()
                    && order.kind == crate::market::OrderKind::Limit
                    && order.side == OrderSide::Buy
            })
            .map(|order| {
                order.escrow.cash_cents.max(
                    order
                        .price_cents
                        .unwrap_or(0)
                        .saturating_mul(i64::try_from(order.remaining_qty).unwrap_or(i64::MAX)),
                )
            })
            .fold(0i64, i64::saturating_add)
    }

    /// Accurate bot net worth using venue balances, open buy escrow, FVM of
    /// owned inventory, prediction marks and outstanding credit debt.
    #[must_use]
    pub fn bot_net_worth_cents(&self, actor_id: &str) -> i64 {
        let (market, vault) = self.bot_balances_cents(actor_id);
        let debt = self
            .credit
            .accounts
            .get(actor_id)
            .and_then(|account| account.loan.as_ref())
            .map_or(0, |loan| {
                loan.debt_cents()
                    .saturating_add(Self::credit_pending_interest(loan, self.world_time_ms))
            });
        market
            .saturating_add(vault)
            .saturating_add(self.bot_order_escrow_cents(actor_id))
            .saturating_add(self.bot_inventory_value_cents(actor_id))
            .saturating_add(self.prediction_position_value_cents(actor_id))
            .saturating_sub(debt)
    }

    pub(crate) fn bot_note_action(&mut self, firm_id: &str, tick_end_ms: i64) {
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.memory.last_action_tick =
                Some(u64::try_from(tick_end_ms / self.rules.tick_ms.max(1)).unwrap_or(0));
            bot.memory.observations = bot.memory.observations.saturating_add(1);
        }
        self.bots.total_actions = self.bots.total_actions.saturating_add(1);
    }

    pub(crate) fn bot_available_units(&self, actor_id: &str, sku: &str) -> u64 {
        let stackable = self.catalog.sku(sku).is_some_and(|meta| meta.stackable);
        self.available_units(actor_id, sku, stackable)
    }

    /// Places a non-crossing resting limit/iceberg order for a bot. Escrow
    /// enforces finite capital and inventory; explicit budget is checked by
    /// callers for taker actions.
    pub(crate) fn bot_place_resting(
        &mut self,
        firm_id: &str,
        request: &OrderRequest,
        now_ms: i64,
    ) -> bool {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !firm.is_active() {
            return false;
        }
        self.bot_sync_market_pre(&firm.actor_id);
        let outcome = self.place_order(&firm.actor_id, request, now_ms);
        self.bot_sync_market_post(&firm.actor_id);
        match outcome {
            Ok(outcome) => {
                let filled = !outcome.trades.is_empty();
                if filled {
                    let gross: i64 = outcome
                        .trades
                        .iter()
                        .map(|trade| trade.gross_cents)
                        .fold(0, i64::saturating_add);
                    if request.side == "buy" {
                        let _ = self.bot_charge_budget(firm_id, gross);
                    }
                    self.bot_note_action(firm_id, now_ms);
                }
                true
            }
            Err(_) => false,
        }
    }

    /// Taker IOC order with a strict weekly budget pre-check.
    pub(crate) fn bot_market_take(
        &mut self,
        firm_id: &str,
        side: &str,
        sku: &str,
        qty: u64,
        limit_price_cents: i64,
        now_ms: i64,
    ) -> bool {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !firm.is_active() || qty == 0 || limit_price_cents <= 0 {
            return false;
        }
        let qty_i64 = i64::try_from(qty).unwrap_or(i64::MAX);
        if side == "buy" {
            let required = limit_price_cents.saturating_mul(qty_i64);
            if required <= 0 || firm.weekly_budget_remaining() < required {
                return false;
            }
        }
        let request = OrderRequest {
            kind: "market".to_string(),
            side: side.to_string(),
            sku: sku.to_string(),
            qty: qty_i64,
            max_price_per_unit_cents: (side == "buy").then_some(limit_price_cents),
            min_price_per_unit_cents: (side == "sell").then_some(limit_price_cents),
            ..OrderRequest::default()
        };
        self.bot_sync_market_pre(&firm.actor_id);
        let outcome = self.place_order(&firm.actor_id, &request, now_ms);
        self.bot_sync_market_post(&firm.actor_id);
        match outcome {
            Ok(outcome) => {
                let filled_qty: u64 = outcome.trades.iter().map(|trade| trade.qty).sum();
                let gross: i64 = outcome
                    .trades
                    .iter()
                    .map(|trade| trade.gross_cents)
                    .fold(0, i64::saturating_add);
                if side == "buy" && filled_qty > 0 {
                    let _ = self.bot_charge_budget(firm_id, gross);
                }
                if filled_qty > 0 {
                    self.bot_note_action(firm_id, now_ms);
                    let _ = crate::progression::armory::earn_armory_xp(
                        self,
                        &firm.actor_id,
                        "trade",
                        crate::progression::armory::XP_MARKET_FILL,
                        now_ms,
                    );
                    true
                } else {
                    false
                }
            }
            Err(_) => false,
        }
    }

    pub(crate) fn bot_cancel_all_orders(&mut self, firm_id: &str, now_ms: i64) -> usize {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return 0;
        };
        self.bot_sync_market_pre(&firm.actor_id);
        let before = self
            .market
            .orders
            .values()
            .filter(|order| order.owner_id == firm.actor_id && order.status.is_open())
            .count();
        self.cancel_all_orders_for_owner(&firm.actor_id, now_ms);
        self.bot_sync_market_post(&firm.actor_id);
        before
    }

    pub(crate) fn bot_hot_skus(&self, limit: usize) -> Vec<String> {
        let mut out: BTreeSet<String> = BTreeSet::new();
        for promo in self.vault_active_promos() {
            out.insert(promo.sku);
        }
        for entry in self.tape.entries.iter().rev().take(40) {
            out.insert(entry.sku.clone());
        }
        for bot in self.bots.bots.values().filter(|bot| bot.is_active()) {
            for sku in bot.focus_skus.iter().take(2) {
                out.insert(sku.clone());
            }
        }
        for profile in self.profiles.iter().filter(|profile| !profile.retired) {
            for sku in &profile.watchlist {
                out.insert(sku.clone());
            }
        }
        let mut hot: Vec<String> = out.into_iter().collect();
        // Prefer active promos first then deterministic id order.
        let promo_skus: BTreeSet<String> = self
            .vault_active_promos()
            .into_iter()
            .map(|promo| promo.sku)
            .collect();
        hot.sort_by(|a, b| {
            promo_skus
                .contains(b)
                .cmp(&promo_skus.contains(a))
                .then_with(|| a.cmp(b))
        });
        hot.truncate(limit.max(1));
        hot
    }

    pub(crate) fn bot_buy_vault_sku(
        &mut self,
        firm_id: &str,
        sku: &str,
        qty: u64,
        now_ms: i64,
    ) -> bool {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !firm.is_active() || qty == 0 {
            return false;
        }
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return false;
        };
        let preview = crate::vault::CheckoutRequest {
            items: vec![if meta.stackable {
                crate::vault::CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(sku.to_string()),
                    qty: Some(qty),
                    expected_unit_price_cents: None,
                }
            } else {
                return false;
            }],
            expected_total_cents: None,
            accept_changed: true,
        };
        let Ok(quote) = crate::vault::pricing::sku_quote(self, sku, None) else {
            return false;
        };
        let total = quote
            .sale_cents
            .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        if total <= 0 || firm.weekly_budget_remaining() < total {
            return false;
        }
        match self.execute_checkout(&firm.actor_id, &preview, now_ms) {
            Ok(result) => {
                let _ = self.bot_charge_budget(firm_id, result.total_cents);
                let _ = self.bot_inventory_delta_after_trade(firm_id, &firm.actor_id, now_ms);
                true
            }
            Err(_) => false,
        }
    }

    pub(crate) fn bot_sell_vault_sku(
        &mut self,
        firm_id: &str,
        sku: &str,
        qty: u64,
        now_ms: i64,
    ) -> bool {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !firm.is_active() || qty == 0 {
            return false;
        }
        let request = crate::vault::BuybackRequest {
            items: vec![crate::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(sku.to_string()),
                qty: Some(qty),
            }],
        };
        if self.preview_buyback(&firm.actor_id, &request).is_err() {
            return false;
        }
        match self.execute_buyback(&firm.actor_id, &request, now_ms) {
            Ok(result) => {
                self.bot_note_action(firm_id, now_ms);
                if let Some(bot) = self.bots.bots.get_mut(firm_id) {
                    bot.realized_pnl_cents = bot.realized_pnl_cents.saturating_add(0);
                }
                let _ = result;
                true
            }
            Err(_) => false,
        }
    }

    pub(crate) fn bot_inventory_delta_after_trade(
        &mut self,
        firm_id: &str,
        actor_id: &str,
        now_ms: i64,
    ) -> bool {
        let _ = actor_id;
        self.bot_note_action(firm_id, now_ms);
        let _ = crate::progression::armory::earn_armory_xp(
            self,
            actor_id,
            "trade",
            crate::progression::armory::XP_VAULT_TRADE,
            now_ms,
        );
        true
    }

    /// Ensures bot Armory Pass and redemptions when credits are available.
    pub(crate) fn bot_armory_activity(&mut self, firm_id: &str, now_ms: i64) {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return;
        };
        if !firm.is_active() {
            return;
        }
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        let price = self.rules.armory.pass_price_cents.max(1);
        let active_passes = self.armory_state_for(&firm.actor_id).map_or(
            0,
            crate::progression::state::PlayerArmoryState::active_pass_count,
        );
        let max_passes = usize::from(self.rules.armory.max_active_passes.max(1));
        if active_passes < max_passes && balance >= price.saturating_add(5_000) {
            let _ = crate::progression::armory::buy_armory_pass(self, &firm.actor_id, now_ms);
        }
        let credits = self.armory_credits_for(&firm.actor_id);
        if credits <= 0 {
            return;
        }
        let rotation = crate::progression::armory::current_rotation_index(self);
        let mut offers = crate::progression::armory::armory_offers(self, rotation);
        offers.sort_by_key(|offer| (offer.cost_credits, offer.id.clone()));
        if let Some(offer) = offers
            .iter()
            .find(|offer| i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits)
        {
            let _ = crate::progression::armory::redeem_armory_offer(
                self,
                &firm.actor_id,
                &offer.id,
                now_ms,
            );
        }
    }

    /// Main per-tick bot actions entry point. Deterministic sorted ordering.
    pub fn on_sim_bots_actions(&mut self, tick_end_ms: i64) {
        let active_profiles = self.profiles.iter().any(|profile| !profile.retired);
        if !self.bots.initialized {
            if !active_profiles {
                return;
            }
            self.ensure_bots_initialized(tick_end_ms);
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        let hot = self.bot_hot_skus(24);
        self.bots.hot_skus.clone_from(&hot);
        let firm_ids: Vec<String> = self.bots.bots.keys().cloned().collect();
        for firm_id in firm_ids {
            let Some(firm) = self.bots.bots.get(&firm_id).cloned() else {
                continue;
            };
            if !firm.is_active() {
                continue;
            }
            self.bot_roll_week(&firm_id, tick_end_ms);
            let cadence = archetype_cadence(&firm.archetype).max(1);
            let offset =
                domain::rng::splitmix64(self.seed ^ fnv1a_local(firm_id.as_bytes())) % cadence;
            if !(tick_index + offset).is_multiple_of(cadence) {
                continue;
            }
            match firm.archetype.as_str() {
                "market_maker" => self.bot_market_maker(&firm, &hot, tick_end_ms),
                "flipper" => self.bot_flipper(&firm, &hot, tick_end_ms),
                "sniper" => self.bot_sniper(&firm, &hot, tick_end_ms),
                "collector_fund" => self.bot_collector(&firm, &hot, tick_end_ms),
                "whale" => self.bot_whale(&firm, &hot, tick_end_ms),
                "casual_cohort" => self.bot_casual(&firm, &hot, tick_end_ms),
                "unboxer_alchemist" => self.bot_unboxer(&firm, &hot, tick_end_ms),
                "analyst" => self.bot_analyst(&firm, tick_end_ms),
                _ => {}
            }
            if tick_index % 144 == offset % 144 {
                self.bot_armory_activity(&firm_id, tick_end_ms);
            }
            self.bot_compete_rivals(&firm_id, tick_end_ms);
        }
        let regime_label = self.sim_regime_label();
        for bot in self.bots.bots.values_mut() {
            bot.memory.last_regime.clone_from(&regime_label);
        }
        self.bots.last_tick_index = Some(tick_index);
    }

    /// Initial deterministic market-maker liquidity and collector interest.
    pub fn bots_seed_initial_liquidity(&mut self, now_ms: i64) {
        let ids: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
            .map(|bot| bot.id.clone())
            .collect();
        for firm_id in ids {
            let Some(firm) = self.bots.bots.get(&firm_id).cloned() else {
                continue;
            };
            self.bot_market_maker(&firm, &firm.focus_skus.clone(), now_ms);
        }
        let collectors: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.archetype == "collector_fund")
            .map(|bot| bot.id.clone())
            .collect();
        for firm_id in collectors.into_iter().take(2) {
            self.bot_collector_initial_wanted(&firm_id, now_ms);
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_market_maker(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        self.bot_cancel_all_orders(&firm.id, now_ms);
        let regime = self.sim_regime_label();
        let spread_mult = regime_spread_multiplier_bps(&regime);
        let risk_mult = regime_risk_multiplier_bps(&regime);
        let mut skus: Vec<String> = firm.focus_skus.iter().take(4).cloned().collect();
        if skus.is_empty() {
            skus = hot.iter().take(4).cloned().collect();
        }
        let volatility = self.bots.regime.metrics.volatility_bps;
        for sku in skus {
            let Ok(quote) = self.quote(&sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let some_meta = self.catalog.sku(&sku).cloned();
            let Some(meta) = some_meta else {
                continue;
            };
            let stackable = meta.stackable;
            let spread_base: i64 = (150_i64)
                .saturating_add(i64::from(firm.capital_tier) * 60)
                .saturating_add((volatility / 8).clamp(0, 600));
            let spread = mul_div_sat(spread_base, spread_mult, 10_000).clamp(60, 3_500);
            let owned = if stackable {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| stack.owner_id == firm.actor_id && stack.sku == sku)
                    .map(|stack| stack.qty)
                    .sum::<u64>()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == firm.actor_id && instance.sku == sku)
                    .count() as u64
            };
            let target_units = if stackable { 6 } else { 2 };
            let skew = (-(i64::try_from(owned).unwrap_or(0) - target_units) * 120).clamp(-450, 450);
            let mut bid =
                mul_div_sat(fvm, (10_000 - spread + skew).clamp(1_000, 11_500), 10_000).max(1);
            let mut ask = mul_div_sat(fvm, (10_000 + spread + skew).clamp(1_000, 19_000), 10_000)
                .max(bid + 1);
            // Never cross the current public book.
            if let Some(best_ask) = quote.best_ask_cents {
                bid = bid.min(best_ask.saturating_sub(1).max(1));
            }
            if let Some(best_bid) = quote.best_bid_cents {
                ask = ask.max(best_bid.saturating_add(1));
            }
            if ask <= bid {
                ask = bid.saturating_add(1);
            }
            let base_qty = if stackable {
                (1 + i64::from(firm.capital_tier) / 2).clamp(1, 4)
            } else {
                1
            };
            let qty = (base_qty * risk_mult / 10_000).max(1);
            let qty_u64 = u64::try_from(qty).unwrap_or(1);
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            let buy_notional = bid.saturating_mul(qty);
            if risk_mult >= 6_500 && cash >= buy_notional.saturating_mul(2).max(100) {
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: sku.clone(),
                    price_cents: Some(bid),
                    qty,
                    ..OrderRequest::default()
                };
                let _ = self.bot_place_resting(&firm.id, &request, now_ms);
            }
            let available = self.bot_available_units(&firm.actor_id, &sku);
            if available >= qty_u64 {
                let use_iceberg = stackable
                    && qty_u64 >= 2
                    && firm.capital_tier >= 3
                    && (u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0)
                        + fnv1a_local(sku.as_bytes()))
                    .is_multiple_of(5);
                let request = if use_iceberg {
                    OrderRequest {
                        kind: "iceberg".to_string(),
                        side: "sell".to_string(),
                        sku: sku.clone(),
                        price_cents: Some(ask),
                        qty,
                        tip_qty: Some((qty / 2).max(1)),
                        ..OrderRequest::default()
                    }
                } else {
                    OrderRequest {
                        kind: "limit".to_string(),
                        side: "sell".to_string(),
                        sku: sku.clone(),
                        price_cents: Some(ask),
                        qty,
                        ..OrderRequest::default()
                    }
                };
                let _ = self.bot_place_resting(&firm.id, &request, now_ms);
            }
        }
    }

    pub(crate) fn bot_flipper(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let regime = self.sim_regime_label();
        let risk_mult = regime_risk_multiplier_bps(&regime);
        let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
        let mut candidates: Vec<String> = firm.focus_skus.iter().take(3).cloned().collect();
        for sku in hot.iter().take(3) {
            if !candidates.contains(sku) {
                candidates.push(sku.clone());
            }
        }
        let mut bought = 0usize;
        for sku in &candidates {
            if bought >= 2 {
                break;
            }
            let Ok(quote) = self.quote(sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let Some(ask) = quote.best_ask_cents else {
                continue;
            };
            let discount_bps = mul_div_sat(600, risk_mult, 10_000).max(150);
            let max_buy_price = mul_div_sat(fvm, 10_000 - discount_bps, 10_000).max(1);
            if ask <= max_buy_price && cash >= ask.saturating_mul(2) {
                let qty = if self.catalog.sku(sku).is_some_and(|m| m.stackable) {
                    2
                } else {
                    1
                };
                let limit = max_buy_price.min(ask.saturating_add(1));
                if self.bot_market_take(&firm.id, "buy", sku, qty, limit, now_ms) {
                    bought += 1;
                }
            }
        }
        // Buy active Vault promos when discounted enough.
        let promos = self.vault_active_promos();
        for promo in promos.iter().take(3) {
            if bought >= 2 {
                break;
            }
            let Some(meta) = self.catalog.sku(&promo.sku).cloned() else {
                continue;
            };
            if !meta.stackable {
                continue;
            }
            let Ok(quote) = crate::vault::pricing::sku_quote(self, &promo.sku, None) else {
                continue;
            };
            let fvm = self.sku_fvm_cents(&promo.sku).max(1);
            if quote.sale_cents < mul_div_sat(fvm, 9_200, 10_000) {
                let qty = promo.remaining().clamp(1, 3);
                if self.bot_buy_vault_sku(&firm.id, &promo.sku, qty, now_ms) {
                    bought += 1;
                }
            }
        }
        // Relist unlocked inventory with a target margin.
        let mut listed = 0usize;
        for sku in &candidates {
            if listed >= 2 {
                break;
            }
            let available = self.bot_available_units(&firm.actor_id, sku);
            if available == 0 {
                continue;
            }
            let has_sell = self.market.orders.values().any(|order| {
                order.owner_id == firm.actor_id
                    && order.sku == *sku
                    && order.side == OrderSide::Sell
                    && order.status.is_open()
            });
            if has_sell {
                continue;
            }
            let Ok(quote) = self.quote(sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let target = mul_div_sat(fvm, 11_500, 10_000).max(1);
            let qty = if self.catalog.sku(sku).is_some_and(|m| m.stackable) {
                available.min(2)
            } else {
                1
            };
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(target),
                qty: i64::try_from(qty).unwrap_or(1),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
    }

    pub(crate) fn bot_sniper(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let regime = self.sim_regime_label();
        let risk_mult = regime_risk_multiplier_bps(&regime);
        let mut candidates: Vec<String> = firm.focus_skus.iter().take(3).cloned().collect();
        for sku in hot.iter().take(4) {
            if !candidates.contains(sku) {
                candidates.push(sku.clone());
            }
        }
        let mut bought = 0usize;
        for sku in &candidates {
            if bought >= 2 {
                break;
            }
            let Ok(quote) = self.quote(sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let Some(ask) = quote.best_ask_cents else {
                continue;
            };
            let edge_bps = mul_div_sat(900, risk_mult, 10_000).max(300);
            let threshold = mul_div_sat(fvm, 10_000 - edge_bps, 10_000).max(1);
            if ask <= threshold {
                let qty = 1;
                if self.bot_market_take(&firm.id, "buy", sku, qty, ask.saturating_add(1), now_ms) {
                    bought += 1;
                }
            }
        }
        if bought == 0 {
            // Snag limited Vault promo stock.
            let promos = self.vault_active_promos();
            for promo in promos.iter().take(2) {
                let Some(meta) = self.catalog.sku(&promo.sku).cloned() else {
                    continue;
                };
                if !meta.stackable {
                    continue;
                }
                let Ok(quote) = crate::vault::pricing::sku_quote(self, &promo.sku, None) else {
                    continue;
                };
                let fvm = self.sku_fvm_cents(&promo.sku).max(1);
                if quote.sale_cents <= mul_div_sat(fvm, 9_000, 10_000) {
                    let qty = promo.remaining().clamp(1, 2);
                    if self.bot_buy_vault_sku(&firm.id, &promo.sku, qty, now_ms) {
                        break;
                    }
                }
            }
        }
    }
}
