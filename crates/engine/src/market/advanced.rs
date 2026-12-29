//! Config-gated advanced order machinery (T38): stop/stop-limit/trailing
//! orders, pegged/relative quotes, deterministic submission latency queues and
//! bounded trigger/reprice hooks driven from the deterministic market tick.

use domain::content::config::SimulationOrderProfileConfig;
use domain::enums::TradePlatform;

use crate::error::WorldError;
use crate::market::book::order_view;
use crate::market::orders::parse::{ParsedOrder, compute_pegged_price_cents};
use crate::market::requests::{MarketOrderSelection, OrderRequest, RequestOrderKind};
use crate::market::state::{
    Order, OrderEscrow, OrderKind, OrderSide, OrderStatus, PegMeta, PendingOrderMeta,
    StopTriggerMeta, TriggerReference,
};
use crate::market::views::PlaceOrderOutcome;

/// Computes the worst-case fill price cap/floor for a stop market order using
/// the configured bounded slippage tolerance.
#[must_use]
pub(crate) fn stop_slippage_price(
    trigger_cents: i64,
    max_slippage_bps: i64,
    side: OrderSide,
) -> i64 {
    let bps = max_slippage_bps.clamp(0, 10_000);
    match side {
        OrderSide::Buy => crate::valuation::mul_div_sat(trigger_cents.max(1), 10_000 + bps, 10_000),
        OrderSide::Sell => {
            crate::valuation::mul_div_sat(trigger_cents.max(1), 10_000 - bps, 10_000).max(1)
        }
    }
}

