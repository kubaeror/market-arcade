use crate::error::WorldError;
use crate::market::book::mid_and_spread;
use crate::market::query_views::{MarketQuote, MarketQuoteLite};
use crate::valuation::{self, mul_div_sat};

/// Bounded samples used for untouched derived 24h high/low statistics.
const DERIVED_QUOTE_SAMPLES: u64 = 24;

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
}
