//! T40 deterministic all-SKU speed-aware price dynamics and derived read paths.

mod common;

use domain::content::config::SimulationVolatilityConfig;
use engine::market::{Candle, CandleInterval, MAX_TOUCHED_SKU_STATES};
use engine::sim::SpeedSemantics;
use engine::valuation::{DerivedMarketInputs, derived_market_state, scale_bps};
use engine::vault::{sku_quote, vault_list_key};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const TICK_MS: i64 = 300_000;
const DAY_MS: i64 = 86_400_000;
const TICKS_PER_DAY: u64 = 288;

fn sample_skus_by_tier(world: &World, catalog: &domain::catalog::Catalog) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for tier in ["low", "medium", "high"] {
        let mut seen = 0usize;
        for sku in &catalog.skus {
            if sku.liquidity_tier != tier || world.market.skus.contains_key(&sku.id) {
                continue;
            }
            if world.market.seed(&sku.id).is_none() {
                continue;
            }
            out.push((sku.id.clone(), tier.to_string()));
            seen += 1;
            if seen >= 3 {
                break;
            }
        }
    }
    assert!(!out.is_empty(), "catalog must have sampled SKUs");
    out
}

fn range_bps(prices: &[i64], anchor: i64) -> i64 {
    let high = prices.iter().copied().max().unwrap_or(anchor);
    let low = prices.iter().copied().min().unwrap_or(anchor);
    engine::valuation::mul_div_sat(high.saturating_sub(low), 10_000, anchor.max(1))
}

#[test]
fn sampled_untouched_skus_move_over_day_within_target_bands_and_collars() {
    let (mut world, catalog) = common::market_world(T0);
    let samples = sample_skus_by_tier(&world, &catalog);
    assert!(
        samples.iter().any(|(_, tier)| tier == "low")
            && samples.iter().any(|(_, tier)| tier == "high"),
        "expected both low and high tier samples: {samples:?}"
    );
    let config = world.rules.simulation.volatility.clone();
    let mut histories: Vec<(String, String, i64, Vec<i64>)> = samples
        .iter()
        .map(|(sku, tier)| {
            let anchor = world
                .market
                .seed(sku)
                .expect("seed")
                .seed_price_cents
                .max(1);
            let refs = vec![
                world
                    .derived_market_state(sku)
                    .expect("derived")
                    .reference_cents,
            ];
            (sku.clone(), tier.clone(), anchor, refs)
        })
        .collect();

    for _ in 0..TICKS_PER_DAY {
        world.advance_ticks(1);
        for (sku, _, _, refs) in &mut histories {
            let derived = world.derived_market_state(sku).expect("derived");
            assert!(derived.reference_cents > 0);
            assert!(derived.reference_cents >= derived.collar_min_cents);
            assert!(derived.reference_cents <= derived.collar_max_cents);
            refs.push(derived.reference_cents);
        }
    }
    assert!(
        world.market.skus.len() <= MAX_TOUCHED_SKU_STATES,
        "simulation trading must keep touched state sparse/capped"
    );

    let mut moved = 0usize;
    for (sku, tier, anchor, refs) in &histories {
        let first = refs[0];
        let last = *refs.last().expect("history");
        let high = *refs.iter().max().expect("high");
        let low = *refs.iter().min().expect("low");
        if high > low {
            moved += 1;
        }
        let range = range_bps(refs, *anchor);
        let (min_band, max_band) = match tier.as_str() {
            "low" => (
                i64::try_from(config.target_daily_range_low_liquidity_bps[0]).unwrap_or(500),
                i64::try_from(config.target_daily_range_low_liquidity_bps[1]).unwrap_or(1_500),
            ),
            "high" => (
                i64::try_from(config.target_daily_range_high_liquidity_bps[0]).unwrap_or(200),
                i64::try_from(config.target_daily_range_high_liquidity_bps[1]).unwrap_or(600),
            ),
            _ => (
                i64::try_from(config.target_daily_range_high_liquidity_bps[0]).unwrap_or(200),
                i64::try_from(config.target_daily_range_low_liquidity_bps[1]).unwrap_or(1_500),
            ),
        };
        assert!(
            range >= min_band && range <= max_band,
            "sku {sku} tier {tier} 24h range {range} bps outside [{min_band}, {max_band}] (first {first}, last {last}, anchor {anchor})"
        );
        assert_ne!(first, last, "sku {sku} must visibly move over a day");
    }
    assert!(moved > 0, "at least sampled SKUs must move");
}

