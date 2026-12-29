//! Market read queries: quotes/stats, order book views, candles aggregation
//! and owner order/ladder listings.

use crate::error::WorldError;
use crate::market::book::{aggregate_levels, iceberg_view, ladder_view, mid_and_spread};
use crate::market::candles::aggregate_candles;
use crate::market::liquidity::LiquidityQuoteLevel;
use crate::market::query_views::{
    CandleInterval, MARKET_DEPTH_MAX_LEVELS, MARKET_DEPTH_MAX_OFFERS,
    MARKET_DEPTH_MAX_OFFERS_PER_LEVEL, MarketDepthBook, MarketDepthLevel, MarketDepthOffer,
    MarketDepthSummary, MarketQuote, MarketQuoteLite, OrderBookLevel, OrderBookView,
    OrderStatusFilter,
};
use crate::market::state::{Candle, OrderSide};
use crate::market::views::{IcebergView, LadderView, OrderView};
use crate::valuation::{self, mul_div_sat};

/// Bounded samples used for untouched derived 24h high/low statistics.
const DERIVED_QUOTE_SAMPLES: u64 = 24;

type DepthLevelAccum = (u64, usize, Vec<MarketDepthOffer>);

struct MergedLiquidityRow {
    qty: u64,
    order_count: usize,
    own_qty: u64,
    market_maker_qty: u64,
    market_maker_order_count: usize,
}

/// Merges real aggregated levels with derived account-backed liquidity levels
/// by price for public book views (best-first, cumulative quantity, depth cap).
fn merge_liquidity_levels(
    real: Vec<OrderBookLevel>,
    derived: Option<&[LiquidityQuoteLevel]>,
    side: OrderSide,
    viewer: Option<&str>,
    depth: usize,
) -> Vec<OrderBookLevel> {
    let Some(derived) = derived.filter(|levels| !levels.is_empty()) else {
        return real;
    };
    let empty_row = || MergedLiquidityRow {
        qty: 0,
        order_count: 0,
        own_qty: 0,
        market_maker_qty: 0,
        market_maker_order_count: 0,
    };
    let mut by_price: std::collections::BTreeMap<i64, MergedLiquidityRow> =
        std::collections::BTreeMap::new();
    for level in real {
        let entry = by_price.entry(level.price_cents).or_insert_with(empty_row);
        entry.qty = entry.qty.saturating_add(level.qty);
        entry.order_count = entry.order_count.saturating_add(level.order_count);
        entry.own_qty = entry.own_qty.saturating_add(level.own_qty);
        entry.market_maker_qty = entry
            .market_maker_qty
            .saturating_add(level.market_maker_qty);
        entry.market_maker_order_count = entry
            .market_maker_order_count
            .saturating_add(level.market_maker_order_count);
    }
    for level in derived {
        if level.side != side || !level.executable || level.remaining_qty == 0 {
            continue;
        }
        let entry = by_price.entry(level.price_cents).or_insert_with(empty_row);
        entry.qty = entry.qty.saturating_add(level.remaining_qty);
        entry.order_count = entry.order_count.saturating_add(1);
        if viewer == Some(level.owner_id.as_str()) {
            entry.own_qty = entry.own_qty.saturating_add(level.remaining_qty);
        }
        entry.market_maker_qty = entry.market_maker_qty.saturating_add(level.remaining_qty);
        entry.market_maker_order_count = entry.market_maker_order_count.saturating_add(1);
    }
    let mut rows: Vec<(i64, MergedLiquidityRow)> = by_price.into_iter().collect();
    match side {
        OrderSide::Buy => rows.reverse(),
        OrderSide::Sell => {}
    }
    rows.truncate(depth);
    let mut cumulative = 0u64;
    rows.into_iter()
        .map(|(price_cents, row)| {
            cumulative = cumulative.saturating_add(row.qty);
            OrderBookLevel {
                price_cents,
                qty: row.qty,
                order_count: row.order_count,
                cumulative_qty: cumulative,
                own_qty: row.own_qty,
                market_maker_qty: row.market_maker_qty,
                market_maker_order_count: row.market_maker_order_count,
            }
        })
        .collect()
}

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

/// Compact screener quote fields: no sparkline/high/low history; only the
/// values rendered/filtered by the Screener read model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenerQuoteCore {
    pub reference_price_cents: i64,
    pub fvm_cents: i64,
    pub confidence_bps: i64,
    pub best_bid_cents: Option<i64>,
    pub best_ask_cents: Option<i64>,
    pub spread_bps: Option<i64>,
    pub change_24h_bps: Option<i64>,
    pub change_7d_bps: Option<i64>,
    pub volume_24h_qty: u64,
    pub volume_24h_gross_cents: i64,
}

