//! Order preview computation against the current book.

use domain::enums::TradePlatform;
use std::collections::BTreeMap;

use crate::error::WorldError;
use crate::market::book_index::BookQueryStats;
use crate::market::matching::{SimMatch, simulate_match_for_world_with_stats};
use crate::market::orders::order_price_limit;
use crate::market::orders::parse::ParsedOrder;
use crate::market::requests::{OrderRequest, RequestOrderKind};
use crate::market::state::OrderSide;
use crate::market::views::{OrderPreview, OrderPreviewLevel};
use crate::valuation::mul_div_sat;

fn preview_levels(sim: &SimMatch, side: OrderSide) -> Vec<OrderPreviewLevel> {
    let mut levels: BTreeMap<i64, u64> = BTreeMap::new();
    for fill in &sim.fills {
        let entry = levels.entry(fill.price_cents).or_insert(0);
        *entry = entry.saturating_add(fill.qty);
    }
    let mut levels: Vec<OrderPreviewLevel> = levels
        .into_iter()
        .map(|(price_cents, qty)| OrderPreviewLevel {
            price_cents,
            qty,
            gross_cents: price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
        })
        .collect();
    if side == OrderSide::Sell {
        levels.reverse();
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

fn preview_fee_and_net(
    world: &crate::world::World,
    owner_id: &str,
    side: OrderSide,
    sim: &SimMatch,
) -> (i64, i64) {
    if side != OrderSide::Sell {
        return (0, 0);
    }
    let fee_cents = sim
        .fills
        .iter()
        .map(|fill| {
            let gross = fill
                .price_cents
                .saturating_mul(i64::try_from(fill.qty).unwrap_or(i64::MAX));
            world.seller_fee_cents(owner_id, gross)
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
        let price_limit = order_price_limit(parsed, false)?;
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
        );
        Ok((self.preview_from_sim(owner_id, parsed, &sim), stats))
    }

    fn preview_from_sim(
        &self,
        owner_id: &str,
        parsed: &ParsedOrder,
        sim: &SimMatch,
    ) -> OrderPreview {
        let resting_qty = match parsed.kind {
            RequestOrderKind::Market => 0,
            RequestOrderKind::Limit | RequestOrderKind::Iceberg => sim.remaining_qty,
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
        let escrow_required_cents = if parsed.side == OrderSide::Buy {
            sim.gross_cents
                .saturating_add(if parsed.kind == RequestOrderKind::Market {
                    0
                } else {
                    resting_notional_cents
                })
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
            RequestOrderKind::Market => worst_fill_price_cents.or(sim.best_price_cents),
            RequestOrderKind::Limit | RequestOrderKind::Iceberg => parsed.price_cents,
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
            levels: preview_levels(sim, parsed.side),
            self_match_skipped: sim.skipped_own,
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