#[test]
fn cached_touched_derived_override_matches_direct_touched_computation() {
    let (mut world, catalog) = common::market_world(T0);
    let sku = catalog
        .skus
        .iter()
        .find(|sku| world.market.seed(&sku.id).is_some())
        .expect("sku")
        .id
        .clone();
    world.market.ensure_state(&sku).expect("touch state");
    world.advance_ticks(1);
    {
        let state = world.market.skus.get_mut(&sku).expect("state");
        state.reference_price_cents = state.reference_price_cents.saturating_add(3);
        state.fvm_cents = state.fvm_cents.saturating_add(5);
    }
    let direct_world = world.clone();
    let baseline = world.derived_market_baseline(&sku).expect("baseline");
    let cached_touched = world.derived_market_state(&sku).expect("cached touched");
    let direct_touched = direct_world
        .derived_market_state(&sku)
        .expect("direct touched");
    assert_eq!(cached_touched, direct_touched);
    assert_eq!(cached_touched.volatility_bps, baseline.volatility_bps);
    assert_eq!(cached_touched.collar_min_cents, baseline.collar_min_cents);
    assert_eq!(cached_touched.collar_max_cents, baseline.collar_max_cents);
}

#[test]
fn touched_sku_follows_derived_dynamics_and_respects_precedence_collar_and_cap() {
    let (mut world, catalog) = common::market_world(T0);
    let sku = catalog
        .skus
        .iter()
        .find(|sku| world.market.seed(&sku.id).is_some())
        .expect("sku")
        .id
        .clone();
    let anchor = world
        .market
        .seed(&sku)
        .expect("seed")
        .seed_price_cents
        .max(1);
    world.market.ensure_state(&sku).expect("touch state");
    let mut prev = world
        .derived_market_state(&sku)
        .expect("derived")
        .reference_cents;
    let mut low = prev;
    let mut high = prev;
    let max_tick_move = world.rules.simulation.volatility.max_tick_move_bps;
    for _ in 0..TICKS_PER_DAY {
        world.advance_ticks(1);
        let derived = world.derived_market_state(&sku).expect("derived");
        let current = derived.reference_cents;
        assert!(current >= derived.collar_min_cents);
        assert!(current <= derived.collar_max_cents);
        let delta = (current - prev).abs();
        let cap = scale_bps(prev.max(1), i64::try_from(max_tick_move).unwrap_or(500)).max(1);
        assert!(
            delta <= cap,
            "touched sku moved {delta} cents > per-tick cap {cap} in one tick"
        );
        low = low.min(current);
        high = high.max(current);
        prev = current;
    }
    let range = engine::valuation::mul_div_sat(high.saturating_sub(low), 10_000, anchor);
    assert!(high > low, "touched sku must move over a day");
    assert!(range <= 1_500, "touched sku day range {range} bps too wide");
}

