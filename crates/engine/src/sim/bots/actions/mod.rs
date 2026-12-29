//! Bot action orchestration and core helpers: deterministic ordering, finite
//! cash/budget helpers, two-sided market makers, flippers and snipers using
//! real engine operations.

use domain::enums::TradePlatform;

use domain::Wallet;

use super::{BotFirm, fnv1a_local, regime_risk_multiplier_bps, regime_spread_multiplier_bps};
use crate::market::OrderSide;
use crate::market::requests::OrderRequest;
use crate::util::FastHashSet;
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
            // Adopt a legacy mirror-only actor into an explicit zero-origin
            // venue account without creating new money.
            self.venue_accounts.accounts.insert(
                actor_id.to_string(),
                crate::venues::ActorVenueAccount {
                    market_cents: market.max(0),
                    vault_cents: 0,
                },
            );
            self.market
                .actor_cash
                .insert(actor_id.to_string(), market.max(0));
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

    /// Accurate live bot net worth from the shared [`crate::economy::AgentFinancials`]
    /// projection (venue balances, open buy escrow, inventory FVM, prediction
    /// marks and outstanding credit debt).
    #[must_use]
    pub fn bot_net_worth_cents(&self, actor_id: &str) -> i64 {
        self.agent_financials(actor_id)
            .map_or(0, |financials| financials.net_worth_cents)
    }

    pub(crate) fn bot_note_action(&mut self, firm_id: &str, tick_end_ms: i64) {
        let tick = u64::try_from(tick_end_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.memory.last_action_tick = Some(tick);
            bot.memory.observations = bot.memory.observations.saturating_add(1);
        }
        self.bot_model_note_decision(firm_id, tick);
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
        let Some(actor_id) = self.bot_active_actor_id(firm_id) else {
            return false;
        };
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
        self.bot_sync_market_pre(&actor_id);
        let outcome = self.place_order(&actor_id, &request, now_ms);
        self.bot_sync_market_post(&actor_id);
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
        self.automated_max_buy_price(sku, desired_max_cents)
    }

    /// Caps bot sell prices only on promo-affected SKUs (active promo sale or
    /// post-promo cooling ramp) so spreads stay bounded without extending the
    /// cross-venue automated buy cap to every retail-sellable ask.
    pub(crate) fn bot_promo_aware_max_sell_price(&self, sku: &str, desired_cents: i64) -> i64 {
        self.promo_aware_max_buy_price(sku, desired_cents)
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
        let Some(actor_id) = self.bot_active_actor_id(firm_id) else {
            return false;
        };
        if qty == 0 || limit_price_cents <= 0 {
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
        self.bot_sync_market_pre(&actor_id);
        let outcome = self.place_order(&actor_id, &request, now_ms);
        self.bot_sync_market_post(&actor_id);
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
                let _ = crate::progression::armory::earn_armory_xp(
                    self,
                    &actor_id,
                    "trade",
                    crate::progression::armory::XP_MARKET_FILL,
                    now_ms,
                );
                // T43 realized-outcome learning: average fill edge vs current
                // public FVM, bounded and deterministic.
                let avg_price = if filled_qty > 0 {
                    gross / i64::try_from(filled_qty).unwrap_or(1).max(1)
                } else {
                    0
                };
                let fair = self.sku_fvm_cents(sku).max(1);
                let edge_bps = if side == "buy" {
                    crate::valuation::mul_div_sat(fair.saturating_sub(avg_price), 10_000, fair)
                } else {
                    crate::valuation::mul_div_sat(avg_price.saturating_sub(fair), 10_000, fair)
                }
                .clamp(-2_000, 2_000);
                let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
                let _ = self.record_agent_realized_outcome(firm_id, sku, edge_bps, tick);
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
        let Some(actor_id) = self.bot_active_actor_id(firm_id) else {
            return 0;
        };
        self.bot_sync_market_pre(&actor_id);
        let current_week = crate::progression::time::week_index(now_ms);
        let mut refund = 0i64;
        let mut count = 0usize;
        for order_id in self
            .market
            .book_index
            .open_ids_for_owner(&actor_id)
            .cloned()
            .collect::<Vec<_>>()
        {
            let Some(order) = self.market.orders.get(&order_id) else {
                continue;
            };
            if order.owner_id != actor_id || !order.status.is_open() {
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
        self.cancel_all_orders_for_owner(&actor_id, now_ms);
        self.bot_sync_market_post(&actor_id);
        self.bot_book_cache_clear_owner(&actor_id);
        self.bot_refund_budget(firm_id, refund);
        count
    }

    pub(crate) fn bot_hot_skus(&self, limit: usize) -> Vec<String> {
        let now = self.world_time_ms;
        let mut out: FastHashSet<&str> = FastHashSet::default();
        let mut boom_skus: FastHashSet<&str> = FastHashSet::default();
        for boom in &self.world_events.active_booms {
            if boom.is_active_at(now) {
                for sku in &boom.targets {
                    boom_skus.insert(sku.as_str());
                }
            }
        }
        out.extend(boom_skus.iter().copied());
        let mut promo_skus: FastHashSet<&str> = FastHashSet::default();
        for promo in &self.vault.promos {
            if promo.is_active(now) {
                promo_skus.insert(promo.sku.as_str());
            }
        }
        out.extend(promo_skus.iter().copied());
        for entry in self.tape.entries.iter().rev().take(40) {
            out.insert(entry.sku.as_str());
        }
        for bot in self.bots.bots.values().filter(|bot| bot.is_active()) {
            for sku in bot.focus_skus.iter().take(2) {
                out.insert(sku.as_str());
            }
        }
        for profile in self.profiles.iter().filter(|profile| !profile.retired) {
            for sku in &profile.watchlist {
                out.insert(sku.as_str());
            }
        }
        let mut hot: Vec<(&str, bool, bool)> = out
            .into_iter()
            .map(|sku| (sku, boom_skus.contains(sku), promo_skus.contains(sku)))
            .collect();
        // Prefer active promos first then deterministic id order.
        hot.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.0.cmp(b.0))
        });
        hot.truncate(limit.max(1));
        hot.into_iter().map(|(sku, _, _)| sku.to_string()).collect()
    }

    pub(crate) fn bot_buy_vault_sku(
        &mut self,
        firm_id: &str,
        sku: &str,
        qty: u64,
        now_ms: i64,
    ) -> bool {
        let Some(actor_id) = self.bot_active_actor_id(firm_id) else {
            return false;
        };
        if qty == 0 {
            return false;
        }
        if !self.catalog.sku(sku).is_some_and(|meta| meta.stackable) {
            return false;
        }
        let preview = crate::vault::CheckoutRequest {
            items: vec![crate::vault::CheckoutLineRequest {
                instance_id: None,
                sku: Some(sku.to_string()),
                qty: Some(qty),
                expected_unit_price_cents: None,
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
        if let Ok(result) = self.execute_checkout(&actor_id, &preview, now_ms) {
            self.bot_refund_budget(firm_id, total.saturating_sub(result.total_cents).max(0));
            let _ = self.bot_inventory_delta_after_trade(firm_id, &actor_id, now_ms);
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
        let Some(actor_id) = self.bot_active_actor_id(firm_id) else {
            return false;
        };
        if qty == 0 {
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
        self.execute_buyback(&actor_id, &request, now_ms).is_ok()
    }

    pub(crate) fn bot_inventory_delta_after_trade(
        &mut self,
        firm_id: &str,
        actor_id: &str,
        now_ms: i64,
    ) -> bool {
        let _ = (firm_id, actor_id);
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
mod models;
mod orchestrate;
mod strategy;

#[cfg(test)]
mod tests {
    use domain::enums::Difficulty;

    use crate::vault::state::Promo;
    use crate::world::{World, initialize_new_world};
    use crate::world_events::BoomRuntime;

    const T0: i64 = 1_700_006_400_000;

    fn test_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    #[test]
    fn bot_hot_skus_orders_booms_promos_then_skus_and_truncates() {
        let mut world = test_world();
        world.bots.make_mut().bots.clear();
        world.tape.make_mut().entries.clear();
        world.vault.make_mut().promos.clear();
        world.world_events.make_mut().active_booms.clear();
        world
            .world_events
            .make_mut()
            .active_booms
            .push(BoomRuntime {
                id: "boom_test".to_string(),
                targets: vec!["zz_boom".to_string(), "aa_boom".to_string()],
                started_at_ms: T0 - 1,
                ends_at_ms: T0 + 1_000_000,
                ..BoomRuntime::default()
            });
        for sku in ["mm_promo", "zz_boom"] {
            world.vault.make_mut().promos.push(Promo {
                id: format!("promo_{sku}"),
                kind: "clearance".to_string(),
                sku: sku.to_string(),
                discount_bps: 500,
                qty_limit: 10,
                qty_sold: 0,
                start_at_ms: T0 - 1,
                end_at_ms: T0 + 1_000_000,
                created_at_ms: T0 - 1,
                campaign_id: None,
                campaign_kind: None,
            });
        }
        let profile = world
            .create_profile("Hot Watcher", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        world
            .profile_mut(&profile)
            .expect("profile")
            .watchlist
            .insert("bb_plain".to_string());
        world
            .profile_mut(&profile)
            .expect("profile")
            .watchlist
            .insert("aa_plain".to_string());

        assert_eq!(
            world.bot_hot_skus(4),
            vec!["zz_boom", "aa_boom", "mm_promo", "aa_plain"]
        );
        assert_eq!(world.bot_hot_skus(2), vec!["zz_boom", "aa_boom"]);
        assert_eq!(
            world.bot_hot_skus(24),
            world.bot_hot_skus(24),
            "hot SKU list must be deterministic"
        );
        assert_eq!(world.bot_hot_skus(0).len(), 1);
    }
}
