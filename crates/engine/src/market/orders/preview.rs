//! Order preview computation against the current book.

use domain::enums::TradePlatform;
use std::collections::BTreeMap;

use crate::error::WorldError;
use crate::market::book_index::BookQueryStats;
use crate::market::matching::{SimMatch, simulate_match_for_world_with_stats};
use crate::market::orders::order_price_limit;
use crate::market::orders::parse::ParsedOrder;
use crate::market::requests::{MarketOrderSelection, OrderRequest, RequestOrderKind};
use crate::market::state::OrderSide;
use crate::market::views::{OrderPreview, OrderPreviewLevel};
use crate::valuation::mul_div_sat;

struct LevelAccum {
    qty: u64,
    owner_labels: Vec<String>,
    quote_ids: Vec<String>,
    sources: Vec<String>,
}

fn preview_levels(
    world: &crate::world::World,
    sim: &SimMatch,
    side: OrderSide,
) -> Vec<OrderPreviewLevel> {
    let mut levels: BTreeMap<i64, LevelAccum> = BTreeMap::new();
    for fill in &sim.fills {
        let derived = crate::market::is_liquidity_quote_id(&fill.maker_order_id);
        let entry = levels
            .entry(fill.price_cents)
            .or_insert_with(|| LevelAccum {
                qty: 0,
                owner_labels: Vec::new(),
                quote_ids: Vec::new(),
                sources: Vec::new(),
            });
        entry.qty = entry.qty.saturating_add(fill.qty);
        let owner_label = crate::economy::public_actor_label(world, &fill.maker_owner_id);
        if !entry.owner_labels.contains(&owner_label) {
            entry.owner_labels.push(owner_label);
        }
        let source = if derived {
            crate::market::LIQUIDITY_DESK_SOURCE.to_string()
        } else {
            "order_book".to_string()
        };
        if !entry.sources.contains(&source) {
            entry.sources.push(source);
        }
        if derived && !entry.quote_ids.contains(&fill.maker_order_id) {
            entry.quote_ids.push(fill.maker_order_id.clone());
        }
    }
    let mut levels: Vec<OrderPreviewLevel> = levels
        .into_iter()
        .map(|(price_cents, acc)| OrderPreviewLevel {
            level: 0,
            price_cents,
            qty: acc.qty,
            cumulative_qty: 0,
            gross_cents: price_cents.saturating_mul(i64::try_from(acc.qty).unwrap_or(i64::MAX)),
            owner_labels: acc.owner_labels,
            quote_ids: acc.quote_ids,
            sources: acc.sources,
        })
        .collect();
    if side == OrderSide::Sell {
        levels.reverse();
    }
    let mut cumulative = 0u64;
    for (index, level) in levels.iter_mut().enumerate() {
        cumulative = cumulative.saturating_add(level.qty);
        level.level = u8::try_from(index + 1).unwrap_or(u8::MAX);
        level.cumulative_qty = cumulative;
    }
    levels
}

fn preview_slippage_bps(side: OrderSide, sim: &SimMatch, average: Option<i64>) -> i64 {
    match (sim.best_price_cents, average) {
        (Some(best), Some(avg)) if best > 0 && sim.filled_qty > 0 => match side {
            OrderSide::Buy => mul_div_sat(avg.saturating_sub(best), 10_000, best),
            OrderSide::Sell => mul_div_sat(best.saturating_sub(avg), 10_000, best),
        }
        .max(0),
        _ => 0,
    }
}

fn preview_book_source(sim: &SimMatch, liquidity_enabled: bool, selected_quote: bool) -> String {
    let mut filled_derived = false;
    let mut filled_real = false;
    for fill in &sim.fills {
        if crate::market::is_liquidity_quote_id(&fill.maker_order_id) {
            filled_derived = true;
        } else {
            filled_real = true;
        }
    }
    if filled_derived {
        crate::market::LIQUIDITY_DESK_SOURCE.to_string()
    } else if filled_real {
        "order_book".to_string()
    } else if liquidity_enabled || selected_quote {
        crate::market::LIQUIDITY_DESK_SOURCE.to_string()
    } else {
        "order_book".to_string()
    }
}