#[test]
fn pure_derived_state_is_deterministic_seed_sensitive_and_collar_bounded() {
    let config = SimulationVolatilityConfig::default();
    let inputs = |seed: u64, phase_ms: i64, speed: u64| DerivedMarketInputs {
        world_seed: seed,
        sku: "skin-test_ft_normal",
        seed_price_cents: 10_000,
        liquidity_tier: "low",
        supply_tier: None,
        tick: u64::try_from(phase_ms / TICK_MS).unwrap_or(0),
        tick_ms: TICK_MS,
        world_time_ms: T0 + phase_ms,
        created_at_ms: T0,
        speed_phase_ms: phase_ms,
        active_speed: speed,
        config: &config,
        min_price_cents: 1,
        touched: None,
        pressure_bps: 0,
        event_shock_bps: 0,
    };
    let a1 = derived_market_state(&inputs(730, 3 * DAY_MS, 1));
    let a2 = derived_market_state(&inputs(730, 3 * DAY_MS, 1));
    let b = derived_market_state(&inputs(731, 3 * DAY_MS, 1));
    assert_eq!(a1, a2, "pure derived state must be deterministic");
    assert_ne!(a1.reference_cents, b.reference_cents, "seed must matter");
    assert!(a1.volatility_bps > 0);
    assert!(a1.spread_hint_bps > 0);

    let mut tight = config.clone();
    tight.max_tick_move_bps = 300;
    for strict_config in [config.clone(), tight] {
        let semantics = SpeedSemantics::from_config(&strict_config);
        for tier in ["low", "medium", "high"] {
            for seed_offset in 0..3u64 {
                let sku = format!("skin-strict-{tier}-{seed_offset}");
                for speed in [1u64, 1000] {
                    let step_ms = engine::valuation::mul_div_sat(
                        TICK_MS,
                        semantics.volatility_multiplier_bps(speed),
                        10_000,
                    )
                    .max(1);
                    let make_inputs = |phase_ms: i64| DerivedMarketInputs {
                        world_seed: 730 + seed_offset,
                        sku: &sku,
                        seed_price_cents: 10_000,
                        liquidity_tier: tier,
                        supply_tier: None,
                        tick: u64::try_from(phase_ms / TICK_MS).unwrap_or(0),
                        tick_ms: TICK_MS,
                        world_time_ms: T0 + phase_ms,
                        created_at_ms: T0,
                        speed_phase_ms: phase_ms,
                        active_speed: speed,
                        config: &strict_config,
                        min_price_cents: 1,
                        touched: None,
                        pressure_bps: 0,
                        event_shock_bps: 0,
                    };
                    let mut phase = 0i64;
                    let mut prev = derived_market_state(&make_inputs(phase)).reference_cents;
                    assert_eq!(prev, 10_000);
                    for _ in 0..TICKS_PER_DAY {
                        phase = phase.saturating_add(step_ms);
                        let state = derived_market_state(&make_inputs(phase));
                        assert!(state.reference_cents > 0);
                        assert!(state.reference_cents >= state.collar_min_cents);
                        assert!(state.reference_cents <= state.collar_max_cents);
                        let cap = scale_bps(
                            prev.max(1),
                            i64::try_from(strict_config.max_tick_move_bps).unwrap_or(500),
                        )
                        .max(1);
                        assert!(
                            (state.reference_cents - prev).abs() <= cap,
                            "sku {sku} tier {tier} speed {speed} cap {} move {} > {cap}",
                            strict_config.max_tick_move_bps,
                            (state.reference_cents - prev).abs()
                        );
                        prev = state.reference_cents;
                    }
                }
            }
        }
    }
}

#[test]
fn speed_semantics_x1000_range_continuity_and_batch_catchup_equivalence() {
    let config = SimulationVolatilityConfig::default();
    let semantics = SpeedSemantics::from_config(&config);
    assert_eq!(semantics.volatility_multiplier_bps(1), 10_000);
    let mut last = 10_000i64;
    for speed in [1u64, 5, 10, 25, 100, 250, 1000] {
        let mult = semantics.volatility_multiplier_bps(speed);
        assert!(mult >= last, "multiplier must be monotonic");
        assert!(mult >= 10_000);
        assert!(mult <= i64::try_from(config.speed_amplification_max_bps).expect("max"));
        last = mult;
    }
    let x1000_mult = semantics.volatility_multiplier_bps(1000);
    assert!(x1000_mult >= 30_000, "x1000 amplification should be ~3x+");
    assert_eq!(SpeedSemantics::diffusion_multiplier_bps(1), 10_000);
    assert_eq!(SpeedSemantics::diffusion_multiplier_bps(4), 20_000);
    assert_eq!(SpeedSemantics::diffusion_multiplier_bps(100), 100_000);
    assert!(
        SpeedSemantics::diffusion_multiplier_bps(9) < SpeedSemantics::diffusion_multiplier_bps(16)
    );

    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut base =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    // Materialize one unrelated SKU so the sparse touched map is non-empty.
    if let Some(first) = catalog.skus.first() {
        let _ = base.market.ensure_state(&first.id);
    }
    let samples = sample_skus_by_tier(&base, &catalog);
    assert!(samples.len() >= 3);

    let mut slow = base.clone();
    slow.speed = 1;
    let mut fast = base.clone();
    fast.speed = 1000;
    let mut slow_hist: Vec<Vec<i64>> = samples
        .iter()
        .map(|(sku, _)| vec![slow.derived_market_state(sku).expect("d").reference_cents])
        .collect();
    let mut fast_hist: Vec<Vec<i64>> = samples
        .iter()
        .map(|(sku, _)| vec![fast.derived_market_state(sku).expect("d").reference_cents])
        .collect();
    for _ in 0..48 {
        slow.advance_ticks(1);
        fast.advance_ticks(1);
        for (index, (sku, _)) in samples.iter().enumerate() {
            slow_hist[index].push(slow.derived_market_state(sku).expect("d").reference_cents);
            fast_hist[index].push(fast.derived_market_state(sku).expect("d").reference_cents);
        }
    }
    let slow_total: i64 = slow_hist
        .iter()
        .zip(&samples)
        .map(|(prices, (sku, _))| {
            let anchor = base.market.seed(sku).expect("seed").seed_price_cents;
            range_bps(prices, anchor)
        })
        .sum();
    let fast_total: i64 = fast_hist
        .iter()
        .zip(&samples)
        .map(|(prices, (sku, _))| {
            let anchor = base.market.seed(sku).expect("seed").seed_price_cents;
            range_bps(prices, anchor)
        })
        .sum();
    assert!(
        fast_total > slow_total,
        "x1000 realized range sum {fast_total} must exceed x1 {slow_total}"
    );

    // Speed change must not jump the price level at the same game time.
    let before: Vec<_> = samples
        .iter()
        .map(|(sku, _)| slow.derived_market_state(sku).expect("d"))
        .collect();
    slow.speed = 1000;
    for ((sku, _), previous) in samples.iter().zip(&before) {
        let after = slow.derived_market_state(sku).expect("d");
        assert_eq!(after.reference_cents, previous.reference_cents);
        assert_eq!(after.mid_offset_bps, previous.mid_offset_bps);
        assert_eq!(after.fvm_cents, previous.fvm_cents);
        assert!(after.volatility_bps >= previous.volatility_bps);
    }

    // Batched and single-tick advancement produce the same derived state.
    let mut batch = base.clone();
    batch.speed = 1000;
    let mut single = base.clone();
    single.speed = 1000;
    batch.advance_ticks(24);
    for _ in 0..24 {
        single.advance_ticks(1);
    }
    assert_eq!(batch.world_time_ms, single.world_time_ms);
    assert_eq!(
        batch.market.dynamics_speed_time_ms,
        single.market.dynamics_speed_time_ms
    );
    for (sku, _) in &samples {
        assert_eq!(
            batch.derived_market_state(sku).expect("batch"),
            single.derived_market_state(sku).expect("single")
        );
    }
    assert_eq!(batch.market, single.market);
}

