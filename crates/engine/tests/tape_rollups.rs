//! T49 exact tape rollups/downsampling and candle OHLC aggregation tests.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use domain::enums::Venue;
use engine::market::candles::{aggregate_candles, update_candle};
use engine::market::state::Candle;
use engine::tape::{
    MAX_TAPE_ROLLUP_BUCKETS, TAPE_ROLLUP_BUCKET_MS, TapeFilter, TapePrintInput, TapeRollup,
};

const T0: i64 = 1_700_010_000_000;

fn print_input(qty: u64, price: i64, buyer: &str, seller: &str) -> TapePrintInput {
    TapePrintInput {
        sku: "sticker-34_stack".to_string(),
        qty,
        unit_price_cents: price,
        gross_cents: price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
        venue: Venue::Market,
        buyer_id: buyer.to_string(),
        seller_id: seller.to_string(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    }
}

fn fold(rollups: &[TapeRollup]) -> (u64, u64, i64, u64) {
    let mut prints = 0_u64;
    let mut qty = 0_u64;
    let mut gross = 0_i64;
    let mut trades = 0_u64;
    for rollup in rollups {
        prints = prints.saturating_add(rollup.prints);
        qty = qty.saturating_add(rollup.qty);
        gross = gross.saturating_add(rollup.gross_cents);
        trades = trades.saturating_add(rollup.trades);
    }
    (prints, qty, gross, trades)
}

#[test]
fn ten_thousand_synthetic_prints_rollup_exact_counts_volume_ohlc_and_downsampling() {
    let (mut world, _) = common::market_world(T0);
    let buckets = 20_i64;
    let per_bucket = 500_u64;
    let mut expected_prints = 0_u64;
    let mut expected_qty = 0_u64;
    let mut expected_gross = 0_i64;
    let mut expected_big = 0_u64;
    for bucket in 0..buckets {
        let bucket_start = T0 + bucket * TAPE_ROLLUP_BUCKET_MS;
        world.world_time_ms = bucket_start + 1_000;
        for index in 0..per_bucket {
            let price = 100 + bucket * 10 + i64::try_from(index % 5).unwrap_or(0);
            let qty = 1 + (index % 3);
            let entry = world.record_tape_print(print_input(qty, price, "buyer", "seller"));
            expected_prints = expected_prints.saturating_add(1);
            expected_qty = expected_qty.saturating_add(qty);
            expected_gross = expected_gross.saturating_add(price * i64::try_from(qty).unwrap_or(0));
            if entry.big_print {
                expected_big = expected_big.saturating_add(1);
            }
        }
    }
    assert_eq!(expected_prints, 10_000);

    // Ring itself is bounded by tape_history_entries; rollups must stay exact.
    assert!(world.tape.entries.len() <= 5_000);
    let rollups = world.tape_rollups(TAPE_ROLLUP_BUCKET_MS, None, None, 100);
    assert_eq!(rollups.len(), usize::try_from(buckets).unwrap_or(0));
    assert_eq!(
        rollups.iter().map(|rollup| rollup.prints).sum::<u64>(),
        expected_prints
    );
    let totals = fold(&rollups);
    assert_eq!(totals.0, expected_prints);
    assert_eq!(totals.1, expected_qty);
    assert_eq!(totals.2, expected_gross);
    assert_eq!(totals.3, expected_prints);
    assert_eq!(
        rollups.iter().map(|rollup| rollup.big_prints).sum::<u64>(),
        expected_big
    );
    for (index, rollup) in rollups.iter().enumerate() {
        assert_eq!(
            rollup.bucket_start_ms,
            T0 + i64::try_from(index).unwrap_or(0) * TAPE_ROLLUP_BUCKET_MS
        );
        assert_eq!(rollup.prints, per_bucket);
        let qty_from_prints = (per_bucket / 3) * 6 + 3;
        assert_eq!(rollup.qty, qty_from_prints);
        assert_eq!(
            rollup.open_price_cents,
            100 + i64::try_from(index).unwrap_or(0) * 10
        );
        assert_eq!(
            rollup.close_price_cents,
            100 + i64::try_from(index).unwrap_or(0) * 10 + 4
        );
        assert_eq!(
            rollup.high_price_cents,
            100 + i64::try_from(index).unwrap_or(0) * 10 + 4
        );
        assert_eq!(
            rollup.low_price_cents,
            100 + i64::try_from(index).unwrap_or(0) * 10
        );
    }

    // Downsampling by 5x (25 minutes) is exact and deterministic.
    let sampled = world.tape_rollups(TAPE_ROLLUP_BUCKET_MS * 5, None, None, 100);
    assert_eq!(sampled.len(), 4);
    assert_eq!(sampled[0].prints, per_bucket * 5);
    assert_eq!(sampled[0].open_price_cents, rollups[0].open_price_cents);
    assert_eq!(sampled[0].close_price_cents, rollups[4].close_price_cents);
    assert_eq!(
        sampled[0].high_price_cents,
        rollups[0..5]
            .iter()
            .map(|r| r.high_price_cents)
            .max()
            .unwrap()
    );
    assert_eq!(
        sampled[0].low_price_cents,
        rollups[0..5]
            .iter()
            .map(|r| r.low_price_cents)
            .min()
            .unwrap()
    );
    let sampled_totals = fold(&sampled);
    assert_eq!(sampled_totals.0, expected_prints);
    assert_eq!(sampled_totals.1, expected_qty);
    assert_eq!(sampled_totals.2, expected_gross);
    assert_eq!(
        world.tape_rollups(TAPE_ROLLUP_BUCKET_MS * 5, None, None, 100),
        sampled
    );

    // Window filter and bounded limit return newest matching buckets.
    let windowed = world.tape_rollups(
        TAPE_ROLLUP_BUCKET_MS,
        Some(T0 + TAPE_ROLLUP_BUCKET_MS * 3),
        Some(T0 + TAPE_ROLLUP_BUCKET_MS * 6),
        10,
    );
    assert_eq!(windowed.len(), 3);
    assert_eq!(windowed[0].bucket_start_ms, T0 + TAPE_ROLLUP_BUCKET_MS * 3);
    let tail = world.tape_rollups(TAPE_ROLLUP_BUCKET_MS, None, None, 3);
    assert_eq!(tail.len(), 3);
    assert_eq!(
        tail[2].bucket_start_ms,
        T0 + (buckets - 1) * TAPE_ROLLUP_BUCKET_MS
    );

    // Non-multiple bucket widths are rejected by falling back to base bucket.
    let fallback = world.tape_rollups(TAPE_ROLLUP_BUCKET_MS + 1, None, None, 2);
    assert_eq!(fallback.len(), 2);
    assert_eq!(
        fallback[1].bucket_start_ms,
        T0 + (buckets - 1) * TAPE_ROLLUP_BUCKET_MS
    );
}

#[test]
fn filtered_rollups_match_sku_venue_actor_big_only_time_and_cursor_scope() {
    let (mut world, _) = common::market_world(T0);
    world.world_time_ms = T0 + 1_000;
    let mut first = print_input(2, 100, "alice", "bob");
    first.sku = "sticker-34_stack".to_string();
    first.venue = Venue::Market;
    let mut second = print_input(3, 200, "alice", "carol");
    second.sku = "sticker-34_stack".to_string();
    second.venue = Venue::VaultRetail;
    let mut third = print_input(1000, 1_000, "bob", "dave");
    third.sku = "sticker-34_stack".to_string();
    third.venue = Venue::Market;
    let mut other_sku = print_input(5, 300, "alice", "bob");
    other_sku.sku = "sticker-35_stack".to_string();
    other_sku.venue = Venue::Market;
    let first_id = world.record_tape_print(first).id;
    let _ = world.record_tape_print(second);
    let third_id = world.record_tape_print(third).id;
    let _ = world.record_tape_print(other_sku);
    let _big_id = world
        .record_tape_print(print_input(500, 1_000, "alice", "eve"))
        .id;

    let sku = world.tape_rollups_for_filter(
        &TapeFilter {
            sku: Some("sticker-34_stack".to_string()),
            ..TapeFilter::default()
        },
        TAPE_ROLLUP_BUCKET_MS,
        50,
    );
    assert_eq!(sku.len(), 1);
    assert_eq!(sku[0].prints, 4);
    assert_eq!(sku[0].qty, 2 + 3 + 1000 + 500);
    assert_eq!(sku[0].open_price_cents, 100);
    assert_eq!(sku[0].high_price_cents, 1_000);
    assert_eq!(sku[0].low_price_cents, 100);
    assert_eq!(sku[0].close_price_cents, 1_000);

    let market = world.tape_rollups_for_filter(
        &TapeFilter {
            sku: Some("sticker-34_stack".to_string()),
            venue: Some(Venue::Market),
            ..TapeFilter::default()
        },
        TAPE_ROLLUP_BUCKET_MS,
        50,
    );
    assert_eq!(market[0].prints, 3);
    assert_eq!(market[0].qty, 2 + 1000 + 500);
    assert_eq!(market[0].gross_cents, 200 + 1_000_000 + 500_000);

    let actor = world.tape_rollups_for_filter(
        &TapeFilter {
            actor_id: Some("alice".to_string()),
            ..TapeFilter::default()
        },
        TAPE_ROLLUP_BUCKET_MS,
        50,
    );
    assert_eq!(actor[0].prints, 4);
    assert_eq!(actor[0].qty, 2 + 3 + 5 + 500);

    let big = world.tape_rollups_for_filter(
        &TapeFilter {
            big_only: true,
            ..TapeFilter::default()
        },
        TAPE_ROLLUP_BUCKET_MS,
        50,
    );
    assert_eq!(big[0].prints, 2);
    assert_eq!(big[0].big_prints, 2);

    let cursor = world.tape_rollups_for_filter(
        &TapeFilter {
            sku: Some("sticker-34_stack".to_string()),
            before_id: Some(third_id),
            ..TapeFilter::default()
        },
        TAPE_ROLLUP_BUCKET_MS,
        50,
    );
    assert_eq!(cursor[0].prints, 2);
    assert_eq!(cursor[0].qty, 2 + 3);
    assert!(first_id < third_id);

    let time_window = world.tape_rollups_for_filter(
        &TapeFilter {
            sku: Some("sticker-34_stack".to_string()),
            from_ms: Some(T0 + 1_000),
            to_ms: Some(T0 + 1_000),
            ..TapeFilter::default()
        },
        TAPE_ROLLUP_BUCKET_MS,
        50,
    );
    assert_eq!(time_window[0].prints, 4);

    let excluded_window = world.tape_rollups_for_filter(
        &TapeFilter {
            sku: Some("sticker-34_stack".to_string()),
            from_ms: Some(T0 + 1_001),
            ..TapeFilter::default()
        },
        TAPE_ROLLUP_BUCKET_MS,
        50,
    );
    assert!(excluded_window.is_empty());
}

#[test]
fn tape_rollups_retention_is_finite_and_bounded() {
    let (mut world, _) = common::market_world(T0);
    let bucket_count = i64::try_from(MAX_TAPE_ROLLUP_BUCKETS).unwrap_or(0) + 25;
    for bucket in 0..bucket_count {
        world.world_time_ms = T0 + bucket * TAPE_ROLLUP_BUCKET_MS;
        world.record_tape_print(print_input(1, 100 + bucket % 7, "a", "b"));
    }
    assert_eq!(world.tape.rollups.len(), MAX_TAPE_ROLLUP_BUCKETS);
    assert_eq!(
        world
            .tape
            .rollups
            .first()
            .map(|rollup| rollup.bucket_start_ms),
        Some(T0 + 25 * TAPE_ROLLUP_BUCKET_MS)
    );
    assert_eq!(
        world
            .tape
            .rollups
            .last()
            .map(|rollup| rollup.bucket_start_ms),
        Some(T0 + (bucket_count - 1) * TAPE_ROLLUP_BUCKET_MS)
    );
    let all = world.tape_rollups(TAPE_ROLLUP_BUCKET_MS, None, None, MAX_TAPE_ROLLUP_BUCKETS);
    assert_eq!(all.len(), MAX_TAPE_ROLLUP_BUCKETS);
    assert_eq!(
        all.iter().map(|rollup| rollup.prints).sum::<u64>(),
        u64::try_from(MAX_TAPE_ROLLUP_BUCKETS).unwrap_or(0)
    );
}

#[test]
fn candle_aggregation_preserves_exact_ohlc_volume_and_trade_counts() {
    let tick_ms = 300_000_i64;
    let mut base: Vec<Candle> = Vec::new();
    let mut expected_buckets: Vec<Candle> = Vec::new();
    for tick in 1..=120_u64 {
        let price = 1_000 + i64::try_from((tick * 37) % 53).unwrap_or(0);
        let qty = 1 + (tick % 4);
        let gross = price * i64::try_from(qty).unwrap_or(1);
        update_candle(
            &mut base,
            tick,
            i64::try_from(tick).unwrap_or(0) * tick_ms,
            price,
            qty,
            gross,
            500,
        );
    }
    // 10k synthetic print updates folded into the base candles (monotonic ticks).
    for index in 0..10_000_u64 {
        let tick = 1 + (index / 84).min(119);
        let price = 900 + i64::try_from(index % 41).unwrap_or(0);
        let qty = 1 + (index % 2);
        let gross = price * i64::try_from(qty).unwrap_or(1);
        update_candle(
            &mut base,
            tick,
            i64::try_from(tick).unwrap_or(0) * tick_ms,
            price,
            qty,
            gross,
            500,
        );
    }
    let aggregated = aggregate_candles(&base, 12, tick_ms);
    assert_eq!(aggregated.len(), 11);
    let total_qty: u64 = base.iter().map(|candle| candle.volume_qty).sum();
    let total_gross: i64 = base.iter().map(|candle| candle.volume_gross_cents).sum();
    let total_trades: u32 = base.iter().map(|candle| candle.trades).sum();
    assert_eq!(total_trades, 10_000 + 120);
    assert_eq!(
        aggregated
            .iter()
            .map(|candle| candle.volume_qty)
            .sum::<u64>(),
        total_qty
    );
    assert_eq!(
        aggregated
            .iter()
            .map(|candle| candle.volume_gross_cents)
            .sum::<i64>(),
        total_gross
    );
    assert_eq!(
        aggregated.iter().map(|candle| candle.trades).sum::<u32>(),
        total_trades
    );
    for bucket in &aggregated {
        let slice: Vec<&Candle> = base
            .iter()
            .filter(|candle| (candle.tick / 12) * 12 == bucket.tick)
            .collect();
        assert!(!slice.is_empty());
        let first = slice[0];
        let last = slice[slice.len() - 1];
        assert_eq!(
            bucket.start_ms,
            i64::try_from(bucket.tick).unwrap_or(0) * tick_ms
        );
        assert_eq!(bucket.open_cents, first.open_cents);
        assert_eq!(bucket.close_cents, last.close_cents);
        assert_eq!(
            bucket.high_cents,
            slice.iter().map(|c| c.high_cents).max().unwrap()
        );
        assert_eq!(
            bucket.low_cents,
            slice.iter().map(|c| c.low_cents).min().unwrap()
        );
        assert_eq!(
            bucket.volume_qty,
            slice.iter().map(|c| c.volume_qty).sum::<u64>()
        );
        assert_eq!(
            bucket.volume_gross_cents,
            slice.iter().map(|c| c.volume_gross_cents).sum::<i64>()
        );
        assert_eq!(bucket.trades, slice.iter().map(|c| c.trades).sum::<u32>());
        expected_buckets.push(bucket.clone());
    }
    assert_eq!(aggregate_candles(&base, 12, tick_ms), expected_buckets);
}