/// Validates post-simulation selection guards (slippage cap).
pub(crate) fn validate_selection_after_sim(
    parsed: &ParsedOrder,
    sim: &SimMatch,
) -> Result<(), WorldError> {
    let Some(max_slippage) = parsed.max_slippage_bps else {
        return Ok(());
    };
    if sim.filled_qty == 0 {
        return Ok(());
    }
    let average = Some(mul_div_sat(
        sim.gross_cents,
        1,
        i64::try_from(sim.filled_qty).unwrap_or(1),
    ));
    let slippage = preview_slippage_bps(parsed.side, sim, average);
    if slippage > max_slippage {
        return Err(WorldError::MarketQuoteStale {
            quote_id: parsed.quote_id.clone().unwrap_or_default(),
            reason: "slippage_exceeded".to_string(),
        });
    }
    Ok(())
}

fn preview_fee_and_net(
    world: &crate::world::World,
    owner_id: &str,
    side: OrderSide,
    sim: &SimMatch,
) -> (i64, i64) {
    if side != OrderSide::Sell {
        return (0, 0);
    }
    let advanced = world.rules.simulation.order_profile.advanced_fees_active();
    let taker_bps = i64::try_from(world.rules.simulation.order_profile.taker_fee_bps).unwrap_or(0);
    let fee_cents = sim
        .fills
        .iter()
        .map(|fill| {
            let gross = fill
                .price_cents
                .saturating_mul(i64::try_from(fill.qty).unwrap_or(i64::MAX));
            if advanced {
                domain::money::mul_div_half_up(gross, taker_bps, 10_000)
                    .unwrap_or(0)
                    .max(0)
            } else {
                world.seller_fee_cents(owner_id, gross)
            }
        })
        .fold(0i64, i64::saturating_add);
    (fee_cents, sim.gross_cents.saturating_sub(fee_cents))
}

impl crate::world::World {
    pub(crate) fn build_order_preview(
        &self,
        owner_id: &str,
        parsed: &ParsedOrder,
    ) -> Result<OrderPreview, WorldError> {
        Ok(self.build_order_preview_with_stats(owner_id, parsed)?.0)
    }