#[test]
#[allow(clippy::too_many_lines)]
fn derived_candles_are_bucket_aligned_and_match_touched_semantics() {
    let (mut world, catalog) = common::market_world(T0);
    let samples = sample_skus_by_tier(&world, &catalog);
    let sku = samples[0].0.clone();
    let touched_sku = samples[1].0.clone();
    let elapsed_ticks = 290i64;
    world.world_time_ms = T0 + elapsed_ticks * TICK_MS;
    world.market.dynamics_speed_time_ms = elapsed_ticks * TICK_MS;
    let current_tick = world.current_tick();
    let tick_ms = world.rules.tick_ms.max(1);

    let five = world
        .candles(&sku, CandleInterval::FiveMinutes, 5)
        .expect("5m");
    assert_eq!(five.len(), 5);
    assert_eq!(five.last().expect("last 5m").tick, current_tick);
    for pair in five.windows(2) {
        assert_eq!(pair[1].tick, pair[0].tick + 1);
    }
    for candle in &five {
        assert_eq!(
            candle.start_ms,
            i64::try_from(candle.tick).unwrap() * tick_ms
        );
        assert!(candle.open_cents > 0);
        assert!(candle.high_cents >= candle.open_cents.max(candle.close_cents));
        assert!(candle.low_cents <= candle.open_cents.min(candle.close_cents));
    }

    let ticks_per_hour = u64::try_from((3_600_000i64 / tick_ms).max(1)).unwrap_or(12);
    let hourly = world
        .candles(&sku, CandleInterval::OneHour, 24)
        .expect("1h");
    assert!(!hourly.is_empty());
    assert_eq!(hourly.len(), 24);
    let expected_hour_bucket = (current_tick / ticks_per_hour) * ticks_per_hour;
    assert_eq!(hourly.last().expect("last 1h").tick, expected_hour_bucket);
    for pair in hourly.windows(2) {
        assert_eq!(pair[1].tick, pair[0].tick + ticks_per_hour);
    }
    for candle in &hourly {
        assert_eq!(candle.tick % ticks_per_hour, 0);
        assert_eq!(
            candle.start_ms,
            i64::try_from(candle.tick).unwrap() * tick_ms
        );
        assert!(candle.high_cents >= candle.open_cents.max(candle.close_cents));
        assert!(candle.low_cents <= candle.open_cents.min(candle.close_cents));
    }

    let day_ms = 86_400_000i64;
    let expected_day = u64::try_from(world.world_time_ms.div_euclid(day_ms)).unwrap_or(0);
    let daily = world.candles(&sku, CandleInterval::OneDay, 4).expect("1d");
    assert_eq!(daily.len(), 2, "one completed day plus current partial day");
    assert_eq!(daily.last().expect("last day").tick, expected_day);
    assert_eq!(daily.last().expect("last day").tick, daily[0].tick + 1);
    for candle in &daily {
        assert_eq!(
            candle.start_ms,
            i64::try_from(candle.tick).unwrap() * day_ms
        );
        assert_eq!(
            candle.start_ms.div_euclid(day_ms),
            i64::try_from(candle.tick).unwrap()
        );
        assert!(candle.high_cents >= candle.open_cents.max(candle.close_cents));
        assert!(candle.low_cents <= candle.open_cents.min(candle.close_cents));
    }

    // Touched aggregation labels/timestamps use the same aligned buckets.
    let state = world.market.ensure_state(&touched_sku).expect("touch");
    state.candles = vec![Candle {
        tick: current_tick,
        start_ms: i64::try_from(current_tick).unwrap() * tick_ms,
        open_cents: 100,
        high_cents: 110,
        low_cents: 90,
        close_cents: 105,
        volume_qty: 1,
        volume_gross_cents: 105,
        trades: 1,
    }];
    state.daily_candles = vec![Candle {
        tick: expected_day,
        start_ms: i64::try_from(expected_day).unwrap() * day_ms,
        open_cents: 100,
        high_cents: 110,
        low_cents: 90,
        close_cents: 105,
        volume_qty: 1,
        volume_gross_cents: 105,
        trades: 1,
    }];
    let touched_hourly = world
        .candles(&touched_sku, CandleInterval::OneHour, 24)
        .expect("touched hourly");
    assert_eq!(
        touched_hourly.last().expect("touched hour").tick,
        hourly.last().expect("derived hour").tick
    );
    assert_eq!(
        touched_hourly.last().expect("touched hour").start_ms,
        hourly.last().expect("derived hour").start_ms
    );
    let touched_daily = world
        .candles(&touched_sku, CandleInterval::OneDay, 4)
        .expect("touched daily");
    assert_eq!(
        touched_daily.last().expect("touched day").tick,
        daily.last().expect("derived day").tick
    );
    assert_eq!(
        touched_daily.last().expect("touched day").start_ms,
        daily.last().expect("derived day").start_ms
    );
    let touched_five = world
        .candles(&touched_sku, CandleInterval::FiveMinutes, 5)
        .expect("touched 5m");
    assert_eq!(
        touched_five.last().expect("touched 5m").tick,
        five.last().expect("derived 5m").tick
    );
    assert_eq!(
        touched_five.last().expect("touched 5m").start_ms,
        five.last().expect("derived 5m").start_ms
    );

    // Untraded touched SKU falls back to derived candles coherently.
    let untraded = samples[2].0.clone();
    let _ = world
        .market
        .ensure_state(&untraded)
        .expect("touch untraded");
    let fallback = world
        .candles(&untraded, CandleInterval::OneHour, 24)
        .expect("fallback hourly");
    assert_eq!(
        fallback.last().expect("fallback").tick,
        expected_hour_bucket
    );
    let untraded_quote = world.quote(&untraded, None).expect("untraded quote");
    assert!(untraded_quote.high_24h_cents.is_some());
    assert!(untraded_quote.low_24h_cents.is_some());
    assert!(untraded_quote.change_24h_bps.is_some());
}

