//! Market read queries: quotes/stats, order book views, candles aggregation
//! and owner order/ladder listings.

use crate::error::WorldError;
use crate::market::book::{
    aggregate_levels, iceberg_view, ladder_view, mid_and_spread, order_view,
};
use crate::market::candles::aggregate_candles;
use crate::market::query_views::{
    CandleInterval, MarketQuote, MarketQuoteLite, OrderBookView, OrderStatusFilter,
};
use crate::market::state::{Candle, OrderSide};
use crate::market::views::{IcebergView, LadderView, OrderView};
use crate::valuation::{self, mul_div_sat};

#[derive(Default)]
struct QuoteStats {
    change_24h_bps: Option<i64>,
    change_7d_bps: Option<i64>,
    volume_24h_qty: u64,
    volume_24h_gross_cents: i64,
    high_24h_cents: Option<i64>,
    low_24h_cents: Option<i64>,
    sparkline: Vec<i64>,
}

fn compute_quote_stats(
    sku_state: &crate::market::SkuMarketState,
    current_tick: u64,
    ticks_per_day: u64,
    include_sparkline: bool,
) -> QuoteStats {
    let window_start = current_tick.saturating_sub(ticks_per_day.saturating_sub(1));
    let mut out = QuoteStats::default();
    for candle in &sku_state.candles {
        if candle.tick < window_start {
            continue;
        }
        out.volume_24h_qty = out.volume_24h_qty.saturating_add(candle.volume_qty);
        out.volume_24h_gross_cents = out
            .volume_24h_gross_cents
            .saturating_add(candle.volume_gross_cents);
        out.high_24h_cents = Some(
            out.high_24h_cents
                .map_or(candle.high_cents, |high| high.max(candle.high_cents)),
        );
        out.low_24h_cents = Some(
            out.low_24h_cents
                .map_or(candle.low_cents, |low| low.min(candle.low_cents)),
        );
    }
    let current_price = sku_state
        .last_price_cents
        .unwrap_or(sku_state.reference_price_cents);
    if !sku_state.candles.is_empty() {
        let older = sku_state
            .candles
            .iter()
            .rfind(|candle| candle.tick < window_start)
            .map(|candle| candle.close_cents);
        let baseline = older.or_else(|| sku_state.candles.first().map(|candle| candle.open_cents));
        out.change_24h_bps = baseline.and_then(|base| {
            if base > 0 {
                Some(mul_div_sat(
                    current_price.saturating_sub(base),
                    10_000,
                    base,
                ))
            } else {
                None
            }
        });
    }
    let current_day = current_tick / ticks_per_day.max(1);
    if !sku_state.daily_candles.is_empty() {
        let older = sku_state
            .daily_candles
            .iter()
            .rfind(|candle| candle.tick.saturating_add(7) <= current_day)
            .map(|candle| candle.close_cents);
        let baseline = older.or_else(|| {
            sku_state
                .daily_candles
                .first()
                .map(|candle| candle.open_cents)
        });
        out.change_7d_bps = baseline.and_then(|base| {
            if base > 0 {
                Some(mul_div_sat(
                    current_price.saturating_sub(base),
                    10_000,
                    base,
                ))
            } else {
                None
            }
        });
    }
    if include_sparkline {
        out.sparkline = sku_state
            .candles
            .iter()
            .rev()
            .take(48)
            .map(|candle| candle.close_cents)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
    }
    out
}

/// Minimal quote fields needed by simulation/bot decision paths (no candle
/// stats or sparklines).
#[derive(Debug, Clone, Copy)]
#[allow(clippy::struct_field_names)]
pub(crate) struct QuoteCore {
    /// Fair Value Mark in cents for the viewer.
    pub fvm_cents: i64,
    /// Public best bid price.
    pub best_bid_cents: Option<i64>,
    /// Public best ask price.
    pub best_ask_cents: Option<i64>,
}

struct QuoteInputs<'a> {
    seed_price_cents: i64,
    liquidity_tier: &'a str,
    reference_price_cents: i64,
    fvm_cents: i64,
    confidence_bps: i64,
    best_bid_cents: Option<i64>,
    best_ask_cents: Option<i64>,
    mid_cents: Option<i64>,
    spread_bps: Option<i64>,
    last_price_cents: Option<i64>,
    stats: QuoteStats,
}

