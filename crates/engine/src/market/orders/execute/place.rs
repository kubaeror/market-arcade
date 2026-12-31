use crate::error::WorldError;
use crate::inventory::SellPlan;
use crate::market::matching::simulate_match_for_world;
use crate::market::orders::taker::TakerState;
use crate::market::requests::{MarketOrderSelection, OrderRequest, RequestOrderKind};
use crate::market::state::{OrderEscrow, OrderSide, OrderStatus};
use crate::market::views::PlaceOrderOutcome;
use domain::enums::TradePlatform;

use super::validate::{validate_owner_actor, validate_required_cash};

/// Internal unwind marker used when an in-place tick order fails after it
/// already mutated world state; `run_one_tick` rolls back and replays safely.
#[derive(Debug)]
pub(crate) struct OrderAtomicityAbort;

#[cfg(test)]
thread_local! {
    pub(super) static FAIL_NEXT_ORDER_AFTER_MUTATION: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    pub(super) static PANIC_NEXT_ORDER_AFTER_MUTATION: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    pub(super) static INJECTED_ORDER_FAILURE_FIRED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn take_injected_order_failure_after_mutation() -> bool {
    let fired = FAIL_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.replace(false));
    if fired {
        INJECTED_ORDER_FAILURE_FIRED.with(|flag| flag.set(true));
    }
    fired
}

#[cfg(test)]
fn take_injected_order_panic_after_mutation() -> bool {
    PANIC_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.replace(false))
}

impl crate::world::World {
    pub(crate) fn apply_sell_plan_for_taker(
        &mut self,
        owner_id: &str,
        order_id: &str,
        sku: &str,
        plan: SellPlan,
        taker_escrow: &mut OrderEscrow,
    ) -> Result<(), WorldError> {
        match plan {
            SellPlan::Instances(ids) => {
                self.set_instances_escrow(&ids, Some(order_id));
                taker_escrow.instance_ids = ids;
            }
            SellPlan::Stacks(takes) => {
                let lots = self.apply_stack_plan(owner_id, sku, &takes)?;
                taker_escrow.stack_lots = lots;
            }
        }
        Ok(())
    }

    /// Places a limit, market (IOC) or iceberg order with full validation and
    /// atomic settlement of any immediate fills.
    ///
    /// # Errors
    ///
    /// Returns structured validation, funds/items, self-match, liquidity or
    /// order-limit errors.
    pub fn place_order(
        &mut self,
        owner_id: &str,
        request: &OrderRequest,
        now_ms: i64,
    ) -> Result<PlaceOrderOutcome, WorldError> {
        self.place_order_with_selection(owner_id, request, &MarketOrderSelection::default(), now_ms)
    }