#[test]
#[allow(clippy::too_many_lines)]
fn multi_tick_delta_uses_sqrt_diffusion_and_stays_bounded() {
    let (base, catalog) = common::market_world(T0);
    let samples = sample_skus_by_tier(&base, &catalog);
    let tick_ms = base.rules.tick_ms.max(1);
    let initial_phase = base.market.dynamics_speed_time_ms;
    let initial_last = base.market.dynamics_last_tick;
    assert_eq!(initial_phase, 0);
    let max_tick_move = base.rules.simulation.volatility.max_tick_move_bps;

    for delta_ticks in [24u64, 2_400u64] {
        let end_ms = i64::try_from(initial_last.saturating_add(delta_ticks))
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        let mut jump = base.clone();
        jump.world_time_ms = end_ms;
        jump.on_market_tick(end_ms);
        let expected = engine::valuation::mul_div_sat(
            tick_ms,
            SpeedSemantics::diffusion_multiplier_bps(delta_ticks),
            10_000,
        )
        .max(1);
        assert_eq!(jump.market.dynamics_speed_time_ms, expected);
        assert!(
            jump.market.dynamics_speed_time_ms
                < tick_ms.saturating_mul(i64::try_from(delta_ticks).unwrap_or(i64::MAX))
        );
        assert!(jump.market.dynamics_speed_time_ms > tick_ms);
        let mut jump_again = base.clone();
        jump_again.world_time_ms = end_ms;
        jump_again.on_market_tick(end_ms);
        assert_eq!(jump.market, jump_again.market);

        // The derived price/state must equal a world whose authoritative phase
        // is exactly the sqrt-diffused phase, not the full elapsed delta.
        let expected_ticks = expected / tick_ms;
        let mut expected_world = base.clone();
        expected_world.world_time_ms = T0 + expected_ticks * tick_ms;
        expected_world.market.dynamics_speed_time_ms = 0;
        let mut linear_world = base.clone();
        linear_world.world_time_ms = end_ms;
        linear_world.market.dynamics_speed_time_ms = 0;
        let mut differs_from_linear = false;
        for (sku, _) in &samples {
            let before = base.derived_market_state(sku).expect("before");
            let after = jump.derived_market_state(sku).expect("after");
            let expected_state = expected_world.derived_market_state(sku).expect("sqrt");
            let linear_state = linear_world.derived_market_state(sku).expect("linear");
            assert_eq!(
                after, expected_state,
                "delta {delta_ticks} sku {sku} must use sqrt-diffused phase"
            );
            if after != linear_state {
                differs_from_linear = true;
            }
            assert!(after.reference_cents > 0);
            assert!(after.reference_cents >= after.collar_min_cents);
            assert!(after.reference_cents <= after.collar_max_cents);
            let allowed_ticks = expected_ticks
                .min(i64::try_from(delta_ticks).unwrap_or(i64::MAX))
                .max(1);
            let bound = scale_bps(
                before.reference_cents.max(1),
                i64::try_from(max_tick_move)
                    .unwrap_or(500)
                    .saturating_mul(allowed_ticks.min(100)),
            )
            .max(1);
            assert!((after.reference_cents - before.reference_cents).abs() <= bound);
        }
        assert!(
            differs_from_linear,
            "delta {delta_ticks} sqrt phase must differ from linear elapsed phase"
        );
        let probe = &samples[0].0;
        let expected_probe = expected_world.derived_market_state(probe).expect("probe");
        let jump_quote = jump.quote(probe, None).expect("jump quote");
        assert_eq!(
            jump_quote.reference_price_cents, expected_probe.reference_cents,
            "quote must observe sqrt phase"
        );
        assert_eq!(
            jump.market_reference_price(probe).expect("jump ref"),
            expected_probe.reference_cents
        );
        assert_eq!(
            jump.order_book(probe, None, 5)
                .expect("jump book")
                .reference_price_cents,
            expected_probe.reference_cents
        );
        let jump_candles = jump
            .candles(probe, CandleInterval::FiveMinutes, 3)
            .expect("jump candles");
        assert_eq!(
            jump_candles.last().expect("jump candle").close_cents,
            expected_probe.reference_cents,
            "derived candles must observe sqrt phase"
        );
    }

    // Tick-by-tick batch/chunking remains linear-time equivalent and bounded.
    let mut batch = base.clone();
    batch.advance_ticks(24);
    let mut chunked = base.clone();
    for _ in 0..24 {
        chunked.advance_ticks(1);
    }
    assert_eq!(batch.market, chunked.market);
    for (sku, _) in &samples {
        let state = batch.derived_market_state(sku).expect("batch derived");
        assert!(state.reference_cents >= state.collar_min_cents);
        assert!(state.reference_cents <= state.collar_max_cents);
        assert_eq!(
            state,
            chunked.derived_market_state(sku).expect("chunk derived")
        );
    }
}

