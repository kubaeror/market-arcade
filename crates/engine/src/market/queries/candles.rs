use crate::error::WorldError;
use crate::market::candles::aggregate_candles;
use crate::market::query_views::CandleInterval;
use crate::market::state::Candle;

impl crate::world::World {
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
}