impl crate::world::World {
    /// Lightweight quote (reference, FVM, public top of book) for internal
    /// simulation callers that do not need candle statistics.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub(crate) fn quote_core(
        &self,
        sku: &str,
        viewer: Option<&str>,
    ) -> Result<QuoteCore, WorldError> {
        let (fvm_cents, _, best_bid_cents, best_ask_cents) =
            valuation::fvm_and_public_book_for_viewer(
                &self.market,
                sku,
                viewer,
                &self.rules.valuation,
            )?;
        Ok(QuoteCore {
            fvm_cents,
            best_bid_cents,
            best_ask_cents,
        })
    }

    /// Market reference price for `sku` without building a full quote.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn market_reference_price(&self, sku: &str) -> Result<i64, WorldError> {
        let seed = self.market.require_seed(sku)?;
        Ok(self
            .market
            .skus
            .get(sku)
            .map_or(seed.seed_price_cents, |state| state.reference_price_cents))
    }

    fn quote_inputs<'a>(
        &'a self,
        sku: &str,
        viewer: Option<&str>,
        books: Option<&valuation::TopOfBookSnapshot>,
        include_sparkline: bool,
    ) -> Result<QuoteInputs<'a>, WorldError> {
        let seed = self.market.require_seed(sku)?;
        let fallback;
        let state = if let Some(state) = self.market.skus.get(sku) {
            state
        } else {
            fallback = crate::market::SkuMarketState::seeded(seed.seed_price_cents);
            &fallback
        };
        let (fvm_cents, confidence_bps, best_bid, best_ask) = if let Some(books) = books {
            valuation::fvm_and_public_book_for_viewer_with_book(
                &self.market,
                sku,
                viewer,
                &self.rules.valuation,
                books,
            )?
        } else {
            valuation::fvm_and_public_book_for_viewer(
                &self.market,
                sku,
                viewer,
                &self.rules.valuation,
            )?
        };
        let (mid_cents, spread_bps) = mid_and_spread(best_bid, best_ask);
        let tick_ms = self.rules.tick_ms.max(1);
        let current_tick = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1)).unwrap_or(288);
        let quote_stats =
            compute_quote_stats(state, current_tick, ticks_per_day, include_sparkline);
        Ok(QuoteInputs {
            seed_price_cents: seed.seed_price_cents,
            liquidity_tier: seed.liquidity_tier.as_str(),
            reference_price_cents: state.reference_price_cents,
            fvm_cents,
            confidence_bps,
            best_bid_cents: best_bid,
            best_ask_cents: best_ask,
            mid_cents,
            spread_bps,
            last_price_cents: state.last_price_cents,
            stats: quote_stats,
        })
    }

    /// Returns a quote and market stats summary for `sku`.
    ///
    /// When `viewer` is supplied, `fvm_cents` excludes the viewer's own book
    /// quotes (bounded by the tick-move cap).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn quote(&self, sku: &str, viewer: Option<&str>) -> Result<MarketQuote, WorldError> {
        let inputs = self.quote_inputs(sku, viewer, None, true)?;
        Ok(MarketQuote {
            sku: sku.to_string(),
            seed_price_cents: inputs.seed_price_cents,
            reference_price_cents: inputs.reference_price_cents,
            fvm_cents: inputs.fvm_cents,
            confidence_bps: inputs.confidence_bps,
            best_bid_cents: inputs.best_bid_cents,
            best_ask_cents: inputs.best_ask_cents,
            mid_cents: inputs.mid_cents,
            spread_bps: inputs.spread_bps,
            last_price_cents: inputs.last_price_cents,
            change_24h_bps: inputs.stats.change_24h_bps,
            change_7d_bps: inputs.stats.change_7d_bps,
            volume_24h_qty: inputs.stats.volume_24h_qty,
            volume_24h_gross_cents: inputs.stats.volume_24h_gross_cents,
            sparkline: inputs.stats.sparkline,
            high_24h_cents: inputs.stats.high_24h_cents,
            low_24h_cents: inputs.stats.low_24h_cents,
            liquidity_tier: inputs.liquidity_tier.to_string(),
        })
    }

    /// Returns a quote and market stats summary for `sku` using a
    /// precomputed [`valuation::TopOfBookSnapshot`] instead of rescanning the
    /// order book. Results match [`World::quote`] for the same world state and
    /// viewer; rebuild the snapshot after any mutation or tick.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn quote_with_book(
        &self,
        sku: &str,
        viewer: Option<&str>,
        books: &valuation::TopOfBookSnapshot,
    ) -> Result<MarketQuote, WorldError> {
        let inputs = self.quote_inputs(sku, viewer, Some(books), true)?;
        Ok(MarketQuote {
            sku: sku.to_string(),
            seed_price_cents: inputs.seed_price_cents,
            reference_price_cents: inputs.reference_price_cents,
            fvm_cents: inputs.fvm_cents,
            confidence_bps: inputs.confidence_bps,
            best_bid_cents: inputs.best_bid_cents,
            best_ask_cents: inputs.best_ask_cents,
            mid_cents: inputs.mid_cents,
            spread_bps: inputs.spread_bps,
            last_price_cents: inputs.last_price_cents,
            change_24h_bps: inputs.stats.change_24h_bps,
            change_7d_bps: inputs.stats.change_7d_bps,
            volume_24h_qty: inputs.stats.volume_24h_qty,
            volume_24h_gross_cents: inputs.stats.volume_24h_gross_cents,
            sparkline: inputs.stats.sparkline,
            high_24h_cents: inputs.stats.high_24h_cents,
            low_24h_cents: inputs.stats.low_24h_cents,
            liquidity_tier: inputs.liquidity_tier.to_string(),
        })
    }

    /// Returns a compact quote without the sparkline using a precomputed
    /// [`valuation::TopOfBookSnapshot`].
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn quote_lite_with_book(
        &self,
        sku: &str,
        viewer: Option<&str>,
        books: &valuation::TopOfBookSnapshot,
    ) -> Result<MarketQuoteLite, WorldError> {
        let inputs = self.quote_inputs(sku, viewer, Some(books), false)?;
        Ok(MarketQuoteLite {
            reference_price_cents: inputs.reference_price_cents,
            fvm_cents: inputs.fvm_cents,
            confidence_bps: inputs.confidence_bps,
            best_bid_cents: inputs.best_bid_cents,
            best_ask_cents: inputs.best_ask_cents,
            mid_cents: inputs.mid_cents,
            spread_bps: inputs.spread_bps,
            last_price_cents: inputs.last_price_cents,
            change_24h_bps: inputs.stats.change_24h_bps,
            change_7d_bps: inputs.stats.change_7d_bps,
            volume_24h_qty: inputs.stats.volume_24h_qty,
            volume_24h_gross_cents: inputs.stats.volume_24h_gross_cents,
            high_24h_cents: inputs.stats.high_24h_cents,
            low_24h_cents: inputs.stats.low_24h_cents,
        })
    }

    /// Builds the aggregated public order book (top `depth` levels per side,
    /// iceberg tips only) with optional own-order markers for `viewer`.
    /// `fvm_cents` is own-quote-excluded when a viewer is supplied.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn order_book(
        &self,
        sku: &str,
        viewer: Option<&str>,
        depth: usize,
    ) -> Result<OrderBookView, WorldError> {
        let seed = self.market.require_seed(sku)?;
        let depth = depth.clamp(1, 100);
        let bids = aggregate_levels(&self.market, sku, OrderSide::Buy, viewer, Some(depth));
        let asks = aggregate_levels(&self.market, sku, OrderSide::Sell, viewer, Some(depth));
        let best_bid = bids.first().map(|level| level.price_cents);
        let best_ask = asks.first().map(|level| level.price_cents);
        let (mid_cents, spread_bps) = mid_and_spread(best_bid, best_ask);
        let fallback;
        let state = if let Some(state) = self.market.skus.get(sku) {
            state
        } else {
            fallback = crate::market::SkuMarketState::seeded(seed.seed_price_cents);
            &fallback
        };
        let mut own_orders = Vec::new();
        if let Some(viewer) = viewer {
            let mut owned: Vec<&crate::market::state::Order> = self
                .market
                .book_index
                .open_ids_for_owner(viewer)
                .filter_map(|id| self.market.orders.get(id))
                .filter(|order| order.sku == sku && order.status.is_open())
                .collect();
            owned.sort_by(|a, b| {
                b.created_at_ms
                    .cmp(&a.created_at_ms)
                    .then_with(|| b.id.cmp(&a.id))
            });
            own_orders = owned.into_iter().map(order_view).collect();
        }
        Ok(OrderBookView {
            sku: sku.to_string(),
            bids,
            asks,
            best_bid_cents: best_bid,
            best_ask_cents: best_ask,
            mid_cents,
            spread_bps,
            last_price_cents: state.last_price_cents,
            reference_price_cents: state.reference_price_cents,
            fvm_cents: valuation::fvm_for_viewer(&self.market, sku, viewer, &self.rules.valuation)?,
            own_orders,
        })
    }

    /// Returns bounded OHLCV candles for `sku` aggregated to `interval`
    /// (`5m` tick candles, `1h` from ticks, `1d` from daily buckets).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn candles(
        &self,
        sku: &str,
        interval: CandleInterval,
        limit: usize,
    ) -> Result<Vec<Candle>, WorldError> {
        let seed = self.market.require_seed(sku)?;
        let fallback;
        let state = if let Some(state) = self.market.skus.get(sku) {
            state
        } else {
            fallback = crate::market::SkuMarketState::seeded(seed.seed_price_cents);
            &fallback
        };
        let limit = limit.clamp(1, 500);
        let tick_ms = self.rules.tick_ms.max(1);
        let aggregated = match interval {
            CandleInterval::FiveMinutes => state.candles.clone(),
            CandleInterval::OneHour => {
                let ticks_per_hour = u64::try_from((3_600_000i64 / tick_ms).max(1)).unwrap_or(12);
                aggregate_candles(&state.candles, ticks_per_hour, tick_ms)
            }
            CandleInterval::OneDay => state.daily_candles.clone(),
        };
        let skip = aggregated.len().saturating_sub(limit);
        Ok(aggregated.into_iter().skip(skip).collect())
    }

    /// Lists orders belonging to `owner_id` filtered by status.
    #[must_use]
    pub fn orders_for_owner(&self, owner_id: &str, filter: OrderStatusFilter) -> Vec<OrderView> {
        let mut orders: Vec<&crate::market::state::Order> = self
            .market
            .book_index
            .all_ids_for_owner(owner_id)
            .filter_map(|id| self.market.orders.get(id))
            .filter(|order| {
                order.owner_id == owner_id
                    && match filter {
                        OrderStatusFilter::Open => order.status.is_open(),
                        OrderStatusFilter::History => order.status.is_terminal(),
                        OrderStatusFilter::All => true,
                    }
            })
            .collect();
        orders.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        orders.into_iter().map(order_view).collect()
    }

    /// Lists ladders belonging to `owner_id` (newest first).
    #[must_use]
    pub fn ladders_for_owner(&self, owner_id: &str) -> Vec<LadderView> {
        let mut ladders: Vec<&crate::market::state::Ladder> = self
            .market
            .ladders
            .values()
            .filter(|ladder| ladder.owner_id == owner_id)
            .collect();
        ladders.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        ladders
            .into_iter()
            .map(|ladder| ladder_view(&self.market, ladder))
            .collect()
    }

    /// Lists iceberg groups belonging to `owner_id` (newest first).
    #[must_use]
    pub fn icebergs_for_owner(&self, owner_id: &str) -> Vec<IcebergView> {
        let mut groups: Vec<&crate::market::state::Iceberg> = self
            .market
            .icebergs
            .values()
            .filter(|group| group.owner_id == owner_id)
            .collect();
        groups.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        groups.into_iter().map(iceberg_view).collect()
    }

    /// Returns a single order view by id (public helper for tests/ops).
    #[must_use]
    pub fn order_view_by_id(&self, order_id: &str) -> Option<OrderView> {
        self.market.orders.get(order_id).map(order_view)
    }

    /// Whether a SKU is stackable (quantity-based) in this world.
    #[must_use]
    pub fn sku_is_stackable(&self, sku: &str) -> bool {
        self.market.seed(sku).is_some_and(|seed| seed.stackable)
    }
}