#[test]
fn derived_read_paths_move_untouched_skus_without_materializing_catalog() {
    let (catalog, content) = common::load_catalog_and_content(&common::repository_data_dir());
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    assert!(catalog.skus.len() >= 38_000);
    let samples = sample_skus_by_tier(&world, &catalog);
    let skus_before = world.market.skus.len();
    let seed_before: Vec<i64> = samples
        .iter()
        .map(|(sku, _)| world.market.seed(sku).expect("seed").seed_price_cents)
        .collect();
    let index_before = world.market_index_summary(T0);

    // Advance derived game time a day without ticking/materializing the catalog.
    let elapsed = DAY_MS;
    world.world_time_ms = T0 + elapsed;
    world.market.dynamics_speed_time_ms = elapsed;

    let mut moved = 0usize;
    let mut range_seen = 0usize;
    for ((sku, _tier), seed) in samples.iter().zip(&seed_before) {
        let derived = world.derived_market_state(sku).expect("derived");
        assert_eq!(derived.anchor_cents, *seed);
        assert!(derived.reference_cents > 0);
        let quote = world.quote(sku, None).expect("quote");
        let quote_again = world.quote(sku, None).expect("quote again");
        assert_eq!(quote, quote_again);
        assert_eq!(quote.reference_price_cents, derived.reference_cents);
        assert_eq!(
            world.market_reference_price(sku).expect("reference"),
            derived.reference_cents
        );
        assert_eq!(quote.fvm_cents, derived.fvm_cents);
        assert!(
            quote.sparkline.len() > 1,
            "untouched quote should expose derived sparkline for {sku}"
        );
        assert!(quote.high_24h_cents.is_some() && quote.low_24h_cents.is_some());
        assert!(quote.change_24h_bps.is_some());
        if quote.reference_price_cents != *seed {
            moved += 1;
        }
        let candles = world
            .candles(sku, CandleInterval::FiveMinutes, 24)
            .expect("candles");
        assert!(!candles.is_empty(), "untouched candles must be derived");
        assert!(candles.iter().all(|candle| candle.open_cents > 0
            && candle.high_cents >= candle.low_cents
            && candle.close_cents >= candle.low_cents
            && candle.close_cents <= candle.high_cents));
        range_seen += 1;
        let book = world.order_book(sku, None, 5).expect("book");
        assert_eq!(book.reference_price_cents, derived.reference_cents);
        assert_eq!(book.fvm_cents, derived.fvm_cents);
        let indicative = world
            .indicative_book(sku)
            .expect("indicative")
            .expect("enabled");
        assert_eq!(indicative.mid_cents, derived.fvm_cents.max(1));
        let vault_quote = sku_quote(&world, sku, None).expect("vault quote");
        assert!(vault_quote.sale_cents > 0);
        let vault_key = vault_list_key(&world, sku, None).expect("vault key");
        assert_eq!(
            vault_key.reference_price_cents,
            derived.reference_cents.max(1)
        );
    }
    assert!(
        moved >= samples.len().saturating_sub(1),
        "untouched samples must move"
    );
    assert_eq!(range_seen, samples.len());

    let index_after = world.market_index_summary(T0 + elapsed);
    assert_ne!(
        index_after.index_value_micros,
        index_before.index_value_micros
    );
    assert!(index_after.breadth_bps >= 0 && index_after.breadth_bps <= 10_000);
    assert_eq!(
        world.market.skus.len(),
        skus_before,
        "read paths must not materialize all catalog SKUs"
    );

    // Speed changes keep the level continuous while scaling derived volatility.
    let before_speed: Vec<_> = samples
        .iter()
        .map(|(sku, _)| world.derived_market_state(sku).expect("derived"))
        .collect();
    world.speed = 1000;
    for ((sku, _), previous) in samples.iter().zip(&before_speed) {
        let after = world.derived_market_state(sku).expect("derived");
        assert_eq!(after.reference_cents, previous.reference_cents);
        assert!(after.volatility_bps >= previous.volatility_bps);
    }
}

