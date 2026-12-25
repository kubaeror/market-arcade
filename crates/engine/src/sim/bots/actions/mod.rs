//! Bot action orchestration and core helpers: deterministic ordering, finite
//! cash/budget helpers, two-sided market makers, flippers and snipers using
//! real engine operations.

use domain::enums::TradePlatform;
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
        // Venue accounts are canonical for bots. If a legacy snapshot/test
        // only populated the matching mirror, adopt it into the account.
        if let Some(account) = self.venue_accounts.accounts.get(actor_id) {
            let market = account.market_cents.max(0);
            self.market.actor_cash.insert(actor_id.to_string(), market);
        } else if let Some(market) = self.market.actor_cash.get(actor_id).copied() {
            self.ensure_venue_account(actor_id);
            if let Some(account) = self.venue_accounts.accounts.get_mut(actor_id) {
                account.market_cents = market.max(0);
            }
        }
    }

    pub(crate) fn bot_sync_market_post(&mut self, actor_id: &str) {
        // `credit_seller`/matching adjust both sources via adjust_actor_cash;
        // persist the actual credited mirror value into the venue account.
        let market = self.actor_cash(actor_id).max(0);
        if let Some(account) = self.venue_accounts.accounts.get_mut(actor_id) {
            account.market_cents = market;
        }
        self.market.actor_cash.insert(actor_id.to_string(), market);
    }

    pub(crate) fn bot_inventory_value_cents(&self, actor_id: &str) -> i64 {
        let mut total = 0i64;
        let owned_instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(ids) = self.indexed_owned_instance_ids(actor_id) {
                ids.filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == actor_id)
                    .collect()
            };
        for instance in owned_instances {
            total = total.saturating_add(
                crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1),
            );
        }
        let owned_stacks: Vec<&crate::inventory::ItemStack> =
            if let Some(ids) = self.indexed_owned_stack_ids(actor_id) {
                ids.filter_map(|id| self.inventory.stacks.get(id)).collect()
            } else {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| stack.owner_id == actor_id)
                    .collect()
            };
        for stack in owned_stacks {
            if stack.qty > 0 {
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
        self.available_units_for(TradePlatform::Market, actor_id, sku, stackable)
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
        let is_buy = request.side == "buy";
        let mut request = request.clone();
        if is_buy && let Some(price) = request.price_cents {
            let capped = self.bot_promo_aware_max_buy_price(&request.sku, price);
            if capped <= 0 {
                return false;
            }
            request.price_cents = Some(capped);
        }
        let order_charge = if is_buy {
            request
                .price_cents
                .unwrap_or(0)
                .max(0)
                .saturating_mul(request.qty.max(0))
        } else {
            0
        };
        if is_buy {
            let remaining = self.bot_budget_remaining_fresh(firm_id, now_ms);
            if order_charge <= 0 || remaining < order_charge {
                return false;
            }
            if !self.bot_charge_budget(firm_id, order_charge) {
                return false;
            }
        }
        self.bot_sync_market_pre(&firm.actor_id);
        let outcome = self.place_order(&firm.actor_id, &request, now_ms);
        self.bot_sync_market_post(&firm.actor_id);
        if let Ok(outcome) = outcome {
            if is_buy {
                let week = crate::progression::time::week_index(now_ms);
                if let Some(order) = self.market.orders.get_mut(&outcome.order.id) {
                    order.budget_charged_cents = order_charge;
                    order.budget_week = week;
                }
            }
            self.bot_book_cache_note_placed(&outcome.order.id);
            self.bot_book_cache_note_trades(&outcome.trades);
            if !outcome.trades.is_empty() {
                self.bot_note_action(firm_id, now_ms);
            }
            true
        } else {
            if is_buy {
                self.bot_refund_budget(firm_id, order_charge);
            }
            false
        }
    }

    /// Caps bot buy prices at the active Vault promo sale price so bots never
    /// pay more for a SKU than the storefront's own promo quote (suppresses
    /// guaranteed promo→market/wanted flips while promos remain attractive).
    pub(crate) fn bot_promo_aware_max_buy_price(&self, sku: &str, desired_max_cents: i64) -> i64 {
        self.promo_aware_max_buy_price(sku, desired_max_cents)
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
        let limit_price_cents = if side == "buy" {
            self.bot_promo_aware_max_buy_price(sku, limit_price_cents)
        } else {
            limit_price_cents
        };
        if limit_price_cents <= 0 {
            return false;
        }
        let qty_i64 = i64::try_from(qty).unwrap_or(i64::MAX);
        let required = if side == "buy" {
            let required = limit_price_cents.saturating_mul(qty_i64);
            let remaining = self.bot_budget_remaining_fresh(firm_id, now_ms);
            if required <= 0 || remaining < required {
                return false;
            }
            if !self.bot_charge_budget(firm_id, required) {
                return false;
            }
            required
        } else {
            0
        };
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
        if let Ok(outcome) = outcome {
            self.bot_book_cache_invalidate_sku(sku);
            self.bot_book_cache_note_trades(&outcome.trades);
            let filled_qty: u64 = outcome.trades.iter().map(|trade| trade.qty).sum();
            let gross: i64 = outcome
                .trades
                .iter()
                .map(|trade| trade.gross_cents)
                .fold(0, i64::saturating_add);
            if side == "buy" {
                self.bot_refund_budget(firm_id, required.saturating_sub(gross).max(0));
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
        } else {
            if side == "buy" {
                self.bot_refund_budget(firm_id, required);
            }
            false
        }
    }

    pub(crate) fn bot_cancel_all_orders(&mut self, firm_id: &str, now_ms: i64) -> usize {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return 0;
        };
        self.bot_sync_market_pre(&firm.actor_id);
        let current_week = crate::progression::time::week_index(now_ms);
        let mut refund = 0i64;
        let mut count = 0usize;
        for order in self.market.orders.values() {
            if order.owner_id != firm.actor_id || !order.status.is_open() {
                continue;
            }
            count += 1;
            if order.budget_week == current_week && order.budget_charged_cents > 0 {
                let unfinished = if order.qty > 0 {
                    domain::money::mul_div_half_up(
                        order.budget_charged_cents,
                        i64::try_from(order.remaining_qty).unwrap_or(0),
                        i64::try_from(order.qty).unwrap_or(1),
                    )
                    .unwrap_or(0)
                } else {
                    0
                };
                refund = refund.saturating_add(unfinished.max(0));
            }
        }
        self.cancel_all_orders_for_owner(&firm.actor_id, now_ms);
        self.bot_sync_market_post(&firm.actor_id);
        self.bot_book_cache_clear_owner(&firm.actor_id);
        self.bot_refund_budget(firm_id, refund);
        count
    }

    pub(crate) fn bot_hot_skus(&self, limit: usize) -> Vec<String> {
        let now = self.world_time_ms;
        let mut out: BTreeSet<String> = BTreeSet::new();
        let mut boom_skus: BTreeSet<String> = BTreeSet::new();
        for boom in &self.world_events.active_booms {
            if boom.is_active_at(now) {
                for sku in &boom.targets {
                    boom_skus.insert(sku.clone());
                }
            }
        }
        for sku in &boom_skus {
            out.insert(sku.clone());
        }
        let mut promo_skus: BTreeSet<String> = BTreeSet::new();
        for promo in &self.vault.promos {
            if promo.is_active(now) {
                promo_skus.insert(promo.sku.clone());
            }
        }
        for sku in &promo_skus {
            out.insert(sku.clone());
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
        hot.sort_by(|a, b| {
            boom_skus
                .contains(b)
                .cmp(&boom_skus.contains(a))
                .then_with(|| promo_skus.contains(b).cmp(&promo_skus.contains(a)))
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
        let remaining = self.bot_budget_remaining_fresh(firm_id, now_ms);
        if total <= 0 || remaining < total || !self.bot_charge_budget(firm_id, total) {
            return false;
        }
        if let Ok(result) = self.execute_checkout(&firm.actor_id, &preview, now_ms) {
            self.bot_refund_budget(firm_id, total.saturating_sub(result.total_cents).max(0));
            let _ = self.bot_inventory_delta_after_trade(firm_id, &firm.actor_id, now_ms);
            true
        } else {
            self.bot_refund_budget(firm_id, total);
            false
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
                stack_id: None,
            }],
        };
        if self.preview_buyback(&firm.actor_id, &request).is_err() {
            return false;
        }
        match self.execute_buyback(&firm.actor_id, &request, now_ms) {
            Ok(result) => {
                self.bot_note_action(firm_id, now_ms);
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
}

mod market;
mod orchestrate;
mod strategy;