    fn build_order_preview_with_stats(
        &self,
        owner_id: &str,
        parsed: &ParsedOrder,
    ) -> Result<(OrderPreview, BookQueryStats), WorldError> {
        let profile = &self.rules.simulation.order_profile;
        let latency_pending = parsed.kind == RequestOrderKind::Limit
            && profile.advanced_orders_enabled
            && profile.latency_ticks.min(profile.max_latency_ticks) > 0;
        if matches!(
            parsed.kind,
            RequestOrderKind::Stop
                | RequestOrderKind::StopLimit
                | RequestOrderKind::TrailingStop
                | RequestOrderKind::Pegged
        ) || latency_pending
        {
            let preview = self.build_advanced_preview(owner_id, parsed);
            return Ok((preview, BookQueryStats::default()));
        }
        let price_limit =
            crate::market::orders::parse::order_price_limit_with_selection(parsed, false)?;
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
        let (sim, stats) = simulate_match_for_world_with_stats(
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
        validate_selection_after_sim(parsed, &sim)?;
        Ok((self.preview_from_sim(owner_id, parsed, &sim), stats))
    }

    #[allow(clippy::too_many_lines)]
    fn preview_from_sim(
        &self,
        owner_id: &str,
        parsed: &ParsedOrder,
        sim: &SimMatch,
    ) -> OrderPreview {
        let profile = &self.rules.simulation.order_profile;
        let resting_qty = match parsed.kind {
            RequestOrderKind::Market | RequestOrderKind::Stop | RequestOrderKind::TrailingStop => 0,
            RequestOrderKind::Limit
            | RequestOrderKind::Iceberg
            | RequestOrderKind::StopLimit
            | RequestOrderKind::Pegged => sim.remaining_qty,
        };
        let limit_price = parsed.price_cents.or_else(|| match parsed.kind {
            RequestOrderKind::Market => order_price_limit(parsed, false).ok().flatten(),
            _ => None,
        });
        let resting_notional_cents = limit_price
            .unwrap_or(0)
            .saturating_mul(i64::try_from(resting_qty).unwrap_or(i64::MAX));
        let average_fill_price_cents = if sim.filled_qty > 0 {
            Some(mul_div_sat(
                sim.gross_cents,
                1,
                i64::try_from(sim.filled_qty).unwrap_or(1),
            ))
        } else {
            None
        };
        let worst_fill_price_cents =
            sim.fills
                .iter()
                .map(|fill| fill.price_cents)
                .reduce(|worst, price| match parsed.side {
                    OrderSide::Buy => worst.max(price),
                    OrderSide::Sell => worst.min(price),
                });
        let slippage_bps = preview_slippage_bps(parsed.side, sim, average_fill_price_cents);
        let (fee_cents, net_proceeds_cents) = preview_fee_and_net(self, owner_id, parsed.side, sim);
        let buyer_fee_cents = if self.rules.simulation.order_profile.advanced_fees_active()
            && parsed.side == OrderSide::Buy
            && sim.filled_qty > 0
        {
            let bps = i64::try_from(self.rules.simulation.order_profile.taker_fee_bps).unwrap_or(0);
            domain::money::mul_div_half_up(sim.gross_cents, bps, 10_000)
                .unwrap_or(0)
                .max(0)
        } else {
            0
        };
        let escrow_required_cents = if parsed.side == OrderSide::Buy {
            let resting_required = if matches!(
                parsed.kind,
                RequestOrderKind::Market | RequestOrderKind::Stop | RequestOrderKind::TrailingStop
            ) {
                0
            } else {
                resting_notional_cents
                    .saturating_add(self.maker_fee_reserve_cents(resting_notional_cents))
            };
            sim.gross_cents
                .saturating_add(buyer_fee_cents)
                .saturating_add(resting_required)
        } else {
            0
        };
        let lock_ms = if parsed.side == OrderSide::Buy {
            self.purchase_lock_ms()
        } else {
            0
        };
        let unlock_at_ms = if parsed.side == OrderSide::Buy && sim.filled_qty > 0 {
            Some(self.world_time_ms.saturating_add(lock_ms))
        } else {
            None
        };
        let confirm_price_cents = match parsed.kind {
            RequestOrderKind::Market | RequestOrderKind::Stop | RequestOrderKind::TrailingStop => {
                worst_fill_price_cents.or(sim.best_price_cents)
            }
            RequestOrderKind::Limit
            | RequestOrderKind::Iceberg
            | RequestOrderKind::StopLimit
            | RequestOrderKind::Pegged => parsed.price_cents,
        };
        OrderPreview {
            kind: parsed.kind.as_str().to_string(),
            side: parsed.side,
            sku: parsed.sku.clone(),
            qty: parsed.qty,
            price_cents: parsed.price_cents,
            tip_qty: parsed.tip_qty,
            confirm_price_cents,
            best_price_cents: sim.best_price_cents,
            average_fill_price_cents,
            worst_fill_price_cents,
            slippage_bps,
            immediate_fill_qty: sim.filled_qty,
            immediate_gross_cents: sim.gross_cents,
            fee_cents,
            net_proceeds_cents,
            resting_qty,
            resting_notional_cents,
            estimated_gross_cents: sim.gross_cents.saturating_add(resting_notional_cents),
            escrow_required_cents,
            escrow_required_units: if parsed.side == OrderSide::Sell {
                parsed.qty
            } else {
                0
            },
            lock_ms,
            unlock_at_ms,
            available_cash_cents: self.owner_available_cash(owner_id),
            levels: preview_levels(self, sim, parsed.side),
            self_match_skipped: sim.skipped_own,
            weighted_average_price_cents: average_fill_price_cents,
            partial_fill: parsed.kind == RequestOrderKind::Market
                && sim.filled_qty > 0
                && sim.filled_qty < parsed.qty,
            // Only IOC market orders have an "unfilled" remainder; limit /
            // iceberg remainders rest in the book and are reported via
            // `resting_qty`.
            unfilled_qty: if parsed.kind == RequestOrderKind::Market {
                parsed.qty.saturating_sub(sim.filled_qty)
            } else {
                0
            },
            selected_quote_id: parsed.quote_id.clone(),
            quote_generation: if self.liquidity_executable_enabled() {
                self.liquidity_book(&parsed.sku)
                    .map_or(0, |book| book.generation)
            } else {
                0
            },
            book_source: preview_book_source(
                sim,
                self.liquidity_executable_enabled(),
                parsed.quote_id.is_some(),
            ),
            trigger_price_cents: parsed.trigger_price_cents,
            trigger_reference: (parsed.kind == RequestOrderKind::Stop
                || parsed.kind == RequestOrderKind::StopLimit
                || parsed.kind == RequestOrderKind::TrailingStop)
                .then_some(parsed.trigger_reference),
            trail_offset_bps: parsed.trail_offset_bps,
            peg_offset_bps: parsed.peg_offset_bps,
            pegged_price_cents: parsed.pegged_price_cents,
            latency_ticks: if profile.advanced_orders_enabled
                && parsed.kind == RequestOrderKind::Limit
            {
                profile.latency_ticks.min(profile.max_latency_ticks)
            } else {
                0
            },
            queue_ttl_ticks: profile.queue_ttl_ticks,
            buyer_fee_cents,
            taker_fee_bps: profile.taker_fee_bps,
            maker_fee_bps: profile.maker_fee_bps,
            maker_rebate_bps: profile.maker_rebate_bps,
            trade_hold_profile: profile.trade_hold_profile.clone(),
            trade_hold_ms: self.purchase_lock_ms(),
        }
    }

    /// Previews a limit/market/iceberg order against the current book without
    /// mutating state.
    ///
    /// # Errors
    ///
    /// Returns validation errors for unknown SKUs, bad quantities/prices,
    /// malformed icebergs or unavailable sell items.
    pub fn preview_order(
        &self,
        owner_id: &str,
        request: &OrderRequest,
    ) -> Result<OrderPreview, WorldError> {
        let parsed = self.parse_order_request(request)?;
        self.build_order_preview(owner_id, &parsed)
    }

    /// Previews an order with additive T36 selection/guard fields.
    ///
    /// # Errors
    ///
    /// Returns the same validation/stale-selection errors as preview plus
    /// generation/slippage/price-cap conflicts.
    pub fn preview_order_with_selection(
        &self,
        owner_id: &str,
        request: &OrderRequest,
        selection: &MarketOrderSelection,
    ) -> Result<OrderPreview, WorldError> {
        let parsed = self.parse_order_request_with_selection(request, selection)?;
        self.build_order_preview(owner_id, &parsed)
    }

    /// Previews an order and returns deterministic book-query work counters
    /// (for complexity bounds and diagnostics).
    ///
    /// # Errors
    ///
    /// Returns the same validation errors as [`World::preview_order`].
    pub fn preview_order_with_stats(
        &self,
        owner_id: &str,
        request: &OrderRequest,
    ) -> Result<(OrderPreview, BookQueryStats), WorldError> {
        let parsed = self.parse_order_request(request)?;
        self.build_order_preview_with_stats(owner_id, &parsed)
    }
}