#[test]
fn active_boom_targets_survive_sparse_touched_eviction_and_prune() {
    let (mut world, catalog) = common::market_world(T0);
    world
        .trigger_boom_template("boom_sticker_boom", "test", T0)
        .expect("trigger sticker boom");
    let targets: Vec<String> = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "sticker_boom")
        .map(|boom| boom.targets.clone())
        .expect("sticker boom runtime");
    assert!(!targets.is_empty(), "boom targets required");
    let mut others = catalog
        .skus
        .iter()
        .map(|sku| sku.id.clone())
        .filter(|id| !targets.contains(id));
    for sku in others.by_ref().take(MAX_TOUCHED_SKU_STATES - 4) {
        world.market.ensure_state(&sku).expect("prefill state");
    }
    // Boom shocks insert target states while the sparse map is hot; active
    // boom targets must rank above ordinary book-indexed entries.
    for sku in &targets {
        world
            .apply_reference_shock(sku, 1_000)
            .expect("boom shock target");
    }
    assert!(
        world.market.skus.len() <= MAX_TOUCHED_SKU_STATES,
        "touched map must stay capped"
    );
    // Additional non-target touches through world hooks leave targets intact.
    for sku in others.take(32) {
        world
            .set_vault_quote_hook(&sku, Some(123))
            .expect("touch non-target");
    }
    assert_eq!(world.market.skus.len(), MAX_TOUCHED_SKU_STATES);
    for sku in &targets {
        assert!(
            world.market.skus.contains_key(sku),
            "active boom target {sku} evicted by ensure_state"
        );
    }
    world.on_market_tick(T0 + TICK_MS);
    assert_eq!(world.market.skus.len(), MAX_TOUCHED_SKU_STATES);
    for sku in &targets {
        assert!(
            world.market.skus.contains_key(sku),
            "active boom target {sku} evicted by market prune"
        );
    }
}

