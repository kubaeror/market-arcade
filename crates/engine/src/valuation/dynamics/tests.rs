use domain::content::config::SimulationVolatilityConfig;

use crate::sim::SpeedSemantics;
use crate::valuation::mul_div_sat;
use crate::world::World;

use super::pure::FAST_BUCKET_MS;
use super::{
    DerivedBaselineContext, DerivedMarketInputs, DerivedNoiseCache, derived_market_state,
    derived_market_state_with_origin_cache,
};

#[test]
fn historical_derived_cache_matches_uncached_and_invalidates() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    let mut world =
        crate::world::initialize_new_world(&catalog, &content, &config, 730, 1_700_006_400_000)
            .expect("world");
    world.advance_ticks(2);
    let sku = world.market.seeds.keys().next().cloned().expect("seed sku");
    let at_world_time_ms = world.world_time_ms - 36_000_000;
    let expected_for = |world: &World| {
        let tick_ms = world.rules.tick_ms.max(1);
        let now_tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let at_tick = u64::try_from(at_world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let delta_ticks = now_tick.saturating_sub(at_tick);
        let phase_now = world.effective_dynamics_phase_ms();
        let multiplier = SpeedSemantics::from_config(&world.rules.simulation.volatility)
            .volatility_multiplier_bps(world.market_active_speed());
        let delta_ms = i64::try_from(delta_ticks)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        let phase = phase_now
            .saturating_sub(mul_div_sat(delta_ms, multiplier, 10_000))
            .max(0);
        let seed = world.market.require_seed(&sku).expect("seed");
        let inputs = DerivedMarketInputs {
            world_seed: world.seed,
            sku: &sku,
            seed_price_cents: seed.seed_price_cents,
            liquidity_tier: seed.liquidity_tier.as_str(),
            supply_tier: world.market.supply_tiers.get(&sku).copied(),
            tick: at_tick,
            tick_ms,
            world_time_ms: at_world_time_ms,
            created_at_ms: world.created_at_ms,
            speed_phase_ms: phase,
            active_speed: world.market_active_speed(),
            config: &world.rules.simulation.volatility,
            min_price_cents: world.rules.valuation.reference.min_price_cents,
            touched: None,
            pressure_bps: world
                .supply_ledger_pressure_bps(&sku)
                .saturating_add(world.fundamental_pressure_bps(&sku)),
            event_shock_bps: world.event_shock_bps_for_sku(&sku),
        };
        derived_market_state(&inputs)
    };
    let expected = expected_for(&world);
    let cached = world
        .derived_market_state_at_world_time(&sku, at_world_time_ms)
        .expect("cached history");
    assert_eq!(cached, expected);
    // Repeat hits the cache and stays identical.
    assert_eq!(
        world
            .derived_market_state_at_world_time(&sku, at_world_time_ms)
            .expect("cached history repeat"),
        expected
    );
    // Active event shock changes the key and invalidates the cached entry.
    world.world_time_ms = at_world_time_ms + 86_400_000;
    let event = crate::world_events::WorldEvent {
        id: "hist-evt".to_string(),
        template_id: "hist-evt".to_string(),
        kind: "flash".to_string(),
        name: "History".to_string(),
        description: String::new(),
        tier: "flash".to_string(),
        source: "manual".to_string(),
        start_at_ms: at_world_time_ms - 1_000,
        end_at_ms: at_world_time_ms + 2 * 86_400_000,
        announced_at_ms: at_world_time_ms - 1_000,
        params: serde_json::Value::Null,
        targets: vec![sku.clone()],
        categories: Vec::new(),
        summary: String::new(),
        headline: String::new(),
        effects: crate::world_events::EventEffects {
            reference_shock_bps: 800,
            ..Default::default()
        },
        news_id: None,
        finalized: false,
        boom_id: None,
    };
    world.world_events.events.push(event);
    let expected = expected_for(&world);
    let cached = world
        .derived_market_state_at_world_time(&sku, at_world_time_ms)
        .expect("cached history after event");
    assert_eq!(cached, expected);
}

