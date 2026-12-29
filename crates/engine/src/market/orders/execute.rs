//! Order placement orchestration: validation, matching loop and resting /
//! terminal order finalization.

use crate::error::WorldError;
use crate::inventory::SellPlan;
use crate::market::matching::{
    SimMatch, consume_sell_escrow, on_iceberg_child_filled, order_add_fill,
    simulate_match_for_world,
};
use crate::market::orders::parse::ParsedOrder;
use crate::market::orders::taker::TakerState;
use crate::market::requests::{MarketOrderSelection, OrderRequest, RequestOrderKind};
use crate::market::settlement::FillParams;
use crate::market::state::{OrderEscrow, OrderKind, OrderSide, OrderStatus};
use crate::market::views::{PlaceOrderOutcome, TradeView};
use domain::enums::TradePlatform;

/// Internal unwind marker used when an in-place tick order fails after it
/// already mutated world state; `run_one_tick` rolls back and replays safely.
#[derive(Debug)]
pub(crate) struct OrderAtomicityAbort;

#[cfg(test)]
thread_local! {
    static FAIL_NEXT_ORDER_AFTER_MUTATION: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    static PANIC_NEXT_ORDER_AFTER_MUTATION: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    static INJECTED_ORDER_FAILURE_FIRED: std::cell::Cell<bool> =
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

fn validate_owner_actor(world: &crate::world::World, owner_id: &str) -> Result<(), WorldError> {
    if owner_id.trim().is_empty() {
        return Err(WorldError::InvalidQty(
            "owner id must not be empty".to_string(),
        ));
    }
    world.ensure_actor_can_act(owner_id)
}

fn validate_required_cash(
    world: &crate::world::World,
    owner_id: &str,
    parsed: &ParsedOrder,
    sim: &SimMatch,
) -> Result<(), WorldError> {
    if parsed.side != OrderSide::Buy {
        return Ok(());
    }
    let required = match parsed.kind {
        RequestOrderKind::Market | RequestOrderKind::Stop | RequestOrderKind::TrailingStop => {
            sim.gross_cents
        }
        RequestOrderKind::Limit
        | RequestOrderKind::Iceberg
        | RequestOrderKind::StopLimit
        | RequestOrderKind::Pegged => {
            let rest_notional = parsed
                .price_cents
                .unwrap_or(0)
                .saturating_mul(i64::try_from(sim.remaining_qty).unwrap_or(i64::MAX));
            let rest_fee_reserve = world.maker_fee_reserve_cents(rest_notional);
            sim.gross_cents
                .saturating_add(rest_notional)
                .saturating_add(rest_fee_reserve)
        }
    };
    let available = world.owner_available_cash(owner_id);
    let required_total = if world.rules.simulation.order_profile.advanced_fees_active() {
        let taker_bps =
            i64::try_from(world.rules.simulation.order_profile.taker_fee_bps).unwrap_or(0);
        let buyer_fee = domain::money::mul_div_half_up(sim.gross_cents, taker_bps, 10_000)
            .unwrap_or(0)
            .max(0);
        required.saturating_add(buyer_fee)
    } else {
        required
    };
    if available < required_total {
        return Err(WorldError::InsufficientFunds {
            required_cents: required_total,
            available_cents: available,
        });
    }
    Ok(())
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

    fn run_taker_matching(
        &mut self,
        taker: &mut TakerState,
        price_limit: Option<i64>,
        selected_quote_id: Option<&str>,
        need_derived_levels: bool,
        now_ms: i64,
    ) -> Result<Vec<TradeView>, WorldError> {
        let opposite_side = taker.side.opposite();
        // Freeze the derived ladder once for the whole taker walk so preview
        // and execution consume identical levels/prices/quote ids even when
        // fills later change desk inventory skew/generation. When simulation
        // produced no fills at all, execution cannot fill this walk either.
        let mut derived_levels = if need_derived_levels && self.liquidity_executable_enabled() {
            let book = self.liquidity_book(&taker.sku)?;
            let levels = match opposite_side {
                OrderSide::Buy => book.bids,
                OrderSide::Sell => book.asks,
            };
            if let Some(quote_id) = selected_quote_id {
                levels
                    .into_iter()
                    .filter(|level| level.quote_id == quote_id)
                    .collect()
            } else {
                levels
            }
        } else {
            Vec::new()
        };
        let mut pending_fills: Vec<crate::market::liquidity::PendingLiquidityFill> = Vec::new();
        let mut trades = Vec::new();
        while taker.remaining_qty > 0 {
            let taker_promo_sell =
                taker.side == OrderSide::Sell && self.escrow_touches_promo(&taker.escrow);
            let real_maker_id = if selected_quote_id.is_some() {
                None
            } else {
                self.find_best_maker(
                    &taker.sku,
                    opposite_side,
                    &taker.owner_id,
                    price_limit,
                    taker_promo_sell,
                )
            };
            let real_price = real_maker_id
                .as_deref()
                .and_then(|id| self.market.orders.get(id))
                .and_then(|order| order.price_cents);
            let derived_candidate = self
                .best_derived_maker_quote_from_levels(
                    &taker.sku,
                    opposite_side,
                    &derived_levels,
                    &taker.owner_id,
                    price_limit,
                    taker_promo_sell,
                )
                .and_then(|quote| {
                    derived_levels
                        .iter()
                        .position(|level| level.quote_id == quote.quote_id)
                        .map(|index| (index, quote))
                });
            let choose_derived = match (real_price, &derived_candidate) {
                (None, Some(_)) => true,
                (None, None) => break,
                (Some(_), None) => false,
                (Some(real), Some((_, quote))) => match opposite_side {
                    OrderSide::Sell => quote.price_cents < real,
                    OrderSide::Buy => quote.price_cents > real,
                },
            };
            if choose_derived {
                let Some((index, quote)) = derived_candidate else {
                    break;
                };
                let fill_qty = taker.remaining_qty.min(quote.remaining_qty);
                if fill_qty == 0 {
                    break;
                }
                let Some(trade) =
                    self.settle_derived_quote_fill(taker, &quote, fill_qty, now_ms)?
                else {
                    break;
                };
                if let Some(level) = derived_levels.get_mut(index) {
                    level.remaining_qty = level.remaining_qty.saturating_sub(fill_qty);
                }
                pending_fills.push(crate::market::liquidity::PendingLiquidityFill {
                    desk_actor: quote.owner_id.clone(),
                    sku: quote.sku.clone(),
                    side: quote.side,
                    qty: fill_qty,
                });
                trades.push(trade);
                continue;
            }
            let Some(maker_id) = real_maker_id else {
                break;
            };
            if !self.fill_against_maker(taker, &maker_id, now_ms, &mut trades)? {
                break;
            }
        }
        self.apply_liquidity_fill_batch(&pending_fills);
        Ok(trades)
    }

    /// Executes one targeted auto-buy fill against a specific resting sell
    /// limit order using the standard matching/settlement pipeline. All
    /// validation happens before any mutation so failures are atomic.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn execute_auto_buy_fill_internal(
        &mut self,
        request: &crate::auto_buy::AutoBuyFillRequest,
    ) -> Result<TradeView, WorldError> {
        validate_owner_actor(self, &request.buyer_id)?;
        if request.qty == 0 {
            return Err(WorldError::InvalidQty(
                "auto-buy quantity must be positive".to_string(),
            ));
        }
        let maker = self
            .market
            .orders
            .get(&request.maker_order_id)
            .cloned()
            .ok_or(WorldError::OrderNotFound)?;
        self.ensure_sku_tradable(&maker.sku)?;
        if maker.side != OrderSide::Sell
            || maker.kind != OrderKind::Limit
            || !maker.status.is_open()
            || maker.remaining_qty < request.qty
        {
            return Err(WorldError::NoLiquidity);
        }
        if maker.owner_id == request.buyer_id {
            return Err(WorldError::SelfMatch);
        }
        let Some(price) = maker.price_cents else {
            return Err(WorldError::InvalidPrice(
                "resting ask is missing a price".to_string(),
            ));
        };
        if price <= 0 || price > request.max_price_cents {
            return Err(WorldError::InvalidPrice(
                "resting ask exceeds the auto-buy price limit".to_string(),
            ));
        }
        let gross_cents = price
            .checked_mul(i64::try_from(request.qty).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidPrice("fill notional overflow".to_string()))?;
        if self.owner_available_cash(&request.buyer_id) < gross_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: gross_cents,
                available_cents: self.owner_available_cash(&request.buyer_id),
            });
        }
        // Pre-validate escrowed units so settlement cannot fail mid-way.
        if maker.escrow.instance_ids.is_empty() {
            let lot_units: u64 = maker.escrow.stack_lots.iter().map(|lot| lot.qty).sum();
            if lot_units < request.qty {
                return Err(WorldError::InsufficientItems {
                    sku: maker.sku.clone(),
                    requested: request.qty,
                    available: lot_units,
                });
            }
        } else {
            let needed =
                usize::try_from(request.qty).map_err(|_| WorldError::InsufficientItems {
                    sku: maker.sku.clone(),
                    requested: request.qty,
                    available: u64::try_from(maker.escrow.instance_ids.len()).unwrap_or(0),
                })?;
            if maker.escrow.instance_ids.len() < needed {
                return Err(WorldError::InsufficientItems {
                    sku: maker.sku.clone(),
                    requested: request.qty,
                    available: u64::try_from(maker.escrow.instance_ids.len()).unwrap_or(0),
                });
            }
            for id in maker.escrow.instance_ids.iter().take(needed) {
                let Some(instance) = self.inventory.instances.get(id) else {
                    return Err(WorldError::InsufficientItems {
                        sku: maker.sku.clone(),
                        requested: request.qty,
                        available: 0,
                    });
                };
                if instance.sku != maker.sku
                    || instance.owner_id != maker.owner_id
                    || instance.escrow_order_id.is_none()
                {
                    return Err(WorldError::InsufficientItems {
                        sku: maker.sku.clone(),
                        requested: request.qty,
                        available: 0,
                    });
                }
            }
        }
        if !self.market.seeds.contains_key(&maker.sku) {
            return Err(WorldError::InvalidSku(maker.sku.clone()));
        }
        let order_id = self.allocate_order_id();
        let mut taker = TakerState {
            order_id: order_id.clone(),
            owner_id: request.buyer_id.clone(),
            sku: maker.sku.clone(),
            side: OrderSide::Buy,
            kind: RequestOrderKind::Market,
            price_cents: None,
            qty: request.qty,
            tip_qty: None,
            iceberg_id: None,
            remaining_qty: request.qty,
            filled_qty: 0,
            filled_notional_cents: 0,
            escrow: OrderEscrow::default(),
            peg_offset_bps: None,
        };
        let mut trades = Vec::new();
        let filled = self.fill_against_maker(
            &mut taker,
            &request.maker_order_id,
            request.now_ms,
            &mut trades,
        )?;
        if !filled {
            return Err(WorldError::NoLiquidity);
        }
        let (order, _) = self.finalize_taker(taker, request.now_ms)?;
        self.prune_terminal_orders();
        let trade = trades.into_iter().next().ok_or(WorldError::NoLiquidity)?;
        debug_assert_eq!(order.id, order_id);
        debug_assert_eq!(order.status, OrderStatus::Filled);
        if trade.buyer_id == crate::market::MARKET_MAKER_ACTOR_ID
            || trade.seller_id == crate::market::MARKET_MAKER_ACTOR_ID
        {
            self.market_maker_after_trade(request.now_ms);
        }
        self.refresh_agent_accounting_if_bot(&trade.buyer_id);
        self.refresh_agent_accounting_if_bot(&trade.seller_id);
        Ok(trade)
    }

    #[allow(clippy::too_many_lines)]
    fn fill_against_maker(
        &mut self,
        taker: &mut TakerState,
        maker_id: &str,
        now_ms: i64,
        trades: &mut Vec<TradeView>,
    ) -> Result<bool, WorldError> {
        let Some(maker_snapshot) = self.market.orders.get(maker_id).cloned() else {
            return Ok(false);
        };
        let Some(price) = maker_snapshot.price_cents else {
            return Ok(false);
        };
        let fill_qty = taker.remaining_qty.min(maker_snapshot.remaining_qty);
        if fill_qty == 0 {
            return Ok(false);
        }
        let Some(gross_cents) = price.checked_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX))
        else {
            return Err(WorldError::InvalidPrice(
                "fill notional overflow".to_string(),
            ));
        };
        let maker_buy = maker_snapshot.side == OrderSide::Buy;
        let (buyer_id_pre, seller_id_pre) = if maker_buy {
            (maker_snapshot.owner_id.clone(), taker.owner_id.clone())
        } else {
            (taker.owner_id.clone(), maker_snapshot.owner_id.clone())
        };
        let (buyer_fee_pre, _seller_fee_pre, _rebate_pre) =
            self.compute_market_fill_fees(gross_cents, taker.side, &seller_id_pre);
        let required_pre = if maker_buy {
            buyer_fee_pre
        } else {
            gross_cents.saturating_add(buyer_fee_pre)
        };
        let available_pre = self.owner_available_cash(&buyer_id_pre);
        if available_pre < required_pre {
            return Err(WorldError::InsufficientFunds {
                required_cents: required_pre,
                available_cents: available_pre,
            });
        }
        if maker_buy && maker_snapshot.escrow.cash_cents < gross_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: gross_cents,
                available_cents: maker_snapshot.escrow.cash_cents,
            });
        }
        let sold_units = if maker_buy {
            consume_sell_escrow(&mut taker.escrow, fill_qty)?
        } else {
            let Some(maker_mut) = self.market.orders.get_mut(maker_id) else {
                return Ok(false);
            };
            consume_sell_escrow(&mut maker_mut.escrow, fill_qty)?
        };
        if maker_buy && let Some(maker_mut) = self.market.orders.get_mut(maker_id) {
            maker_mut.escrow.cash_cents = maker_mut
                .escrow
                .cash_cents
                .saturating_sub(gross_cents)
                .max(0);
        }
        let maker_after = if let Some(maker_mut) = self.market.orders.get_mut(maker_id) {
            order_add_fill(maker_mut, fill_qty, price, self.world_time_ms);
            maker_mut.clone()
        } else {
            return Ok(false);
        };
        self.market.sync_order_index(&maker_snapshot);
        if let Some(maker_iceberg_id) = maker_after.iceberg_id.as_deref() {
            if let Some(group) = self.market.icebergs.get_mut(maker_iceberg_id) {
                group.filled_qty = group.filled_qty.saturating_add(fill_qty);
            }
            if maker_after.status == OrderStatus::Filled {
                on_iceberg_child_filled(&mut self.market, &maker_after, self.world_time_ms)?;
            }
        }
        let (buyer_id, seller_id) = if maker_buy {
            (maker_after.owner_id.clone(), taker.owner_id.clone())
        } else {
            (taker.owner_id.clone(), maker_after.owner_id.clone())
        };
        let mut related_ids = vec![taker.order_id.clone(), maker_id.to_string()];
        if let Some(iceberg) = &maker_after.iceberg_id {
            related_ids.push(iceberg.clone());
        }
        if let Some(iceberg) = &taker.iceberg_id {
            related_ids.push(iceberg.clone());
        }
        let trade = self.settle_fill_deferred(
            &FillParams {
                buyer_id: &buyer_id,
                seller_id: &seller_id,
                sku: &taker.sku,
                qty: fill_qty,
                unit_price_cents: price,
                gross_cents,
                side: taker.side,
                order_id: Some(&taker.order_id),
                maker_order_id: Some(maker_id),
                maker_buy,
                related_ids,
                now_ms,
                venue: domain::enums::Venue::Market,
            },
            sold_units,
        )?;
        trades.push(trade);
        taker.remaining_qty -= fill_qty;
        taker.filled_qty = taker.filled_qty.saturating_add(fill_qty);
        taker.filled_notional_cents = taker.filled_notional_cents.saturating_add(gross_cents);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};

    use super::*;
    use crate::world::{World, initialize_new_world};

    const T0: i64 = 1_700_006_400_000;

    fn populated_world(seed: u64) -> World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
        let catalog = parse_catalog(&catalog_text).expect("catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let mut content = parse_content(&documents).expect("content parses");
        let bands: BTreeMap<String, u32> = [
            "market_maker",
            "flipper",
            "sniper",
            "collector_fund",
            "whale",
            "unboxer_alchemist",
            "casual_cohort",
            "analyst",
        ]
        .into_iter()
        .map(|archetype| (archetype.to_string(), 4_u32))
        .collect();
        content.config.simulation.population.enabled = true;
        content.config.simulation.population.include_founders = false;
        content.config.simulation.population.bands = bands;
        content.config.simulation.population.stress_multiplier_bps = 10_000;
        content.config.simulation.population.max_active = 64;
        content.config.simulation.population.max_archived = 64;
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
        world.rules.booms.enabled = false;
        world.world_events.active_booms.clear();
        world
            .world_events
            .events
            .retain(|event| event.tier != "boom");
        world.vault.promo_campaigns.clear();
        world.vault.promos.clear();
        world.vault.promo_overhangs.clear();
        world.world_events.content.promo_campaigns.clear();
        world.world_time_ms = T0;
        world
    }

    #[test]
    fn in_place_tick_order_failure_rolls_back_and_replays_atomically() {
        let mut baseline = populated_world(777);
        baseline.advance_ticks(1);
        let expected = baseline.to_snapshot_value().expect("baseline snapshot");

        let mut injected = populated_world(777);
        INJECTED_ORDER_FAILURE_FIRED.with(|flag| flag.set(false));
        FAIL_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
        injected.advance_ticks(1);

        assert!(
            INJECTED_ORDER_FAILURE_FIRED.with(std::cell::Cell::get),
            "tick must execute at least one in-place order"
        );
        assert!(!injected.tick_in_progress);
        assert!(!injected.tick_safe_mode);
        assert!(!injected.order_mutation_started);
        assert_eq!(
            injected.to_snapshot_value().expect("injected snapshot"),
            expected,
            "failed in-place order must roll back and replay identically"
        );
    }

    #[test]
    fn in_place_tick_order_failure_replays_prior_ticks_in_checkpoint_window() {
        let mut baseline = populated_world(779);
        for _ in 0..5 {
            baseline.advance_ticks(1);
        }
        let expected = baseline.to_snapshot_value().expect("baseline snapshot");

        let mut injected = populated_world(779);
        for _ in 0..4 {
            injected.advance_ticks(1);
        }
        assert!(injected.tick_checkpoint_snapshot.is_some());
        INJECTED_ORDER_FAILURE_FIRED.with(|flag| flag.set(false));
        FAIL_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
        injected.advance_ticks(1);

        assert!(
            INJECTED_ORDER_FAILURE_FIRED.with(std::cell::Cell::get),
            "fifth tick must execute at least one in-place order"
        );
        assert!(!injected.tick_in_progress);
        assert!(!injected.tick_safe_mode);
        assert!(!injected.order_mutation_started);
        assert_eq!(
            injected.to_snapshot_value().expect("injected snapshot"),
            expected,
            "checkpoint rollback must replay prior window ticks before safe retry"
        );
    }

    #[test]
    fn in_place_tick_order_failure_refreshes_checkpoint_after_external_partition_mutation() {
        let mut baseline = populated_world(780);
        baseline.advance_ticks(2);
        let now = baseline.world_time_ms;
        let _ = baseline.create_profile(
            "External Mutation",
            domain::enums::Difficulty::Standard,
            None,
            now,
        );
        baseline.advance_ticks(1);
        let expected = baseline.to_snapshot_value().expect("baseline snapshot");

        let mut injected = populated_world(780);
        injected.advance_ticks(2);
        let now = injected.world_time_ms;
        let _ = injected.create_profile(
            "External Mutation",
            domain::enums::Difficulty::Standard,
            None,
            now,
        );
        INJECTED_ORDER_FAILURE_FIRED.with(|flag| flag.set(false));
        FAIL_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
        injected.advance_ticks(1);

        assert!(INJECTED_ORDER_FAILURE_FIRED.with(std::cell::Cell::get));
        assert_eq!(
            injected.to_snapshot_value().expect("injected snapshot"),
            expected,
            "external CowSlot mutation must invalidate the old checkpoint window"
        );
    }

    #[test]
    fn tick_panic_resets_transient_flags() {
        let mut world = populated_world(778);
        PANIC_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.advance_ticks(1);
        }));
        assert!(outcome.is_err(), "injected panic must unwind");
        assert!(!world.tick_in_progress);
        assert!(!world.tick_safe_mode);
        assert!(!world.order_mutation_started);
    }
}