    /// Places an order with additive T36 selection/guard fields.
    ///
    /// # Errors
    ///
    /// Returns the same validation/settlement errors as [`World::place_order`]
    /// plus generation/slippage/price-cap selection conflicts.
    pub fn place_order_with_selection(
        &mut self,
        owner_id: &str,
        request: &OrderRequest,
        selection: &MarketOrderSelection,
        now_ms: i64,
    ) -> Result<PlaceOrderOutcome, WorldError> {
        self.place_order_internal(owner_id, request, selection, now_ms, true)
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn place_order_internal(
        &mut self,
        owner_id: &str,
        request: &OrderRequest,
        selection: &MarketOrderSelection,
        now_ms: i64,
        bump_revision: bool,
    ) -> Result<PlaceOrderOutcome, WorldError> {
        if self.tick_in_progress {
            if self.tick_safe_mode {
                // Retry pass after an in-place tick failure: commit every order
                // atomically on a trial clone so a failing order cannot leave
                // partial state. Only runs on the rare recovery path.
                let mut trial = self.clone();
                trial.order_mutation_started = false;
                let result = trial.place_order_internal_inner(
                    owner_id,
                    request,
                    selection,
                    now_ms,
                    bump_revision,
                );
                return match result {
                    Ok(outcome) => {
                        *self = trial;
                        self.order_mutation_started = false;
                        self.inventory.ensure_owner_index();
                        if !outcome.trades.is_empty() {
                            self.cancel_overpriced_automated_buy_orders_for_sku(
                                &request.sku,
                                now_ms,
                            );
                            self.cancel_overpriced_automated_wanted_ads_for_sku(
                                &request.sku,
                                now_ms,
                            );
                        }
                        Ok(outcome)
                    }
                    Err(err) => Err(err),
                };
            }
            // Bot trades inside a simulation tick execute in place to avoid
            // cloning and dropping heavy partitions for every fill. Validation
            // runs before the first mutation; if a later fallible step fails,
            // unwind to `run_one_tick` which restores the tick-start backup and
            // replays the tick in atomic safe mode.
            self.order_mutation_started = false;
            let result = self.place_order_internal_inner(
                owner_id,
                request,
                selection,
                now_ms,
                bump_revision,
            );
            let mutated = self.order_mutation_started;
            self.order_mutation_started = false;
            if result.is_err() && mutated {
                std::panic::resume_unwind(Box::new(OrderAtomicityAbort));
            }
            if result
                .as_ref()
                .is_ok_and(|outcome| !outcome.trades.is_empty())
            {
                self.cancel_overpriced_automated_buy_orders_for_sku(&request.sku, now_ms);
                self.cancel_overpriced_automated_wanted_ads_for_sku(&request.sku, now_ms);
            }
            return result;
        }
        if self.request_may_match(owner_id, request) {
            // Matching orders (real book or account-backed derived liquidity)
            // can touch multiple makers, wallets, inventory and supply ledger
            // entries; commit the complete placement atomically on a trial
            // clone so any failure leaves zero partial mutation.
            let mut trial = self.clone();
            trial.order_mutation_started = false;
            let result = trial.place_order_internal_inner(
                owner_id,
                request,
                selection,
                now_ms,
                bump_revision,
            );
            return match result {
                Ok(outcome) => {
                    *self = trial;
                    self.order_mutation_started = false;
                    self.inventory.ensure_owner_index();
                    if !outcome.trades.is_empty() {
                        self.cancel_overpriced_automated_buy_orders_for_sku(&request.sku, now_ms);
                        self.cancel_overpriced_automated_wanted_ads_for_sku(&request.sku, now_ms);
                    }
                    Ok(outcome)
                }
                Err(err) => Err(err),
            };
        }
        self.order_mutation_started = false;
        let result =
            self.place_order_internal_inner(owner_id, request, selection, now_ms, bump_revision);
        self.order_mutation_started = false;
        if result
            .as_ref()
            .is_ok_and(|outcome| !outcome.trades.is_empty())
        {
            self.cancel_overpriced_automated_buy_orders_for_sku(&request.sku, now_ms);
            self.cancel_overpriced_automated_wanted_ads_for_sku(&request.sku, now_ms);
        }
        result
    }

    /// Cheap pre-check so resting/non-crossing orders skip the trial-clone
    /// transaction path while any potentially matching order is committed
    /// atomically.
    fn request_may_match(&self, owner_id: &str, request: &OrderRequest) -> bool {
        let Ok(parsed) = self.parse_order_request(request) else {
            return false;
        };
        let Ok(price_limit) =
            crate::market::orders::parse::order_price_limit_with_selection(&parsed, true)
        else {
            return false;
        };
        let sim = simulate_match_for_world(
            self,
            &self.market,
            &parsed.sku,
            parsed.side,
            owner_id,
            price_limit,
            parsed.qty,
            false,
            parsed.quote_id.as_deref(),
        );
        !sim.fills.is_empty()
    }

    #[allow(clippy::too_many_lines)]
    fn place_order_internal_inner(
        &mut self,
        owner_id: &str,
        request: &OrderRequest,
        selection: &MarketOrderSelection,
        now_ms: i64,
        bump_revision: bool,
    ) -> Result<PlaceOrderOutcome, WorldError> {
        validate_owner_actor(self, owner_id)?;
        let parsed = self.parse_order_request_with_selection(request, selection)?;
        let order_profile = self.rules.simulation.order_profile.clone();
        let max_pending = self.rules.max_pending_orders.max(1);
        if self.open_order_count(owner_id) >= max_pending {
            return Err(WorldError::OrderLimit { max: max_pending });
        }
        if order_profile.advanced_orders_enabled {
            let max_working = u64::from(order_profile.max_working_orders_per_agent.max(1));
            if self.open_order_count(owner_id) >= max_working {
                return Err(WorldError::OrderLimit { max: max_working });
            }
        }
        let latency_queue = parsed.kind == RequestOrderKind::Limit
            && order_profile.advanced_orders_enabled
            && order_profile
                .latency_ticks
                .min(order_profile.max_latency_ticks)
                > 0;
        if matches!(
            parsed.kind,
            RequestOrderKind::Stop
                | RequestOrderKind::StopLimit
                | RequestOrderKind::TrailingStop
                | RequestOrderKind::Pegged
        ) || latency_queue
        {
            let outcome = self.place_advanced_order(owner_id, &parsed, now_ms)?;
            if bump_revision {
                self.revision = self.revision.saturating_add(1);
            }
            self.prune_terminal_orders();
            self.refresh_agent_accounting_if_bot(owner_id);
            return Ok(outcome);
        }
        let price_limit =
            crate::market::orders::parse::order_price_limit_with_selection(&parsed, true)?;
        let sell_plan = if parsed.side == OrderSide::Sell {
            Some(self.plan_sell_for(
                TradePlatform::Market,
                owner_id,
                &parsed.sku,
                parsed.stackable,
                parsed.qty,
                parsed.instance_ids.as_deref(),
            )?)
        } else {
            None
        };
        let taker_promo_sell = parsed.side == OrderSide::Sell
            && sell_plan
                .as_ref()
                .is_some_and(|plan| self.sell_plan_touches_promo(plan));
        let sim = simulate_match_for_world(
            self,
            &self.market,
            &parsed.sku,
            parsed.side,
            owner_id,
            price_limit,
            parsed.qty,
            taker_promo_sell,
            parsed.quote_id.as_deref(),
        );
        crate::market::orders::preview::validate_selection_after_sim(&parsed, &sim)?;
        if parsed.kind == RequestOrderKind::Market && sim.fills.is_empty() {
            return Err(if sim.skipped_own {
                WorldError::SelfMatch
            } else {
                WorldError::NoLiquidity
            });
        }
        validate_required_cash(self, owner_id, &parsed, &sim)?;
        self.validate_derived_fill_plan(parsed.side, &parsed.sku, &sim)?;
        self.order_mutation_started = true;
        if self.profile(owner_id).is_none() && !self.venue_accounts.accounts.contains_key(owner_id)
        {
            // Non-profile Market participants (buy or sell) must have an
            // explicit venue account for settlement transfers; register the
            // account only after validation adopting any existing mirrored
            // Market cash (never creating new funds).
            let market_cents = self
                .market
                .actor_cash
                .get(owner_id)
                .copied()
                .unwrap_or(0)
                .max(0);
            self.venue_accounts.accounts.insert(
                owner_id.to_string(),
                crate::venues::ActorVenueAccount {
                    market_cents,
                    vault_cents: 0,
                },
            );
            self.market
                .actor_cash
                .insert(owner_id.to_string(), market_cents);
        }
        let order_id = self.allocate_order_id();
        #[cfg(test)]
        if take_injected_order_failure_after_mutation() {
            return Err(WorldError::InvalidPrice(
                "injected order failure after mutation".to_string(),
            ));
        }
        #[cfg(test)]
        assert!(
            !take_injected_order_panic_after_mutation(),
            "injected order panic after mutation"
        );
        let iceberg_id = if parsed.kind == RequestOrderKind::Iceberg {
            Some(self.allocate_iceberg_id())
        } else {
            None
        };
        let mut taker_escrow = OrderEscrow::default();
        if let Some(plan) = sell_plan {
            self.apply_sell_plan_for_taker(
                owner_id,
                &order_id,
                &parsed.sku,
                plan,
                &mut taker_escrow,
            )?;
        }
        let mut taker = TakerState {
            order_id,
            owner_id: owner_id.to_string(),
            sku: parsed.sku.clone(),
            side: parsed.side,
            kind: parsed.kind,
            price_cents: parsed.price_cents,
            qty: parsed.qty,
            tip_qty: parsed.tip_qty,
            iceberg_id,
            remaining_qty: parsed.qty,
            filled_qty: 0,
            filled_notional_cents: 0,
            escrow: taker_escrow,
            peg_offset_bps: parsed.peg_offset_bps,
        };
        // A simulation with zero fills proves this taker cannot cross either
        // the real book or derived desk levels; skip rebuilding the derived
        // ladder during execution in that case.
        let need_derived_levels = !sim.fills.is_empty();
        let trades = self.run_taker_matching(
            &mut taker,
            price_limit,
            parsed.quote_id.as_deref(),
            need_derived_levels,
            now_ms,
        )?;
        let (order, iceberg) = self.finalize_taker(taker, now_ms)?;
        if matches!(
            order.status,
            OrderStatus::Open | OrderStatus::PartiallyFilled
        ) && order.remaining_qty > 0
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let mut event = ProgressEvent::new(ObjectiveKind::PlaceOrders, 1);
            event.sku = Some(order.sku.clone());
            event.venue = Some("market".to_string());
            event.source = Some("market".to_string());
            event.at_ms = Some(now_ms);
            self.record_progress_event(owner_id, event);
        }
        self.prune_terminal_orders();
        let touched_market_maker = trades.iter().any(|trade| {
            trade.buyer_id == crate::market::MARKET_MAKER_ACTOR_ID
                || trade.seller_id == crate::market::MARKET_MAKER_ACTOR_ID
        });
        if bump_revision {
            self.revision = self.revision.saturating_add(1);
        }
        if touched_market_maker {
            self.market_maker_after_trade(now_ms);
        }
        // Fills settle with deferred accounting so each unique counterparty
        // across the whole taker walk is projected exactly once here.
        let mut affected = vec![owner_id.to_string()];
        for trade in &trades {
            if !affected.contains(&trade.buyer_id) {
                affected.push(trade.buyer_id.clone());
            }
            if !affected.contains(&trade.seller_id) {
                affected.push(trade.seller_id.clone());
            }
        }
        for actor in affected {
            self.refresh_agent_accounting_if_bot(&actor);
        }
        Ok(PlaceOrderOutcome {
            order: self.enriched_order_view(&order),
            iceberg,
            trades,
        })
    }
}
