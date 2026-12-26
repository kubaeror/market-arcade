//! Pure order-book aggregation and market view builders.
//!
//! All public book views read the transient per-SKU [`crate::market::MarketBookIndex`]
//! maintained on `MarketState`, so they cost `O(levels)` rather than scanning
//! every stored order in the world.

use crate::market::book_index::{BookLevelOwner, BookQueryStats, OrderSource};
use crate::market::query_views::OrderBookLevel;
use crate::market::state::{Iceberg, Ladder, MarketState, Order, OrderSide, OrderStatus};
use crate::market::views::{IcebergView, LadderChildView, LadderView, OrderView};

/// Aggregates open limit orders for `side` on `sku`, best price first, with
/// deterministic query-work counters.
///
/// Iceberg hidden reserves are not orders in `market.orders`, so only visible
/// tips are included. `viewer` marks the viewer's own quantity per level.
/// Existing `OrderBookLevel` fields keep their API shape; source classification
/// comes from per-owner level metadata rather than a hardcoded legacy actor id.
#[must_use]
pub fn aggregate_levels_with_stats(
    market: &MarketState,
    sku: &str,
    side: OrderSide,
    viewer: Option<&str>,
    depth: Option<usize>,
) -> (Vec<OrderBookLevel>, BookQueryStats) {
    let mut stats = BookQueryStats::default();
    let Some(levels) = market.book_index.side_levels(sku, side) else {
        return (Vec::new(), stats);
    };
    stats.visit_sku();
    let limit = depth.unwrap_or(usize::MAX);
    let mut rows: Vec<(i64, &crate::market::book_index::SideLevel)> = match side {
        OrderSide::Buy => levels
            .iter()
            .rev()
            .take(limit)
            .map(|(&price, level)| (price, level))
            .collect(),
        OrderSide::Sell => levels
            .iter()
            .take(limit)
            .map(|(&price, level)| (price, level))
            .collect(),
    };
    stats.visit_level(rows.len());
    let mut cumulative = 0u64;
    let out = rows
        .drain(..)
        .map(|(price_cents, level)| {
            cumulative = cumulative.saturating_add(level.qty);
            OrderBookLevel {
                price_cents,
                qty: level.qty,
                order_count: level.orders.len(),
                cumulative_qty: cumulative,
                own_qty: viewer.map_or(0, |owner| level.owner_qty(owner)),
                market_maker_qty: level.source_qty(OrderSource::BackedMarketMaker),
                market_maker_order_count: level.source_count(OrderSource::BackedMarketMaker),
            }
        })
        .collect();
    (out, stats)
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
    aggregate_levels_with_stats(market, sku, side, viewer, depth).0
}

/// Per-owner/source breakdown for one aggregated price level.
#[must_use]
pub fn level_owners(
    market: &MarketState,
    sku: &str,
    side: OrderSide,
    price_cents: i64,
) -> Vec<BookLevelOwner> {
    market.book_index.level_owners(sku, side, price_cents)
}

/// Resting order ids at one price level in FIFO `(seq, order_id)` order.
#[must_use]
pub fn level_order_ids(
    market: &MarketState,
    sku: &str,
    side: OrderSide,
    price_cents: i64,
) -> Vec<String> {
    market.book_index.level_order_ids(sku, side, price_cents)
}

/// Returns the best bid/ask from indexed price levels.
#[must_use]
pub fn best_bid_ask(
    market: &MarketState,
    sku: &str,
    _viewer: Option<&str>,
) -> (Option<i64>, Option<i64>) {
    (
        market
            .book_index
            .best_level(sku, OrderSide::Buy)
            .map(|(price, _)| price),
        market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price),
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