impl crate::world::World {
    /// Current deterministic game tick index derived from world time.
    #[must_use]
    pub fn market_tick_index(&self) -> u64 {
        let tick_ms = self.rules.tick_ms.max(1);
        u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0)
    }

    /// Computes a bounded pegged price clamped to reference ± max offset and
    /// kept non-crossing against the opposite resting book. Returns `None`
    /// when no valid non-crossing price exists inside the configured band.
    #[must_use]
    pub fn bounded_pegged_price_cents(
        &self,
        sku: &str,
        side: OrderSide,
        reference_cents: i64,
        offset_bps: i64,
        max_offset_bps: i64,
    ) -> Option<i64> {
        let reference = reference_cents.max(1);
        let cap = max_offset_bps.abs().clamp(0, 10_000);
        let min_price = crate::valuation::mul_div_sat(reference, 10_000 - cap, 10_000).max(1);
        let max_price =
            crate::valuation::mul_div_sat(reference, 10_000 + cap, 10_000).max(min_price);
        let raw = compute_pegged_price_cents(reference, offset_bps, cap);
        let mut price = raw.clamp(min_price, max_price);
        match side {
            OrderSide::Buy => {
                if let Some((ask, _)) = self.market.book_index.best_level(sku, OrderSide::Sell)
                    && price >= ask
                {
                    price = ask.saturating_sub(1);
                }
            }
            OrderSide::Sell => {
                if let Some((bid, _)) = self.market.book_index.best_level(sku, OrderSide::Buy)
                    && price <= bid
                {
                    price = bid.saturating_add(1);
                }
            }
        }
        (price >= min_price && price <= max_price && price > 0).then_some(price)
    }

    /// Observed price for a trigger reference (`reference`, `last` or `trade`).
    #[must_use]
    pub fn observed_trigger_price(&self, sku: &str, reference: TriggerReference) -> i64 {
        let reference_price = self.derived_market_state(sku).map_or_else(
            |_| {
                self.market
                    .seed(sku)
                    .map_or(1, |seed| seed.seed_price_cents.max(1))
            },
            |state| state.reference_cents.max(1),
        );
        match reference {
            TriggerReference::Reference => reference_price,
            TriggerReference::Last | TriggerReference::Trade => self
                .market
                .skus
                .get(sku)
                .and_then(|state| state.last_price_cents)
                .filter(|price| *price > 0)
                .unwrap_or(reference_price),
        }
    }

    /// Places an off-book/advanced order (stop, stop-limit, trailing stop,
    /// pegged quote or latency-pending limit) after validation. Validation
    /// happens before the first mutation so failures are atomic.
    ///
    /// # Errors
    ///
    /// Returns structured validation/funds/items/limit errors.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn place_advanced_order(
        &mut self,
        owner_id: &str,
        parsed: &ParsedOrder,
        now_ms: i64,
    ) -> Result<PlaceOrderOutcome, WorldError> {
        let profile = self.rules.simulation.order_profile.clone();
        let tick_index = self.market_tick_index();
        let order_kind;
        let mut stored_price;
        let mut escrow = OrderEscrow::default();
        let mut stop_meta = None;
        let mut peg_meta = None;
        let mut pending_meta = None;

        match parsed.kind {
            RequestOrderKind::Stop => {
                let trigger = parsed.trigger_price_cents.ok_or_else(|| {
                    WorldError::InvalidPrice("trigger_price_cents is required".to_string())
                })?;
                let max_slip = i64::try_from(profile.max_stop_slippage_bps).unwrap_or(0);
                stored_price = match parsed.side {
                    OrderSide::Buy => stop_slippage_price(trigger, max_slip, OrderSide::Buy).max(1),
                    OrderSide::Sell => trigger.max(1),
                };
                order_kind = OrderKind::Stop;
                stop_meta = Some(StopTriggerMeta {
                    trigger_price_cents: Some(trigger),
                    trigger_reference: parsed.trigger_reference,
                    trailing_offset_bps: None,
                    trail_extreme_cents: None,
                    triggered: false,
                    activated_order_id: None,
                });
            }
            RequestOrderKind::StopLimit => {
                let trigger = parsed.trigger_price_cents.ok_or_else(|| {
                    WorldError::InvalidPrice("trigger_price_cents is required".to_string())
                })?;
                stored_price = parsed.price_cents.ok_or_else(|| {
                    WorldError::InvalidPrice("price_cents is required for stop_limit".to_string())
                })?;
                order_kind = OrderKind::StopLimit;
                stop_meta = Some(StopTriggerMeta {
                    trigger_price_cents: Some(trigger),
                    trigger_reference: parsed.trigger_reference,
                    trailing_offset_bps: None,
                    trail_extreme_cents: None,
                    triggered: false,
                    activated_order_id: None,
                });
            }
            RequestOrderKind::TrailingStop => {
                let observed = self.observed_trigger_price(&parsed.sku, parsed.trigger_reference);
                let observed = observed.max(1);
                let max_slip = i64::try_from(profile.max_stop_slippage_bps).unwrap_or(0);
                stored_price = match parsed.side {
                    OrderSide::Buy => {
                        stop_slippage_price(observed, max_slip, OrderSide::Buy).max(1)
                    }
                    OrderSide::Sell => observed,
                };
                order_kind = OrderKind::TrailingStop;
                stop_meta = Some(StopTriggerMeta {
                    trigger_price_cents: None,
                    trigger_reference: parsed.trigger_reference,
                    trailing_offset_bps: parsed.trail_offset_bps,
                    trail_extreme_cents: Some(observed),
                    triggered: false,
                    activated_order_id: None,
                });
            }
            RequestOrderKind::Pegged => {
                let price = parsed.pegged_price_cents.ok_or_else(|| {
                    WorldError::InvalidPrice("pegged price could not be derived".to_string())
                })?;
                stored_price = price;
                order_kind = OrderKind::Limit;
                peg_meta = Some(PegMeta {
                    offset_bps: parsed.peg_offset_bps.unwrap_or(0),
                });
            }
            RequestOrderKind::Limit => {
                let delay = i64::from(profile.latency_ticks.min(profile.max_latency_ticks));
                if delay <= 0 {
                    return Err(WorldError::InvalidOrderKind(
                        "limit (latency queue disabled)".to_string(),
                    ));
                }
                let queued = self.pending_queue_depth(
                    &parsed.sku,
                    parsed.side,
                    parsed.price_cents.unwrap_or(0),
                );
                let max_depth = u64::from(profile.max_queue_depth_per_level.max(1));
                if queued >= max_depth {
                    return Err(WorldError::OrderLimit { max: max_depth });
                }
                stored_price = parsed.price_cents.ok_or_else(|| {
                    WorldError::InvalidPrice("price_cents is required".to_string())
                })?;
                let delay_ticks = u64::try_from(delay).unwrap_or(0);
                order_kind = OrderKind::PendingLimit;
                pending_meta = Some(PendingOrderMeta {
                    activate_tick: tick_index.saturating_add(delay_ticks),
                    queued_tick: tick_index,
                });
            }
            RequestOrderKind::Market | RequestOrderKind::Iceberg => {
                return Err(WorldError::InvalidOrderKind(
                    parsed.kind.as_str().to_string(),
                ));
            }
        }
        if stored_price <= 0 {
            stored_price = 1;
        }
        let qty = parsed.qty;
        let required_cash = stored_price
            .checked_mul(i64::try_from(qty).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidPrice("order escrow overflows".to_string()))?;

        // Full pre-validation before any mutation.
        let required_cash_with_fee =
            required_cash.saturating_add(if parsed.side == OrderSide::Buy {
                self.maker_fee_reserve_cents(required_cash)
            } else {
                0
            });
        let sell_plan = if parsed.side == OrderSide::Sell {
            Some(self.plan_sell_for(
                TradePlatform::Market,
                owner_id,
                &parsed.sku,
                parsed.stackable,
                qty,
                parsed.instance_ids.as_deref(),
            )?)
        } else {
            if self.owner_available_cash(owner_id) < required_cash_with_fee {
                return Err(WorldError::InsufficientFunds {
                    required_cents: required_cash_with_fee,
                    available_cents: self.owner_available_cash(owner_id),
                });
            }
            None
        };

        // Ensure a non-profile actor has an explicit venue account before
        // escrow/settlement bookkeeping (same contract as normal orders).
        if self.profile(owner_id).is_none() && !self.venue_accounts.accounts.contains_key(owner_id)
        {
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
        if parsed.side == OrderSide::Buy {
            self.lock_cash_escrow(
                owner_id,
                required_cash,
                Some(order_id.clone()),
                "Advanced order buy escrow",
                now_ms,
            )?;
            escrow.cash_cents = required_cash;
        } else if let Some(plan) = sell_plan {
            self.apply_sell_plan_for_taker(owner_id, &order_id, &parsed.sku, plan, &mut escrow)?;
        }
        let seq = self.market.allocate_seq();
        let world_time = self.world_time_ms;
        let order = Order {
            id: order_id.clone(),
            owner_id: owner_id.to_string(),
            sku: parsed.sku.clone(),
            side: parsed.side,
            kind: order_kind,
            price_cents: Some(stored_price),
            qty,
            remaining_qty: qty,
            filled_qty: 0,
            filled_notional_cents: 0,
            status: OrderStatus::Open,
            created_at_ms: world_time,
            updated_at_ms: world_time,
            seq,
            ladder_id: None,
            iceberg_id: None,
            escrow,
            budget_charged_cents: 0,
            budget_week: 0,
        };
        self.market.insert_stored_order(order.clone());
        if let Some(meta) = stop_meta {
            self.market.set_stop_meta(&order_id, meta);
        }
        if let Some(meta) = peg_meta {
            self.market.set_peg_meta(&order_id, meta);
        }
        if let Some(meta) = pending_meta {
            self.market.set_pending_meta(&order_id, meta);
        }
        self.refresh_agent_accounting_if_bot(owner_id);
        Ok(PlaceOrderOutcome {
            order: self.enriched_order_view(&order),
            iceberg: None,
            trades: Vec::new(),
        })
    }

    fn pending_queue_depth(&self, sku: &str, side: OrderSide, price_cents: i64) -> u64 {
        self.market
            .pending_orders
            .keys()
            .filter(|id| {
                self.market.orders.get(*id).is_some_and(|order| {
                    order.status.is_open()
                        && order.kind == OrderKind::PendingLimit
                        && order.sku == sku
                        && order.side == side
                        && order.price_cents == Some(price_cents)
                })
            })
            .count()
            .try_into()
            .unwrap_or(u64::MAX)
    }

    /// Deterministic tick hook for advanced orders: activates latency-pending
    /// limits, expires stale queued orders, reprices pegged quotes within
    /// bounds and evaluates stop/trailing trigger conditions.
    pub fn process_advanced_orders_tick(&mut self, now_ms: i64) {
        let profile = self.rules.simulation.order_profile.clone();
        if !profile.advanced_orders_enabled
            && self.market.pending_orders.is_empty()
            && self.market.peg_orders.is_empty()
            && self.market.stop_orders.is_empty()
        {
            return;
        }
        let tick_index = self.market_tick_index();
        self.activate_pending_orders(tick_index, &profile, now_ms);
        self.reprice_pegged_orders(&profile, now_ms);
        self.evaluate_stop_orders(tick_index, &profile, now_ms);
    }

    fn activate_pending_orders(
        &mut self,
        tick_index: u64,
        profile: &SimulationOrderProfileConfig,
        now_ms: i64,
    ) {
        let ids: Vec<String> = self.market.pending_orders.keys().cloned().collect();
        for id in ids {
            let Some(meta) = self.market.pending_orders.get(&id).cloned() else {
                continue;
            };
            let Some(order) = self.market.orders.get(&id).cloned() else {
                self.market.pending_orders.remove(&id);
                continue;
            };
            if !order.status.is_open() || order.kind != OrderKind::PendingLimit {
                self.market.pending_orders.remove(&id);
                continue;
            }
            if tick_index >= meta.activate_tick {
                let mut before = order.clone();
                if let Some(stored) = self.market.orders.get_mut(&id) {
                    stored.kind = OrderKind::Limit;
                    stored.updated_at_ms = self.world_time_ms;
                }
                self.market.pending_orders.remove(&id);
                before.kind = OrderKind::PendingLimit;
                self.market.sync_order_index(&before);
            } else if tick_index
                > meta
                    .queued_tick
                    .saturating_add(u64::from(profile.queue_ttl_ticks))
            {
                let _ = self.cancel_order_internal(&order.owner_id, &id, now_ms, false, true);
            }
        }
    }

    fn reprice_pegged_orders(&mut self, profile: &SimulationOrderProfileConfig, now_ms: i64) {
        if self.market.peg_orders.is_empty() {
            return;
        }
        let max_offset = i64::try_from(profile.max_pegged_offset_bps).unwrap_or(0);
        let ids: Vec<String> = self.market.peg_orders.keys().cloned().collect();
        for id in ids {
            let Some(meta) = self.market.peg_orders.get(&id).cloned() else {
                continue;
            };
            let Some(order) = self.market.orders.get(&id).cloned() else {
                self.market.peg_orders.remove(&id);
                continue;
            };
            if !order.status.is_open() {
                continue;
            }
            let Ok(derived) = self.derived_market_state(&order.sku) else {
                continue;
            };
            let Some(new_price) = self.bounded_pegged_price_cents(
                &order.sku,
                order.side,
                derived.reference_cents.max(1),
                meta.offset_bps,
                max_offset,
            ) else {
                continue;
            };
            let old_price = order.price_cents.unwrap_or(0);
            if new_price == old_price {
                continue;
            }
            let qty = i64::try_from(order.remaining_qty).unwrap_or(i64::MAX);
            let new_cash = new_price.saturating_mul(qty);
            if order.side == OrderSide::Buy {
                let delta = new_cash.saturating_sub(order.escrow.cash_cents);
                if delta > 0 {
                    if self.owner_available_cash(&order.owner_id) < delta
                        || self
                            .lock_cash_escrow(
                                &order.owner_id,
                                delta,
                                Some(id.clone()),
                                "Pegged buy escrow top-up",
                                now_ms,
                            )
                            .is_err()
                    {
                        let _ =
                            self.cancel_order_internal(&order.owner_id, &id, now_ms, false, true);
                        continue;
                    }
                } else if delta < 0 {
                    self.release_cash_escrow(
                        &order.owner_id,
                        -delta,
                        Some(id.clone()),
                        "Pegged buy escrow release",
                        now_ms,
                    );
                }
            }
            let before = order;
            if let Some(stored) = self.market.orders.get_mut(&id) {
                stored.price_cents = Some(new_price);
                stored.updated_at_ms = self.world_time_ms;
                if stored.side == OrderSide::Buy {
                    stored.escrow.cash_cents = new_cash;
                }
            }
            self.market.sync_order_index(&before);
        }
    }

    fn evaluate_stop_orders(
        &mut self,
        tick_index: u64,
        profile: &SimulationOrderProfileConfig,
        now_ms: i64,
    ) {
        if self.market.stop_orders.is_empty() {
            return;
        }
        let interval = profile.trigger_check_interval_ticks.max(1);
        if !tick_index.is_multiple_of(interval) {
            return;
        }
        let ids: Vec<String> = self.market.stop_orders.keys().cloned().collect();
        for id in ids {
            let Some(meta) = self.market.stop_orders.get(&id).cloned() else {
                continue;
            };
            if meta.triggered {
                continue;
            }
            let Some(order) = self.market.orders.get(&id).cloned() else {
                self.market.stop_orders.remove(&id);
                continue;
            };
            if !order.status.is_open() {
                continue;
            }
            match order.kind {
                OrderKind::Stop | OrderKind::StopLimit => {
                    let Some(trigger) = meta.trigger_price_cents else {
                        continue;
                    };
                    let observed = self.observed_trigger_price(&order.sku, meta.trigger_reference);
                    let hit = match order.side {
                        OrderSide::Buy => observed >= trigger,
                        OrderSide::Sell => observed <= trigger,
                    };
                    if hit {
                        let _ = self.fire_stop_order(&id, observed, now_ms);
                    }
                }
                OrderKind::TrailingStop => {
                    let Some(offset_bps) = meta.trailing_offset_bps else {
                        continue;
                    };
                    let observed = self.observed_trigger_price(&order.sku, meta.trigger_reference);
                    let previous = meta.trail_extreme_cents.unwrap_or(observed);
                    let updated_extreme = match order.side {
                        OrderSide::Buy => previous.min(observed),
                        OrderSide::Sell => previous.max(observed),
                    };
                    let hit = match order.side {
                        OrderSide::Sell => {
                            i128::from(observed) * 10_000
                                <= i128::from(updated_extreme)
                                    * i128::from(10_000u32.saturating_sub(offset_bps))
                        }
                        OrderSide::Buy => {
                            i128::from(observed) * 10_000
                                >= i128::from(updated_extreme)
                                    * i128::from(10_000u32.saturating_add(offset_bps))
                        }
                    };
                    if updated_extreme != previous {
                        self.update_trailing_extreme(&id, &order, updated_extreme, profile, now_ms);
                    }
                    if hit {
                        let _ = self.fire_stop_order(&id, observed, now_ms);
                    }
                }
                _ => {}
            }
        }
    }

    fn update_trailing_extreme(
        &mut self,
        order_id: &str,
        order: &Order,
        extreme: i64,
        profile: &SimulationOrderProfileConfig,
        now_ms: i64,
    ) {
        let max_slip = i64::try_from(profile.max_stop_slippage_bps).unwrap_or(0);
        let new_price = match order.side {
            OrderSide::Buy => stop_slippage_price(extreme, max_slip, OrderSide::Buy).max(1),
            OrderSide::Sell => extreme.max(1),
        };
        if order.side == OrderSide::Buy {
            let new_cash =
                new_price.saturating_mul(i64::try_from(order.remaining_qty).unwrap_or(i64::MAX));
            let delta = new_cash.saturating_sub(order.escrow.cash_cents);
            if delta > 0
                && (self.owner_available_cash(&order.owner_id) < delta
                    || self
                        .lock_cash_escrow(
                            &order.owner_id,
                            delta,
                            Some(order_id.to_string()),
                            "Trailing stop escrow top-up",
                            now_ms,
                        )
                        .is_err())
            {
                let _ = self.cancel_order_internal(&order.owner_id, order_id, now_ms, false, true);
                return;
            }
            if delta < 0 {
                self.release_cash_escrow(
                    &order.owner_id,
                    -delta,
                    Some(order_id.to_string()),
                    "Trailing stop escrow release",
                    now_ms,
                );
            }
        }
        let before = order.clone();
        if let Some(meta_mut) = self.market.stop_orders.get_mut(order_id) {
            meta_mut.trail_extreme_cents = Some(extreme);
        }
        if let Some(stored) = self.market.orders.get_mut(order_id) {
            stored.price_cents = Some(new_price);
            stored.updated_at_ms = self.world_time_ms;
            if stored.side == OrderSide::Buy {
                stored.escrow.cash_cents = new_price
                    .saturating_mul(i64::try_from(stored.remaining_qty).unwrap_or(i64::MAX));
            }
        }
        self.market.sync_order_index(&before);
    }

    fn release_stop_escrow_and_mark(&mut self, order_id: &str, order: &Order, now_ms: i64) -> bool {
        let mut escrow = order.escrow.clone();
        if escrow.cash_cents > 0 {
            self.release_cash_escrow(
                &order.owner_id,
                escrow.cash_cents,
                Some(order_id.to_string()),
                "Stop order triggered",
                now_ms,
            );
            escrow.cash_cents = 0;
        }
        let _ = self.release_sell_escrow_units(&order.owner_id, &mut escrow);
        let before = order.clone();
        if let Some(stored) = self.market.orders.get_mut(order_id) {
            stored.status = OrderStatus::Triggered;
            stored.remaining_qty = 0;
            stored.updated_at_ms = self.world_time_ms;
            stored.escrow = OrderEscrow::default();
        } else {
            return false;
        }
        if let Some(meta) = self.market.stop_orders.get_mut(order_id) {
            meta.triggered = true;
        }
        self.market.sync_order_index(&before);
        true
    }

    #[allow(clippy::too_many_lines)]
    fn fire_stop_order(&mut self, order_id: &str, observed: i64, now_ms: i64) -> bool {
        let Some(order) = self.market.orders.get(order_id).cloned() else {
            return false;
        };
        let Some(meta) = self.market.stop_orders.get(order_id).cloned() else {
            return false;
        };
        if !order.status.is_open() || meta.triggered {
            return false;
        }
        let profile = self.rules.simulation.order_profile.clone();
        let max_slip = i64::try_from(profile.max_stop_slippage_bps).unwrap_or(0);
        let qty = order.remaining_qty;
        if qty == 0 {
            return false;
        }
        let mut request = OrderRequest {
            side: order.side.as_str().to_string(),
            sku: order.sku.clone(),
            qty: i64::try_from(qty).unwrap_or(i64::MAX),
            ..OrderRequest::default()
        };
        match order.kind {
            OrderKind::StopLimit => {
                request.kind = "limit".to_string();
                request.price_cents = order.price_cents;
            }
            OrderKind::Stop => {
                request.kind = "market".to_string();
                let trigger = meta.trigger_price_cents.unwrap_or(observed);
                let bound = stop_slippage_price(trigger, max_slip, order.side);
                match order.side {
                    OrderSide::Buy => request.max_price_per_unit_cents = Some(bound),
                    OrderSide::Sell => request.min_price_per_unit_cents = Some(bound),
                }
            }
            OrderKind::TrailingStop => {
                request.kind = "market".to_string();
                let extreme = meta.trail_extreme_cents.unwrap_or(observed);
                let bound = stop_slippage_price(extreme, max_slip, order.side);
                match order.side {
                    OrderSide::Buy => request.max_price_per_unit_cents = Some(bound),
                    OrderSide::Sell => request.min_price_per_unit_cents = Some(bound),
                }
            }
            _ => return false,
        }
        if !order.escrow.instance_ids.is_empty() {
            request.instance_ids = Some(order.escrow.instance_ids.clone());
        }
        let mut trial = self.clone();
        trial.tick_in_progress = false;
        trial.tick_safe_mode = false;
        if !trial.release_stop_escrow_and_mark(order_id, &order, now_ms) {
            return false;
        }
        let selection = MarketOrderSelection::default();
        match trial.place_order_internal(&order.owner_id, &request, &selection, now_ms, false) {
            Ok(outcome) => {
                let activated_id = outcome.order.id.clone();
                if let Some(meta_mut) = trial.market.stop_orders.get_mut(order_id) {
                    meta_mut.activated_order_id = Some(activated_id);
                }
                *self = trial;
                true
            }
            Err(_) => {
                // Trigger fired but activation could not execute; commit the
                // released/triggered stop state (funds/items returned) so no
                // escrow is ever stranded.
                self.release_stop_escrow_and_mark(order_id, &order, now_ms)
            }
        }
    }

    /// Clears persisted advanced-order metadata (stop/peg/pending) when the
    /// underlying order is cancelled so metadata maps never retain stale
    /// terminal entries.
    pub(crate) fn clear_advanced_order_on_cancel(&mut self, order_id: &str) {
        self.market.clear_advanced_meta(order_id);
    }

    /// Refreshes an order view with advanced metadata from the market maps.
    #[must_use]
    pub fn enriched_order_view(&self, order: &Order) -> crate::market::views::OrderView {
        let mut view = order_view(order);
        self.enrich_order_view(&mut view);
        view
    }

    /// Adds persisted trigger/peg/pending metadata to an order view.
    pub fn enrich_order_view(&self, view: &mut crate::market::views::OrderView) {
        if let Some(meta) = self.market.stop_orders.get(&view.id) {
            view.trigger_price_cents = meta.trigger_price_cents;
            view.trigger_reference = Some(meta.trigger_reference);
            view.trail_offset_bps = meta.trailing_offset_bps;
            view.trail_extreme_cents = meta.trail_extreme_cents;
            view.triggered = meta.triggered;
            view.activated_order_id = meta.activated_order_id.clone();
        }
        if let Some(meta) = self.market.peg_orders.get(&view.id) {
            view.peg_offset_bps = Some(meta.offset_bps);
        }
        if let Some(meta) = self.market.pending_orders.get(&view.id) {
            view.pending_until_tick = Some(meta.activate_tick);
        }
    }

    /// Builds a deterministic preview for off-book/advanced orders (stops,
    /// trailing stops, pegged quotes and latency-pending limit orders) that do
    /// not match immediately at submission.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn build_advanced_preview(
        &self,
        owner_id: &str,
        parsed: &ParsedOrder,
    ) -> crate::market::views::OrderPreview {
        let profile = &self.rules.simulation.order_profile;
        let max_slip = i64::try_from(profile.max_stop_slippage_bps).unwrap_or(0);
        let stored_price = match parsed.kind {
            RequestOrderKind::Stop => match parsed.side {
                OrderSide::Buy => stop_slippage_price(
                    parsed.trigger_price_cents.unwrap_or(1),
                    max_slip,
                    OrderSide::Buy,
                ),
                OrderSide::Sell => parsed.trigger_price_cents.unwrap_or(1),
            },
            RequestOrderKind::StopLimit | RequestOrderKind::Pegged | RequestOrderKind::Limit => {
                parsed.price_cents.unwrap_or(1)
            }
            RequestOrderKind::TrailingStop => {
                let observed = self
                    .observed_trigger_price(&parsed.sku, parsed.trigger_reference)
                    .max(1);
                match parsed.side {
                    OrderSide::Buy => stop_slippage_price(observed, max_slip, OrderSide::Buy),
                    OrderSide::Sell => observed,
                }
            }
            RequestOrderKind::Market | RequestOrderKind::Iceberg => parsed.price_cents.unwrap_or(1),
        };
        let qty = parsed.qty;
        let resting_notional = stored_price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        let escrow_required_cents = if parsed.side == OrderSide::Buy {
            resting_notional.saturating_add(self.maker_fee_reserve_cents(resting_notional))
        } else {
            0
        };
        let latency_ticks = if parsed.kind == RequestOrderKind::Limit {
            profile.latency_ticks.min(profile.max_latency_ticks)
        } else {
            0
        };
        let confirm_price_cents = match parsed.kind {
            RequestOrderKind::Stop => match parsed.side {
                OrderSide::Buy => Some(stop_slippage_price(
                    parsed.trigger_price_cents.unwrap_or(1),
                    max_slip,
                    OrderSide::Buy,
                )),
                OrderSide::Sell => Some(stop_slippage_price(
                    parsed.trigger_price_cents.unwrap_or(1),
                    max_slip,
                    OrderSide::Sell,
                )),
            },
            RequestOrderKind::TrailingStop => Some(stored_price),
            _ => parsed.price_cents.or(parsed.pegged_price_cents),
        };
        crate::market::views::OrderPreview {
            kind: parsed.kind.as_str().to_string(),
            side: parsed.side,
            sku: parsed.sku.clone(),
            qty,
            price_cents: parsed.price_cents,
            tip_qty: None,
            confirm_price_cents,
            best_price_cents: None,
            average_fill_price_cents: None,
            worst_fill_price_cents: None,
            slippage_bps: 0,
            immediate_fill_qty: 0,
            immediate_gross_cents: 0,
            fee_cents: 0,
            net_proceeds_cents: 0,
            resting_qty: qty,
            resting_notional_cents: resting_notional,
            estimated_gross_cents: resting_notional,
            escrow_required_cents,
            escrow_required_units: if parsed.side == OrderSide::Sell {
                qty
            } else {
                0
            },
            lock_ms: if parsed.side == OrderSide::Buy {
                self.purchase_lock_ms()
            } else {
                0
            },
            unlock_at_ms: None,
            available_cash_cents: self.owner_available_cash(owner_id),
            levels: Vec::new(),
            self_match_skipped: false,
            weighted_average_price_cents: None,
            partial_fill: false,
            unfilled_qty: 0,
            selected_quote_id: None,
            quote_generation: 0,
            book_source: "order_book".to_string(),
            trigger_price_cents: parsed.trigger_price_cents,
            trigger_reference: matches!(
                parsed.kind,
                RequestOrderKind::Stop
                    | RequestOrderKind::StopLimit
                    | RequestOrderKind::TrailingStop
            )
            .then_some(parsed.trigger_reference),
            trail_offset_bps: parsed.trail_offset_bps,
            peg_offset_bps: parsed.peg_offset_bps,
            pegged_price_cents: parsed.pegged_price_cents,
            latency_ticks,
            queue_ttl_ticks: profile.queue_ttl_ticks,
            buyer_fee_cents: 0,
            taker_fee_bps: profile.taker_fee_bps,
            maker_fee_bps: profile.maker_fee_bps,
            maker_rebate_bps: profile.maker_rebate_bps,
            trade_hold_profile: profile.trade_hold_profile.clone(),
            trade_hold_ms: self.purchase_lock_ms(),
        }
    }
}
