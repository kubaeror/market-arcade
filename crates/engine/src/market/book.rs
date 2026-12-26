//! Pure order-book aggregation and market view builders.

use std::collections::BTreeMap;

use crate::market::query_views::OrderBookLevel;
use crate::market::state::{
    Iceberg, Ladder, MarketState, Order, OrderKind, OrderSide, OrderStatus,
};
use crate::market::views::{IcebergView, LadderChildView, LadderView, OrderView};

/// One price bucket while aggregating open orders.
#[derive(Default, Clone, Copy)]
struct Bucket {
    qty: u64,
    order_count: usize,
    own_qty: u64,
    market_maker_qty: u64,
    market_maker_order_count: usize,
}

/// Aggregates open limit orders for `side` on `sku`, best price first.
///
/// Iceberg hidden reserves are not orders in `market.orders`, so only visible
/// tips are included. `viewer` marks the viewer's own quantity per level.
#[must_use]
pub fn aggregate_levels(
    market: &MarketState,
    sku: &str,
    side: OrderSide,
    viewer: Option<&str>,
    depth: Option<usize>,
) -> Vec<OrderBookLevel> {
    let mut buckets: BTreeMap<i64, Bucket> = BTreeMap::new();
    for order in market.orders.values() {
        if order.sku != sku
            || order.side != side
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.kind != OrderKind::Limit
        {
            continue;
        }
        let Some(price) = order.price_cents else {
            continue;
        };
        let bucket = buckets.entry(price).or_default();
        bucket.qty = bucket.qty.saturating_add(order.remaining_qty);
        bucket.order_count += 1;
        if viewer.is_some_and(|owner| order.owner_id == owner) {
            bucket.own_qty = bucket.own_qty.saturating_add(order.remaining_qty);
        }
        if order.owner_id == crate::market::MARKET_MAKER_ACTOR_ID {
            bucket.market_maker_qty = bucket.market_maker_qty.saturating_add(order.remaining_qty);
            bucket.market_maker_order_count = bucket.market_maker_order_count.saturating_add(1);
        }
    }
    let mut levels: Vec<(i64, Bucket)> = match side {
        OrderSide::Buy => buckets.into_iter().rev().collect(),
        OrderSide::Sell => buckets.into_iter().collect(),
    };
    if let Some(depth) = depth {
        levels.truncate(depth);
    }
    let mut cumulative = 0u64;
    levels
        .into_iter()
        .map(|(price_cents, bucket)| {
            cumulative = cumulative.saturating_add(bucket.qty);
            OrderBookLevel {
                price_cents,
                qty: bucket.qty,
                order_count: bucket.order_count,
                cumulative_qty: cumulative,
                own_qty: bucket.own_qty,
                market_maker_qty: bucket.market_maker_qty,
                market_maker_order_count: bucket.market_maker_order_count,
            }
        })
        .collect()
}

/// Returns the best bid/ask from aggregated levels.
#[must_use]
pub fn best_bid_ask(
    market: &MarketState,
    sku: &str,
    viewer: Option<&str>,
) -> (Option<i64>, Option<i64>) {
    let bids = aggregate_levels(market, sku, OrderSide::Buy, viewer, Some(1));
    let asks = aggregate_levels(market, sku, OrderSide::Sell, viewer, Some(1));
    (
        bids.first().map(|level| level.price_cents),
        asks.first().map(|level| level.price_cents),
    )
}

/// Computes mid price and spread bps from best bid/ask.
#[must_use]
pub fn mid_and_spread(best_bid: Option<i64>, best_ask: Option<i64>) -> (Option<i64>, Option<i64>) {
    match (best_bid, best_ask) {
        (Some(bid), Some(ask)) => {
            let mid = bid.saturating_add(ask) / 2;
            let spread_bps = if mid > 0 {
                Some(crate::valuation::mul_div_sat(
                    ask.saturating_sub(bid),
                    10_000,
                    mid,
                ))
            } else {
                None
            };
            (Some(mid), spread_bps)
        }
        _ => (None, None),
    }
}

/// Builds a view of one stored order.
#[must_use]
pub fn order_view(order: &Order) -> OrderView {
    OrderView::from(order)
}

/// Builds a ladder view with derived progress and child order rows.
#[must_use]
pub fn ladder_view(market: &MarketState, ladder: &Ladder) -> LadderView {
    let mut children = Vec::with_capacity(ladder.child_order_ids.len());
    let mut filled_qty = 0u64;
    let mut remaining_escrow_cents = 0i64;
    let mut remaining_escrow_units = 0u64;
    let mut all_filled = true;
    let mut any_filled = false;
    for order_id in &ladder.child_order_ids {
        let Some(order) = market.orders.get(order_id) else {
            all_filled = false;
            continue;
        };
        let filled = order.filled_qty;
        filled_qty = filled_qty.saturating_add(filled);
        if filled > 0 {
            any_filled = true;
        }
        if order.status != OrderStatus::Filled {
            all_filled = false;
        }
        if order.status.is_open() {
            remaining_escrow_cents = remaining_escrow_cents.saturating_add(order.escrow.cash_cents);
            remaining_escrow_units = remaining_escrow_units.saturating_add(order.escrow_units());
        }
        children.push(LadderChildView {
            order_id: order.id.clone(),
            price_cents: order.price_cents.unwrap_or_default(),
            qty: order.qty,
            filled_qty: filled,
            remaining_qty: order.remaining_qty,
            status: order.status,
        });
    }
    let status = if ladder.cancelled {
        "cancelled"
    } else if all_filled && !children.is_empty() {
        "filled"
    } else if any_filled {
        "partial"
    } else {
        "open"
    };
    LadderView {
        id: ladder.id.clone(),
        owner_id: ladder.owner_id.clone(),
        sku: ladder.sku.clone(),
        display_name: None,
        side: ladder.side,
        total_qty: ladder.total_qty,
        start_price_cents: ladder.start_price_cents,
        end_price_cents: ladder.end_price_cents,
        steps: ladder.steps,
        distribution: ladder.distribution,
        created_at_ms: ladder.created_at_ms,
        cancelled: ladder.cancelled,
        cancelled_at_ms: ladder.cancelled_at_ms,
        status: status.to_string(),
        filled_qty,
        remaining_escrow_cents,
        remaining_escrow_units,
        children,
    }
}

/// Builds an iceberg group view.
#[must_use]
pub fn iceberg_view(iceberg: &Iceberg) -> IcebergView {
    IcebergView {
        id: iceberg.id.clone(),
        owner_id: iceberg.owner_id.clone(),
        sku: iceberg.sku.clone(),
        display_name: None,
        side: iceberg.side,
        price_cents: iceberg.price_cents,
        tip_qty: iceberg.tip_qty,
        total_qty: iceberg.total_qty,
        filled_qty: iceberg.filled_qty,
        hidden_qty: iceberg.hidden_qty,
        current_order_id: iceberg.current_order_id.clone(),
        status: iceberg.status,
        created_at_ms: iceberg.created_at_ms,
        cancelled_at_ms: iceberg.cancelled_at_ms,
    }
}