/// Minimal price fields for all-SKU list/scan read models: reference, FVM,
/// executable top-of-book and stored 24h volume (no derived candle stats or
/// sparkline history). Used to avoid computing dozens of derived samples per
/// SKU while filtering/sorting the full catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarketPriceCore {
    /// Speed-aware reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Best bid price (real + executable derived liquidity).
    pub best_bid_cents: Option<i64>,
    /// Best ask price (real + executable derived liquidity).
    pub best_ask_cents: Option<i64>,
    /// 24h volume quantity from stored candles (derived untouched volume is 0).
    pub volume_24h_qty: u64,
    /// 24h gross volume in cents from stored candles.
    pub volume_24h_gross_cents: i64,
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
    volatility_bps: i64,
    spread_hint_bps: i64,
    mid_offset_bps: i64,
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
        let (fvm_cents, _, mut best_bid_cents, mut best_ask_cents) =
            valuation::fvm_and_public_book_for_viewer_derived(
                &self.market,
                sku,
                viewer,
                &self.derived_market_state(sku)?,
                &self.rules.valuation,
            )?;
        if self.liquidity_executable_enabled() {
            let (derived_bid, derived_ask) = self.derived_best_bid_ask(sku, viewer);
            best_bid_cents = match (best_bid_cents, derived_bid) {
                (Some(real), Some(derived)) => Some(real.max(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
            best_ask_cents = match (best_ask_cents, derived_ask) {
                (Some(real), Some(derived)) => Some(real.min(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
        }
        Ok(QuoteCore {
            fvm_cents,
            best_bid_cents,
            best_ask_cents,
        })
    }

    /// Market reference price for `sku` without building a full quote.
    ///
    /// Untouched SKUs derive the same pure speed-aware reference read by
    /// quotes/candles/Vault/index; touched states keep precedence.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn market_reference_price(&self, sku: &str) -> Result<i64, WorldError> {
        if let Some(state) = self.market.skus.get(sku) {
            let seed = self.market.require_seed(sku)?;
            let min_price = self.rules.valuation.reference.min_price_cents.max(1);
            let seed_price = if state.seed_price_cents > 0 {
                state.seed_price_cents
            } else {
                seed.seed_price_cents
            };
            let anchor = seed_price.max(min_price);
            let volatility = &self.rules.simulation.volatility;
            let collar_min_bps = i64::try_from(volatility.collar_min_bps)
                .unwrap_or(3_500)
                .clamp(1, 9_999);
            let collar_max_bps = i64::try_from(volatility.collar_max_bps)
                .unwrap_or(25_000)
                .max(10_001);
            let collar_min_cents = valuation::scale_bps(anchor, collar_min_bps).max(min_price);
            let collar_max_cents =
                valuation::scale_bps(anchor, collar_max_bps).max(collar_min_cents);
            return Ok(state
                .reference_price_cents
                .max(min_price)
                .clamp(collar_min_cents, collar_max_cents));
        }
        Ok(self.derived_market_state(sku)?.reference_cents)
    }

    /// Minimal price view for all-SKU list/scan read models. Uses the
    /// precomputed top-of-book snapshot and executable derived liquidity but
    /// skips the expensive derived multi-sample candle statistics/sparkline.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn quote_price_core_with_book(
        &self,
        sku: &str,
        viewer: Option<&str>,
        books: &valuation::TopOfBookSnapshot,
    ) -> Result<MarketPriceCore, WorldError> {
        let derived = self.derived_market_state(sku)?;
        let state = self.market.skus.get(sku);
        let (fvm_cents, _, mut best_bid, mut best_ask) =
            valuation::fvm_and_public_book_for_viewer_with_book_derived(
                &self.market,
                sku,
                viewer,
                &derived,
                &self.rules.valuation,
                books,
            )?;
        if self.liquidity_executable_enabled() {
            let (derived_bid, derived_ask) = self.derived_best_bid_ask(sku, viewer);
            best_bid = match (best_bid, derived_bid) {
                (Some(real), Some(derived)) => Some(real.max(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
            best_ask = match (best_ask, derived_ask) {
                (Some(real), Some(derived)) => Some(real.min(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
        }
        let mut volume_24h_qty = 0u64;
        let mut volume_24h_gross_cents = 0i64;
        if let Some(state) = state
            && !state.candles.is_empty()
        {
            let tick_ms = self.rules.tick_ms.max(1);
            let current_tick = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
            let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1)).unwrap_or(288);
            let window_start = current_tick.saturating_sub(ticks_per_day.saturating_sub(1));
            for candle in &state.candles {
                if candle.tick < window_start {
                    continue;
                }
                volume_24h_qty = volume_24h_qty.saturating_add(candle.volume_qty);
                volume_24h_gross_cents =
                    volume_24h_gross_cents.saturating_add(candle.volume_gross_cents);
            }
        }
        Ok(MarketPriceCore {
            reference_price_cents: derived.reference_cents,
            fvm_cents,
            best_bid_cents: best_bid,
            best_ask_cents: best_ask,
            volume_24h_qty,
            volume_24h_gross_cents,
        })
    }

    /// Full screener row quote without sparkline/high/low derived samples.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn quote_screener_core_with_book(
        &self,
        sku: &str,
        viewer: Option<&str>,
        books: &valuation::TopOfBookSnapshot,
    ) -> Result<ScreenerQuoteCore, WorldError> {
        let derived = self.derived_market_state(sku)?;
        let state = self.market.skus.get(sku);
        let (fvm_cents, confidence_bps, mut best_bid, mut best_ask) =
            valuation::fvm_and_public_book_for_viewer_with_book_derived(
                &self.market,
                sku,
                viewer,
                &derived,
                &self.rules.valuation,
                books,
            )?;
        if self.liquidity_executable_enabled() {
            let (derived_bid, derived_ask) = self.derived_best_bid_ask(sku, viewer);
            best_bid = match (best_bid, derived_bid) {
                (Some(real), Some(derived)) => Some(real.max(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
            best_ask = match (best_ask, derived_ask) {
                (Some(real), Some(derived)) => Some(real.min(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
        }
        let (_, spread_bps) = mid_and_spread(best_bid, best_ask);
        let tick_ms = self.rules.tick_ms.max(1);
        let current_tick = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1)).unwrap_or(288);
        let quote_stats = if let Some(state) = state
            && (!state.candles.is_empty() || !state.daily_candles.is_empty())
        {
            compute_quote_stats(state, current_tick, ticks_per_day, false)
        } else {
            self.derived_screener_stats(sku, current_tick, ticks_per_day)?
        };
        Ok(ScreenerQuoteCore {
            reference_price_cents: derived.reference_cents,
            fvm_cents,
            confidence_bps,
            best_bid_cents: best_bid,
            best_ask_cents: best_ask,
            spread_bps,
            change_24h_bps: quote_stats.change_24h_bps,
            change_7d_bps: quote_stats.change_7d_bps,
            volume_24h_qty: quote_stats.volume_24h_qty,
            volume_24h_gross_cents: quote_stats.volume_24h_gross_cents,
        })
    }

    fn derived_screener_stats(
        &self,
        sku: &str,
        current_tick: u64,
        ticks_per_day: u64,
    ) -> Result<QuoteStats, WorldError> {
        let tick_ms = self.rules.tick_ms.max(1);
        let elapsed = self.world_time_ms.saturating_sub(self.created_at_ms).max(0);
        let ticks_elapsed = u64::try_from(elapsed.div_euclid(tick_ms)).unwrap_or(0);
        if ticks_elapsed == 0 {
            return Ok(QuoteStats::default());
        }
        let current_price = self.derived_market_state(sku)?.reference_cents;
        let price_at_tick = |tick: u64| -> Result<i64, WorldError> {
            let at_ms = i64::try_from(tick)
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms);
            Ok(self
                .derived_market_state_at_world_time(sku, at_ms)?
                .reference_cents)
        };
        let history_ticks = ticks_elapsed.min(ticks_per_day).max(1);
        let baseline_tick = current_tick.saturating_sub(history_ticks);
        let baseline = price_at_tick(baseline_tick)?.max(1);
        let change_24h_bps = Some(mul_div_sat(
            current_price.saturating_sub(baseline),
            10_000,
            baseline,
        ));
        let week_ticks = ticks_per_day.saturating_mul(7);
        let history_7d = ticks_elapsed.min(week_ticks).max(1);
        let baseline_7d = price_at_tick(current_tick.saturating_sub(history_7d))?.max(1);
        let change_7d_bps = Some(mul_div_sat(
            current_price.saturating_sub(baseline_7d),
            10_000,
            baseline_7d,
        ));
        Ok(QuoteStats {
            change_24h_bps,
            change_7d_bps,
            ..QuoteStats::default()
        })
    }

    /// Exact 24h change bps without building the other quote statistics.
    /// Matches `quote`/`quote_lite_with_book` for both touched and untouched
    /// SKUs so all-SKU scanners can rank candidates cheaply.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn change_24h_bps_for_sku(&self, sku: &str) -> Result<Option<i64>, WorldError> {
        self.market.require_seed(sku)?;
        let tick_ms = self.rules.tick_ms.max(1);
        let state = self.market.skus.get(sku);
        if let Some(state) = state
            && !state.candles.is_empty()
        {
            let current_tick = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
            let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1)).unwrap_or(288);
            let window_start = current_tick.saturating_sub(ticks_per_day.saturating_sub(1));
            let current_price = state
                .last_price_cents
                .unwrap_or(state.reference_price_cents);
            let older = state
                .candles
                .iter()
                .rfind(|candle| candle.tick < window_start)
                .map(|candle| candle.close_cents);
            let baseline = older.or_else(|| state.candles.first().map(|candle| candle.open_cents));
            return Ok(baseline.and_then(|base| {
                if base > 0 {
                    Some(mul_div_sat(
                        current_price.saturating_sub(base),
                        10_000,
                        base,
                    ))
                } else {
                    None
                }
            }));
        }
        let elapsed = self.world_time_ms.saturating_sub(self.created_at_ms).max(0);
        let ticks_elapsed = u64::try_from(elapsed.div_euclid(tick_ms)).unwrap_or(0);
        if ticks_elapsed == 0 {
            return Ok(None);
        }
        let current_tick = self.current_tick();
        let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1)).unwrap_or(288);
        let history_ticks = ticks_elapsed.min(ticks_per_day).max(1);
        let current_price = self.derived_market_state(sku)?.reference_cents;
        let baseline_tick = current_tick.saturating_sub(history_ticks);
        let baseline_ms = i64::try_from(baseline_tick)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        let baseline = self
            .derived_market_state_at_world_time(sku, baseline_ms)?
            .reference_cents
            .max(1);
        Ok(Some(mul_div_sat(
            current_price.saturating_sub(baseline),
            10_000,
            baseline,
        )))
    }

    /// Reference and FVM only (no order-book/liquidity/stats work), for bulk
    /// Vault/read paths that only need the reference anchor.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn market_reference_and_fvm(&self, sku: &str) -> Result<(i64, i64), WorldError> {
        let derived = self.derived_market_state(sku)?;
        Ok((derived.reference_cents, derived.fvm_cents))
    }

    fn quote_inputs<'a>(
        &'a self,
        sku: &str,
        viewer: Option<&str>,
        books: Option<&valuation::TopOfBookSnapshot>,
        include_sparkline: bool,
    ) -> Result<QuoteInputs<'a>, WorldError> {
        let seed = self.market.require_seed(sku)?;
        let derived = self.derived_market_state(sku)?;
        let state = self.market.skus.get(sku);
        let (fvm_cents, confidence_bps, mut best_bid, mut best_ask) = if let Some(books) = books {
            valuation::fvm_and_public_book_for_viewer_with_book_derived(
                &self.market,
                sku,
                viewer,
                &derived,
                &self.rules.valuation,
                books,
            )?
        } else {
            valuation::fvm_and_public_book_for_viewer_derived(
                &self.market,
                sku,
                viewer,
                &derived,
                &self.rules.valuation,
            )?
        };
        if self.liquidity_executable_enabled() {
            let (derived_bid, derived_ask) = self.derived_best_bid_ask(sku, viewer);
            best_bid = match (best_bid, derived_bid) {
                (Some(real), Some(derived)) => Some(real.max(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
            best_ask = match (best_ask, derived_ask) {
                (Some(real), Some(derived)) => Some(real.min(derived)),
                (None, derived) => derived,
                (real, None) => real,
            };
        }
        let (mid_cents, spread_bps) = mid_and_spread(best_bid, best_ask);
        let tick_ms = self.rules.tick_ms.max(1);
        let current_tick = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1)).unwrap_or(288);
        let quote_stats = if let Some(state) = state
            && (!state.candles.is_empty() || !state.daily_candles.is_empty())
        {
            compute_quote_stats(state, current_tick, ticks_per_day, include_sparkline)
        } else {
            self.derived_quote_stats(sku, include_sparkline)?
        };
        let elapsed = self.world_time_ms.saturating_sub(self.created_at_ms).max(0);
        let ticks_elapsed = elapsed.div_euclid(tick_ms);
        let last_price_cents = state
            .and_then(|state| state.last_price_cents)
            .or_else(|| (ticks_elapsed > 0).then_some(derived.reference_cents));
        Ok(QuoteInputs {
            seed_price_cents: seed.seed_price_cents,
            liquidity_tier: seed.liquidity_tier.as_str(),
            reference_price_cents: derived.reference_cents,
            fvm_cents,
            confidence_bps,
            best_bid_cents: best_bid,
            best_ask_cents: best_ask,
            mid_cents,
            spread_bps,
            last_price_cents,
            stats: quote_stats,
            volatility_bps: derived.volatility_bps,
            spread_hint_bps: derived.spread_hint_bps,
            mid_offset_bps: derived.mid_offset_bps,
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
            volatility_bps: inputs.volatility_bps,
            spread_hint_bps: inputs.spread_hint_bps,
            mid_offset_bps: inputs.mid_offset_bps,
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
            volatility_bps: inputs.volatility_bps,
            spread_hint_bps: inputs.spread_hint_bps,
            mid_offset_bps: inputs.mid_offset_bps,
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
            volatility_bps: inputs.volatility_bps,
            spread_hint_bps: inputs.spread_hint_bps,
            mid_offset_bps: inputs.mid_offset_bps,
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
        let derived = self.derived_market_state(sku)?;
        let depth = depth.clamp(1, 100);
        let liquidity_book = if self.liquidity_executable_enabled() && self.is_sku_tradable(sku) {
            Some(self.liquidity_book(sku)?)
        } else {
            None
        };
        let bids = merge_liquidity_levels(
            aggregate_levels(&self.market, sku, OrderSide::Buy, viewer, Some(depth)),
            liquidity_book.as_ref().map(|book| book.bids.as_slice()),
            OrderSide::Buy,
            viewer,
            depth,
        );
        let asks = merge_liquidity_levels(
            aggregate_levels(&self.market, sku, OrderSide::Sell, viewer, Some(depth)),
            liquidity_book.as_ref().map(|book| book.asks.as_slice()),
            OrderSide::Sell,
            viewer,
            depth,
        );
        let best_bid = bids.first().map(|level| level.price_cents);
        let best_ask = asks.first().map(|level| level.price_cents);
        let (mid_cents, spread_bps) = mid_and_spread(best_bid, best_ask);
        let state = self.market.skus.get(sku);
        let tick_ms = self.rules.tick_ms.max(1);
        let elapsed = self.world_time_ms.saturating_sub(self.created_at_ms).max(0);
        let ticks_elapsed = elapsed.div_euclid(tick_ms);
        let last_price_cents = state
            .and_then(|state| state.last_price_cents)
            .or_else(|| (ticks_elapsed > 0).then_some(derived.reference_cents));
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
            own_orders = owned
                .into_iter()
                .map(|order| self.enriched_order_view(order))
                .collect();
        }
        Ok(OrderBookView {
            sku: sku.to_string(),
            bids,
            asks,
            best_bid_cents: best_bid,
            best_ask_cents: best_ask,
            mid_cents,
            spread_bps,
            last_price_cents,
            reference_price_cents: derived.reference_cents,
            fvm_cents: valuation::fvm_for_viewer_derived(
                &self.market,
                sku,
                viewer,
                &derived,
                &self.rules.valuation,
            )?,
            own_orders,
        })
    }

    /// Builds the bounded executable account-owned Market depth book for
    /// `sku`: derived desk quotes and real resting book orders merged by price
    /// with concrete public owner labels, source tags, quote ids/generation,
    /// TTL/expiry and deterministic payload caps.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    #[allow(clippy::too_many_lines)]
    pub fn market_depth_book(
        &self,
        sku: &str,
        _viewer: Option<&str>,
        depth: usize,
    ) -> Result<MarketDepthBook, WorldError> {
        let _ = self.derived_market_state(sku)?;
        let depth = depth.clamp(1, MARKET_DEPTH_MAX_LEVELS);
        let tick_ms = self.rules.tick_ms.max(1);
        let liquidity_book = if self.liquidity_executable_enabled() && self.is_sku_tradable(sku) {
            Some(self.liquidity_book(sku)?)
        } else {
            None
        };
        let build_side = |side: OrderSide| -> Vec<MarketDepthLevel> {
            let mut by_price: std::collections::BTreeMap<i64, DepthLevelAccum> =
                std::collections::BTreeMap::new();
            if let Some(book) = liquidity_book.as_ref() {
                let levels = match side {
                    OrderSide::Buy => &book.bids,
                    OrderSide::Sell => &book.asks,
                };
                for level in levels {
                    if !level.executable || level.remaining_qty == 0 {
                        continue;
                    }
                    let entry = by_price
                        .entry(level.price_cents)
                        .or_insert((0, 0, Vec::new()));
                    entry.0 = entry.0.saturating_add(level.remaining_qty);
                    entry.1 = entry.1.saturating_add(1);
                    if entry.2.len() < MARKET_DEPTH_MAX_OFFERS_PER_LEVEL {
                        entry.2.push(MarketDepthOffer {
                            quote_id: Some(level.quote_id.clone()),
                            order_id: None,
                            owner_actor_id: level.owner_id.clone(),
                            owner_label: level.owner_label.clone(),
                            source: level.source.clone(),
                            price_cents: level.price_cents,
                            qty: level.remaining_qty,
                            executable: level.executable,
                            generation: level.generation,
                            revision: level.revision,
                            issued_tick: level.issued_tick,
                            expires_tick: level.expires_tick,
                            ttl_ticks: level.ttl_ticks,
                            expires_at_ms: i64::try_from(level.expires_tick)
                                .unwrap_or(i64::MAX)
                                .saturating_mul(tick_ms),
                            level: level.level,
                        });
                    }
                }
            }
            if let Some(levels) = self.market.book_index.side_levels(sku, side) {
                for (&price, level) in levels {
                    if level.qty == 0 {
                        continue;
                    }
                    let entry = by_price.entry(price).or_insert((0, 0, Vec::new()));
                    for queued in &level.orders {
                        let Some(order) = self.market.orders.get(&queued.order_id) else {
                            continue;
                        };
                        if order.sku != sku
                            || order.side != side
                            || !order.status.is_open()
                            || order.remaining_qty == 0
                            || order.kind != crate::market::OrderKind::Limit
                            || order.price_cents != Some(price)
                        {
                            continue;
                        }
                        entry.0 = entry.0.saturating_add(order.remaining_qty);
                        entry.1 = entry.1.saturating_add(1);
                        if entry.2.len() < MARKET_DEPTH_MAX_OFFERS_PER_LEVEL {
                            entry.2.push(MarketDepthOffer {
                                quote_id: None,
                                order_id: Some(order.id.clone()),
                                owner_actor_id: order.owner_id.clone(),
                                owner_label: crate::economy::public_actor_label(
                                    self,
                                    &order.owner_id,
                                ),
                                source: "order_book".to_string(),
                                price_cents: price,
                                qty: order.remaining_qty,
                                executable: true,
                                generation: 0,
                                revision: 0,
                                issued_tick: 0,
                                expires_tick: 0,
                                ttl_ticks: 0,
                                expires_at_ms: 0,
                                level: 0,
                            });
                        }
                    }
                }
            }
            let mut rows: Vec<(i64, DepthLevelAccum)> = by_price.into_iter().collect();
            match side {
                OrderSide::Buy => rows.reverse(),
                OrderSide::Sell => {}
            }
            rows.truncate(depth);
            let mut cumulative = 0u64;
            let mut total_offers = 0usize;
            let mut out = Vec::with_capacity(rows.len());
            for (index, (price_cents, (qty, order_count, mut offers))) in
                rows.into_iter().enumerate()
            {
                cumulative = cumulative.saturating_add(qty);
                offers.sort_by(|a, b| {
                    let a_derived = a.source == crate::market::LIQUIDITY_DESK_SOURCE;
                    let b_derived = b.source == crate::market::LIQUIDITY_DESK_SOURCE;
                    b_derived
                        .cmp(&a_derived)
                        .then_with(|| a.owner_actor_id.cmp(&b.owner_actor_id))
                        .then_with(|| a.quote_id.cmp(&b.quote_id))
                        .then_with(|| a.order_id.cmp(&b.order_id))
                });
                let remaining_budget = MARKET_DEPTH_MAX_OFFERS.saturating_sub(total_offers);
                offers.truncate(remaining_budget.min(MARKET_DEPTH_MAX_OFFERS_PER_LEVEL));
                total_offers = total_offers.saturating_add(offers.len());
                let level_index = u8::try_from(index + 1).unwrap_or(u8::MAX);
                let offers = offers
                    .into_iter()
                    .map(|mut offer| {
                        offer.level = level_index;
                        offer
                    })
                    .collect::<Vec<_>>();
                out.push(MarketDepthLevel {
                    level: level_index,
                    price_cents,
                    qty,
                    cumulative_qty: cumulative,
                    order_count,
                    offers,
                });
            }
            out
        };
        let bids = build_side(OrderSide::Buy);
        let asks = build_side(OrderSide::Sell);
        let best_bid = bids.first().map(|level| level.price_cents);
        let best_ask = asks.first().map(|level| level.price_cents);
        let (mid_cents, spread_bps) = mid_and_spread(best_bid, best_ask);
        let has_derived = bids
            .iter()
            .chain(asks.iter())
            .flat_map(|level| level.offers.iter())
            .any(|offer| offer.source == crate::market::LIQUIDITY_DESK_SOURCE);
        let has_offers = bids
            .iter()
            .chain(asks.iter())
            .any(|level| !level.offers.is_empty());
        let source = if has_derived {
            crate::market::LIQUIDITY_DESK_SOURCE.to_string()
        } else if has_offers {
            "order_book".to_string()
        } else {
            "none".to_string()
        };
        Ok(MarketDepthBook {
            sku: sku.to_string(),
            executable: has_offers,
            source,
            generation: liquidity_book.as_ref().map_or(0, |book| book.generation),
            revision: liquidity_book
                .as_ref()
                .map_or(self.revision, |book| book.revision.max(self.revision)),
            mid_cents,
            spread_bps,
            bids,
            asks,
        })
    }

    /// Compact executable depth summary for Market list/card summaries.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn market_depth_summary(
        &self,
        sku: &str,
        viewer: Option<&str>,
    ) -> Result<MarketDepthSummary, WorldError> {
        let book = self.market_depth_book(sku, viewer, MARKET_DEPTH_MAX_LEVELS)?;
        // `viewer` is retained on the summary API for parity with public
        // quote/book views; executable depth is public.
        let best_bid = book.bids.first();
        let best_ask = book.asks.first();
        let offer_count = book
            .bids
            .iter()
            .chain(book.asks.iter())
            .map(|level| u64::try_from(level.offers.len()).unwrap_or(u64::MAX))
            .fold(0u64, u64::saturating_add);
        Ok(MarketDepthSummary {
            best_bid_cents: best_bid.map(|level| level.price_cents),
            best_bid_qty: best_bid.map(|level| level.qty),
            best_bid_source: best_bid
                .and_then(|level| level.offers.first())
                .map(|offer| offer.source.clone()),
            best_ask_cents: best_ask.map(|level| level.price_cents),
            best_ask_qty: best_ask.map(|level| level.qty),
            best_ask_source: best_ask
                .and_then(|level| level.offers.first())
                .map(|offer| offer.source.clone()),
            bid_depth_units: book
                .bids
                .iter()
                .map(|level| level.qty)
                .fold(0u64, u64::saturating_add),
            ask_depth_units: book
                .asks
                .iter()
                .map(|level| level.qty)
                .fold(0u64, u64::saturating_add),
            bid_level_count: u64::try_from(book.bids.len()).unwrap_or(u64::MAX),
            ask_level_count: u64::try_from(book.asks.len()).unwrap_or(u64::MAX),
            offer_count,
            mid_cents: book.mid_cents,
            spread_bps: book.spread_bps,
            executable: book.executable,
            source: book.source,
            generation: book.generation,
            revision: book.revision,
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
        let limit = limit.clamp(1, 500);
        let Some(state) = self.market.skus.get(sku) else {
            return self.derived_candles(sku, seed.seed_price_cents, interval, limit);
        };
        if matches!(interval, CandleInterval::OneDay) && state.daily_candles.is_empty()
            || matches!(
                interval,
                CandleInterval::FiveMinutes | CandleInterval::OneHour
            ) && state.candles.is_empty()
        {
            return self.derived_candles(sku, seed.seed_price_cents, interval, limit);
        }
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

    /// Synthesizes bounded bucket-aligned historical OHLCV buckets for an
    /// untouched SKU from the pure derived process (no state materialization,
    /// no order scan). Intraday labels/timestamps match touched aggregation
    /// (`hour bucket = floor(tick/ticks_per_hour)*ticks_per_hour`,
    /// `start_ms = bucket_tick * tick_ms`); daily buckets use the touched
    /// `tick = day_index`, `start_ms = day_index * day_ms` contract. Only
    /// intervals that fit within elapsed game time are emitted.
    #[allow(clippy::too_many_lines)]
    fn derived_candles(
        &self,
        sku: &str,
        _seed_price_cents: i64,
        interval: CandleInterval,
        limit: usize,
    ) -> Result<Vec<Candle>, WorldError> {
        let tick_ms = self.rules.tick_ms.max(1);
        let elapsed = self.world_time_ms.saturating_sub(self.created_at_ms).max(0);
        let ticks_elapsed = u64::try_from(elapsed.div_euclid(tick_ms)).unwrap_or(0);
        if ticks_elapsed == 0 {
            return Ok(Vec::new());
        }
        let current_tick = self.current_tick();
        let history_start_tick = u64::try_from(self.created_at_ms.div_euclid(tick_ms))
            .unwrap_or(0)
            .min(current_tick);
        let price_at_tick = |tick: u64| -> Result<i64, WorldError> {
            let at_ms = i64::try_from(tick)
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms);
            Ok(self
                .derived_market_state_at_world_time(sku, at_ms)?
                .reference_cents)
        };
        let build_candle = |tick_label: u64,
                            start_ms: i64,
                            interval_start_tick: u64,
                            interval_end_tick: u64|
         -> Result<Candle, WorldError> {
            let open = price_at_tick(interval_start_tick)?;
            let close = price_at_tick(interval_end_tick)?;
            let span = interval_end_tick.saturating_sub(interval_start_tick);
            let quarter_tick = interval_start_tick.saturating_add(span / 4);
            let half_tick = interval_start_tick.saturating_add(span / 2);
            let three_quarter_tick = interval_start_tick.saturating_add(span * 3 / 4);
            let quarter = price_at_tick(quarter_tick)?;
            let half = price_at_tick(half_tick)?;
            let three_quarter = price_at_tick(three_quarter_tick)?;
            let high = open.max(close).max(quarter).max(half).max(three_quarter);
            let low = open.min(close).min(quarter).min(half).min(three_quarter);
            Ok(Candle {
                tick: tick_label,
                start_ms,
                open_cents: open,
                high_cents: high,
                low_cents: low,
                close_cents: close,
                volume_qty: 0,
                volume_gross_cents: 0,
                trades: 0,
            })
        };
        let limit = limit.clamp(1, 500);
        let mut out: Vec<Candle> = Vec::new();
        match interval {
            CandleInterval::FiveMinutes => {
                let count = usize::try_from(ticks_elapsed.min(limit as u64).min(500))
                    .unwrap_or(1)
                    .max(1);
                let first_label = current_tick
                    .saturating_sub(u64::try_from(count.saturating_sub(1)).unwrap_or(0));
                for index in 0..count {
                    let label = first_label.saturating_add(u64::try_from(index).unwrap_or(0));
                    let interval_start = label.saturating_sub(1);
                    if label <= interval_start || label <= history_start_tick {
                        continue;
                    }
                    let start_ms = i64::try_from(label)
                        .unwrap_or(i64::MAX)
                        .saturating_mul(tick_ms);
                    out.push(build_candle(label, start_ms, interval_start, label)?);
                }
            }
            CandleInterval::OneHour => {
                let ticks_per_hour = u64::try_from((3_600_000i64 / tick_ms).max(1))
                    .unwrap_or(12)
                    .max(1);
                let remainder = current_tick % ticks_per_hour;
                let mut label = if remainder == 0 {
                    current_tick.saturating_sub(ticks_per_hour)
                } else {
                    current_tick - remainder
                };
                let mut rev = Vec::new();
                while rev.len() < limit {
                    let bucket_end = label.saturating_add(ticks_per_hour);
                    if bucket_end <= history_start_tick {
                        break;
                    }
                    let interval_start = label.max(history_start_tick);
                    let interval_end = bucket_end.min(current_tick);
                    if interval_start < interval_end {
                        let start_ms = i64::try_from(label)
                            .unwrap_or(i64::MAX)
                            .saturating_mul(tick_ms);
                        rev.push(build_candle(label, start_ms, interval_start, interval_end)?);
                    }
                    if label < ticks_per_hour {
                        break;
                    }
                    label -= ticks_per_hour;
                }
                rev.reverse();
                out = rev;
            }
            CandleInterval::OneDay => {
                let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1))
                    .unwrap_or(288)
                    .max(1);
                let day_ms = tick_ms.saturating_mul(i64::try_from(ticks_per_day).unwrap_or(288));
                let day_index_from_time =
                    u64::try_from(self.world_time_ms.div_euclid(day_ms)).unwrap_or(0);
                let latest_day = if current_tick.is_multiple_of(ticks_per_day)
                    && current_tick > history_start_tick
                {
                    day_index_from_time.saturating_sub(1)
                } else {
                    day_index_from_time
                };
                let mut day = latest_day;
                let mut rev = Vec::new();
                while rev.len() < limit {
                    let bucket_start = day.saturating_mul(ticks_per_day);
                    let bucket_end = bucket_start.saturating_add(ticks_per_day);
                    if bucket_end <= history_start_tick {
                        break;
                    }
                    let interval_start = bucket_start.max(history_start_tick);
                    let interval_end = bucket_end.min(current_tick);
                    if interval_start < interval_end {
                        let start_ms = i64::try_from(day)
                            .unwrap_or(i64::MAX)
                            .saturating_mul(day_ms);
                        rev.push(build_candle(day, start_ms, interval_start, interval_end)?);
                    }
                    if day == 0 || bucket_start <= history_start_tick {
                        break;
                    }
                    day -= 1;
                }
                rev.reverse();
                out = rev;
            }
        }
        Ok(out)
    }

    /// Bounded derived 24h/7d quote statistics for untouched SKUs.
    fn derived_quote_stats(
        &self,
        sku: &str,
        include_sparkline: bool,
    ) -> Result<QuoteStats, WorldError> {
        let tick_ms = self.rules.tick_ms.max(1);
        let elapsed = self.world_time_ms.saturating_sub(self.created_at_ms).max(0);
        let ticks_elapsed = u64::try_from(elapsed.div_euclid(tick_ms)).unwrap_or(0);
        if ticks_elapsed == 0 {
            return Ok(QuoteStats::default());
        }
        let current_tick = self.current_tick();
        let ticks_per_day = u64::try_from((86_400_000i64 / tick_ms).max(1)).unwrap_or(288);
        let price_at_tick = |tick: u64| -> Result<i64, WorldError> {
            let at_ms = i64::try_from(tick)
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms);
            Ok(self
                .derived_market_state_at_world_time(sku, at_ms)?
                .reference_cents)
        };
        let history_ticks = ticks_elapsed.min(ticks_per_day).max(1);
        let mut high = 0i64;
        let mut low = i64::MAX;
        for sample in 0..=DERIVED_QUOTE_SAMPLES {
            let offset = history_ticks.saturating_mul(sample) / DERIVED_QUOTE_SAMPLES;
            let tick = current_tick
                .saturating_sub(history_ticks)
                .saturating_add(offset);
            let price = price_at_tick(tick)?;
            high = high.max(price);
            low = low.min(price);
        }
        let current_price = self.derived_market_state(sku)?.reference_cents;
        high = high.max(current_price);
        low = low.min(current_price);
        let baseline_tick = current_tick.saturating_sub(history_ticks);
        let baseline = price_at_tick(baseline_tick)?.max(1);
        let change_24h_bps = Some(mul_div_sat(
            current_price.saturating_sub(baseline),
            10_000,
            baseline,
        ));
        let week_ticks = ticks_per_day.saturating_mul(7);
        let history_7d = ticks_elapsed.min(week_ticks).max(1);
        let baseline_7d = price_at_tick(current_tick.saturating_sub(history_7d))?.max(1);
        let change_7d_bps = Some(mul_div_sat(
            current_price.saturating_sub(baseline_7d),
            10_000,
            baseline_7d,
        ));
        let mut sparkline = Vec::new();
        if include_sparkline {
            let count = ticks_elapsed.clamp(1, 48);
            for index in 0..count {
                let tick = current_tick
                    .saturating_sub(count.saturating_sub(1))
                    .saturating_add(index);
                sparkline.push(price_at_tick(tick)?);
            }
            if sparkline.last() != Some(&current_price) {
                if sparkline.is_empty() {
                    sparkline.push(current_price);
                } else {
                    let last = sparkline.len() - 1;
                    sparkline[last] = current_price;
                }
            }
        }
        Ok(QuoteStats {
            change_24h_bps,
            change_7d_bps,
            volume_24h_qty: 0,
            volume_24h_gross_cents: 0,
            high_24h_cents: Some(high),
            low_24h_cents: Some(low),
            sparkline,
        })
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
        orders
            .into_iter()
            .map(|order| self.enriched_order_view(order))
            .collect()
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
        self.market
            .orders
            .get(order_id)
            .map(|order| self.enriched_order_view(order))
    }

    /// Whether a SKU is stackable (quantity-based) in this world.
    #[must_use]
    pub fn sku_is_stackable(&self, sku: &str) -> bool {
        self.market.seed(sku).is_some_and(|seed| seed.stackable)
    }
}