#[test]
fn derived_baseline_context_matches_derived_market_state_for_untouched_skus() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    for speed in [1_u64, 5, 1_000] {
        let mut world =
            crate::world::initialize_new_world(&catalog, &content, &config, 730, 1_700_006_400_000)
                .expect("world");
        world.speed = speed;
        world.advance_ticks(5);
        let mut sample = Vec::new();
        let mut tiers = std::collections::BTreeSet::new();
        for sku in world.market.seeds.keys() {
            let seed = world.market.require_seed(sku).expect("seed");
            if tiers.insert(seed.liquidity_tier.clone()) || sample.len() < 4 {
                sample.push(sku.clone());
            }
            if sample.len() >= 8 && tiers.len() >= 3 {
                break;
            }
        }
        assert!(!sample.is_empty());
        for extreme_config in [false, true] {
            world.rules.simulation.volatility = config.simulation.volatility.clone();
            if extreme_config {
                let volatility = &mut world.rules.simulation.volatility;
                volatility.collar_min_bps = 9_999;
                volatility.collar_max_bps = 10_001;
                volatility.daily_drift_max_bps = 10_000;
                volatility.event_shock_max_bps = 50_000;
                volatility.max_tick_move_bps = 5_000;
            }
            for phase_ms in [0, 1, FAST_BUCKET_MS - 1, FAST_BUCKET_MS, FAST_BUCKET_MS * 3] {
                world.market.dynamics_speed_time_ms = phase_ms;
                world.world_time_ms = world.created_at_ms.saturating_add(phase_ms);
                let derived_baseline = DerivedBaselineContext::for_world(&world);
                let tick_ms = world.rules.tick_ms.max(1);
                let tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
                for sku in &sample {
                    let seed = world.market.require_seed(sku).expect("seed");
                    let supply_tier = world.market.supply_tiers.get(sku).copied();
                    for pressure_bps in [-1_000_000, -400, 0, 700, 1_000_000] {
                        for event_shock_bps in [-1_000_000, -150, 0, 250, 1_000_000] {
                            let inputs = DerivedMarketInputs {
                                world_seed: world.seed,
                                sku,
                                seed_price_cents: seed.seed_price_cents,
                                liquidity_tier: seed.liquidity_tier.as_str(),
                                supply_tier,
                                tick,
                                tick_ms,
                                world_time_ms: world.world_time_ms,
                                created_at_ms: world.created_at_ms,
                                speed_phase_ms: world.effective_dynamics_phase_ms(),
                                active_speed: world.market_active_speed(),
                                config: &world.rules.simulation.volatility,
                                min_price_cents: world.rules.valuation.reference.min_price_cents,
                                touched: None,
                                pressure_bps,
                                event_shock_bps,
                            };
                            let expected = derived_market_state(&inputs).fvm_cents;
                            let actual = derived_baseline.untouched_fvm_cents(
                                sku,
                                seed.seed_price_cents,
                                seed.liquidity_tier.as_str(),
                                supply_tier,
                                pressure_bps,
                                event_shock_bps,
                            );
                            assert_eq!(
                                actual, expected,
                                "context mismatch speed={speed} extreme={extreme_config} phase={phase_ms} sku={sku} pressure={pressure_bps} shock={event_shock_bps}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn noise_origin_cache_matches_uncached_across_inputs() {
    let config = SimulationVolatilityConfig::default();
    let mut cache = DerivedNoiseCache::default();
    for seed in [730_u64, 731] {
        for tier in ["low", "medium", "high"] {
            for phase_ms in [0, 300_000, 3_600_000, 12 * 3_600_000, 7 * 86_400_000] {
                for pressure_bps in [-400, 0, 700] {
                    for event_shock_bps in [-150, 0, 250] {
                        for sku in ["skin-test_ft_normal", "sticker-34_stack"] {
                            let inputs = DerivedMarketInputs {
                                world_seed: seed,
                                sku,
                                seed_price_cents: 10_000,
                                liquidity_tier: tier,
                                supply_tier: None,
                                tick: u64::try_from(phase_ms / 300_000).unwrap_or(0),
                                tick_ms: 300_000,
                                world_time_ms: 1_700_006_400_000 + phase_ms,
                                created_at_ms: 1_700_006_400_000,
                                speed_phase_ms: phase_ms,
                                active_speed: 1,
                                config: &config,
                                min_price_cents: 1,
                                touched: None,
                                pressure_bps,
                                event_shock_bps,
                            };
                            let cached =
                                derived_market_state_with_origin_cache(&inputs, Some(&mut cache));
                            let uncached = derived_market_state(&inputs);
                            assert_eq!(
                                cached, uncached,
                                "cached derived state must match uncached for seed={seed} tier={tier} phase={phase_ms} pressure={pressure_bps} shock={event_shock_bps} sku={sku}"
                            );
                        }
                    }
                }
            }
        }
    }
}
