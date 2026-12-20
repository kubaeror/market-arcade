//! Bounded OHLCV candle aggregation helpers.

use std::collections::BTreeMap;

use crate::market::state::Candle;

/// Updates one OHLCV bucket in a bounded candle vector (oldest first).
pub fn update_candle(
    candles: &mut Vec<Candle>,
    tick: u64,
    start_ms: i64,
    price_cents: i64,
    qty: u64,
    gross_cents: i64,
    limit: usize,
) {
    if let Some(last) = candles.last_mut()
        && last.tick == tick
    {
        last.high_cents = last.high_cents.max(price_cents);
        last.low_cents = last.low_cents.min(price_cents);
        last.close_cents = price_cents;
        last.volume_qty = last.volume_qty.saturating_add(qty);
        last.volume_gross_cents = last.volume_gross_cents.saturating_add(gross_cents);
        last.trades = last.trades.saturating_add(1);
        return;
    }
    candles.push(Candle {
        tick,
        start_ms,
        open_cents: price_cents,
        high_cents: price_cents,
        low_cents: price_cents,
        close_cents: price_cents,
        volume_qty: qty,
        volume_gross_cents: gross_cents,
        trades: 1,
    });
    if candles.len() > limit.max(1) {
        let overflow = candles.len() - limit.max(1);
        candles.drain(0..overflow);
    }
}

/// Aggregates 5-minute tick candles into larger buckets of `ticks_per_bucket`.
#[must_use]
pub fn aggregate_candles(candles: &[Candle], ticks_per_bucket: u64, tick_ms: i64) -> Vec<Candle> {
    let mut buckets: BTreeMap<u64, Candle> = BTreeMap::new();
    let divisor = ticks_per_bucket.max(1);
    let tick_ms_u64 = u64::try_from(tick_ms).unwrap_or(300_000);
    for candle in candles {
        let bucket_tick = (candle.tick / divisor).saturating_mul(divisor);
        if let Some(agg) = buckets.get_mut(&bucket_tick) {
            agg.high_cents = agg.high_cents.max(candle.high_cents);
            agg.low_cents = agg.low_cents.min(candle.low_cents);
            agg.close_cents = candle.close_cents;
            agg.volume_qty = agg.volume_qty.saturating_add(candle.volume_qty);
            agg.volume_gross_cents = agg
                .volume_gross_cents
                .saturating_add(candle.volume_gross_cents);
            agg.trades = agg.trades.saturating_add(candle.trades);
        } else {
            let start_ms =
                i64::try_from(bucket_tick.saturating_mul(tick_ms_u64)).unwrap_or(i64::MAX);
            buckets.insert(
                bucket_tick,
                Candle {
                    tick: bucket_tick,
                    start_ms,
                    open_cents: candle.open_cents,
                    high_cents: candle.high_cents,
                    low_cents: candle.low_cents,
                    close_cents: candle.close_cents,
                    volume_qty: candle.volume_qty,
                    volume_gross_cents: candle.volume_gross_cents,
                    trades: candle.trades,
                },
            );
        }
    }
    buckets.into_values().collect()
}