#[test]
fn sparse_touched_state_stays_capped_and_snapshot_bounded() {
    let (catalog, content) = common::load_catalog_and_content(&common::repository_data_dir());
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    let baseline_len = serde_json::to_vec(&world.to_snapshot_value().expect("baseline"))
        .expect("encode")
        .len();
    let mut touched = 0usize;
    let mut touched_ids = Vec::new();
    for sku in &catalog.skus {
        if world.market.seed(&sku.id).is_none() {
            continue;
        }
        world.market.ensure_state(&sku.id).expect("touch");
        touched_ids.push(sku.id.clone());
        touched += 1;
        if touched > MAX_TOUCHED_SKU_STATES + 40 {
            break;
        }
    }
    assert!(touched > MAX_TOUCHED_SKU_STATES);
    assert_eq!(world.market.skus.len(), MAX_TOUCHED_SKU_STATES);
    if let Some(pruned) = touched_ids
        .iter()
        .find(|id| !world.market.skus.contains_key(*id))
        .cloned()
    {
        world.market.ensure_state(&pruned).expect("re-touch");
        assert!(world.market.skus.contains_key(&pruned));
        assert_eq!(world.market.skus.len(), MAX_TOUCHED_SKU_STATES);
    }
    world.on_market_tick(T0 + TICK_MS);
    assert!(
        world.market.skus.len() <= MAX_TOUCHED_SKU_STATES,
        "touched sparse map must be capped, got {} > {}",
        world.market.skus.len(),
        MAX_TOUCHED_SKU_STATES
    );
    let sample_candle = Candle {
        tick: 1,
        start_ms: T0,
        open_cents: 100,
        high_cents: 110,
        low_cents: 90,
        close_cents: 105,
        volume_qty: 7,
        volume_gross_cents: 735,
        trades: 2,
    };
    let sample_daily = Candle {
        tick: 1,
        start_ms: DAY_MS,
        open_cents: 100,
        high_cents: 120,
        low_cents: 80,
        close_cents: 105,
        volume_qty: 20,
        volume_gross_cents: 2_100,
        trades: 5,
    };
    let sample_trade = engine::market::RecentTrade {
        trade_id: 1,
        tape_id: 1,
        world_time_ms: T0,
        unit_price_cents: 100,
        qty: 1,
        gross_cents: 100,
        buyer_id: "buyer".to_string(),
        seller_id: "seller".to_string(),
        side: engine::market::OrderSide::Buy,
        order_id: Some("order".to_string()),
        maker_order_id: Some("maker".to_string()),
    };
    for state in world.market.skus.values_mut() {
        state.candles = vec![sample_candle.clone(); 500];
        state.daily_candles = vec![sample_daily.clone(); 32];
        state.recent_trades = vec![sample_trade.clone(); 100];
    }
    let encoded =
        serde_json::to_vec(&world.to_snapshot_value().expect("snapshot")).expect("encode");
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "snapshot must remain bounded (<32MB), baseline {baseline_len}, got {}",
        encoded.len()
    );
}
