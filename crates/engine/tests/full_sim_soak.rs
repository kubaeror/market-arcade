//! Task T58 deterministic multi-day soak, 1k/2k scale snapshots and x1000 /
//! catch-up equivalence. Heavy release runs are `#[ignore]` for nightly CI.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::economy::money_supply;
use engine::invariants::{INVARIANT_REGISTRY, InvariantScope, check_world};
use engine::sim::{DeadlineStage, bots::BotVenue};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const DAY_TICKS: u64 = 288;

fn small_bands() -> BTreeMap<String, u32> {
    [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 2_u32))
    .collect()
}

fn build_world(seed: u64, configure: impl FnOnce(&mut GameConfig)) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world
}

fn assert_full_invariants(world: &World, label: &str, sample_limit: usize) {
    let scope = InvariantScope::sampled(world, sample_limit);
    let report = check_world(world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| {
                format!(
                    "{}: {}",
                    check.id,
                    check.failure.as_deref().unwrap_or("invariant failed")
                )
            })
            .collect();
        panic!("{label}: invariant failures: {}", failures.join("; "));
    }
    assert_eq!(report.checks_run, INVARIANT_REGISTRY.len());
    let supply = money_supply(world);
    assert_eq!(
        supply.conservation_residual_cents, 0,
        "{label}: cash conservation residual"
    );
    assert_eq!(
        supply.total_cents, supply.external_net_inflow_cents,
        "{label}: supply equals tracked external inflow"
    );
    world
        .validate_supply_ledger()
        .unwrap_or_else(|err| panic!("{label}: supply ledger invalid: {err}"));
    let deadlines = world.deadline_metrics();
    assert_eq!(deadlines.late_skips, 0, "{label}: late deadline skips");
    assert_eq!(
        deadlines.missed_stage_ticks, 0,
        "{label}: missed deadline stage ticks"
    );
    assert_eq!(
        deadlines.stage_runs,
        deadlines
            .ticks
            .saturating_mul(u64::try_from(DeadlineStage::ALL.len()).unwrap_or(0)),
        "{label}: deadline stage count"
    );
}

#[test]
#[ignore = "nightly release 7-day week soak; run with --release -- --ignored"]
fn soak_7_day_week_release_budget_and_invariants() {
    let started = Instant::now();
    let mut world = build_world(730, |config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = small_bands();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 64;
        config.simulation.population.max_archived = 64;
        config.simulation.scheduler.agent_actions_per_tick = 48;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 48;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 48;
        config.simulation.scheduler.fairness_window_ticks = 20;
    });
    let start_supply = money_supply(&world);
    let mut prev_supply_total = start_supply.total_cents;
    let mut max_daily_growth_bps = 0i64;
    let mut fills_by_venue: BTreeMap<String, u64> = BTreeMap::new();
    let mut day_boundaries = 0u64;
    for day in 0..7u64 {
        world.advance_ticks(DAY_TICKS);
        assert_full_invariants(&world, &format!("soak day {day}"), 32);
        let supply = money_supply(&world);
        assert_eq!(supply.conservation_residual_cents, 0);
        if prev_supply_total > 0 {
            let growth_bps = engine::valuation::mul_div_sat(
                supply.total_cents.saturating_sub(prev_supply_total),
                10_000,
                prev_supply_total,
            );
            assert!(
                growth_bps.abs() <= 1_000,
                "soak day {day}: daily supply growth {growth_bps} bps exceeds inflation bound"
            );
            max_daily_growth_bps = max_daily_growth_bps.max(growth_bps.abs());
        }
        prev_supply_total = supply.total_cents;
        day_boundaries += 1;
    }
    for entry in &world.tape.entries {
        let key = entry.venue.as_str().to_string();
        let count = fills_by_venue.entry(key).or_insert(0);
        *count = count.saturating_add(1);
    }
    for deal in world.quiet.deals.values() {
        if deal.status == engine::quiet::QuietDealStatus::Settled {
            let count = fills_by_venue.entry("quiet".to_string()).or_insert(0);
            *count = count.saturating_add(1);
        }
    }
    let counters = world.bot_scheduler_counters();
    assert_eq!(counters.starved, 0);
    assert_eq!(counters.fairness_violations, 0);
    assert_eq!(counters.late_skips, 0);
    assert!(counters.max_fairness_gap_ticks <= 20);
    for archetype in [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ] {
        assert!(
            world
                .bot_scheduler_metrics()
                .archetype_totals(archetype)
                .successful
                > 0,
            "soak archetype {archetype} made no successful progress"
        );
    }
    let active_venues: BTreeSet<String> = world
        .bot_scheduler_metrics()
        .by_venue_archetype
        .iter()
        .filter(|(_, by_arch)| by_arch.values().any(|counters| counters.successful > 0))
        .map(|(venue, _)| venue.clone())
        .collect();
    assert!(
        active_venues.len() >= 8,
        "soak venue coverage too narrow: {active_venues:?}"
    );
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let uncompressed_bytes = serde_json::to_vec(&snapshot).expect("snapshot json").len();
    assert!(
        uncompressed_bytes < 64 * 1024 * 1024,
        "soak snapshot {uncompressed_bytes} bytes exceeds bounded history budget"
    );
    let elapsed = started.elapsed();
    let budget_ms = if cfg!(debug_assertions) {
        600_000
    } else {
        300_000
    };
    assert!(
        elapsed.as_millis() < budget_ms,
        "7-day soak took {elapsed:?} >= {budget_ms} ms"
    );
    println!(
        "{}",
        serde_json::json!({
            "scenario": "soak_7_day_release",
            "days": 7,
            "day_boundaries": day_boundaries,
            "ticks": world.deadline_metrics().ticks,
            "elapsed_ms": elapsed.as_millis(),
            "budget_ms": budget_ms,
            "snapshot_uncompressed_bytes": uncompressed_bytes,
            "fills_by_venue": fills_by_venue,
            "active_venues": active_venues,
            "bot_actions": counters.total_actions,
            "max_fairness_gap_ticks": counters.max_fairness_gap_ticks,
            "max_daily_supply_growth_bps": max_daily_growth_bps,
            "supply_total_cents": money_supply(&world).total_cents,
        })
    );
}

fn build_scale_world(seed: u64, stress: bool) -> (World, Instant) {
    let build_start = Instant::now();
    let world = build_world(seed, |config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = true;
        config.simulation.population.stress_multiplier_bps = 20_000;
        if stress {
            config.simulation.population.bands =
                domain::content::config::default_population_bands()
                    .into_iter()
                    .map(|(archetype, count)| (archetype, count.saturating_mul(2)))
                    .collect();
            config.simulation.population.max_active = 4_000;
            config.simulation.population.max_archived = 4_000;
        }
    });
    (world, build_start)
}

#[test]
#[ignore = "nightly release 1k default/2k stress scale budgets; run with --release -- --ignored"]
fn population_1k_default_and_2k_stress_snapshot_and_tick_budgets_release() {
    for (label, expected, stress, seed) in [
        ("1k_default", 1_000_usize, false, 730_u64),
        ("2k_stress", 2_000_usize, true, 731_u64),
    ] {
        let (mut world, build_start) = build_scale_world(seed, stress);
        let build_ms = build_start.elapsed().as_millis();
        let bands = world.active_agent_band_counts();
        let band_total: usize = bands.values().sum();
        assert_eq!(
            band_total, expected,
            "{label}: band counts {bands:?} must sum to {expected}"
        );
        assert_eq!(
            world.active_agent_count(),
            expected,
            "{label}: active count"
        );
        let profile = world
            .create_profile("Scale Tester", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        let snapshot_value = world.to_snapshot_value().expect("snapshot");
        let snapshot_bytes = serde_json::to_vec(&snapshot_value)
            .expect("snapshot json")
            .len();
        assert!(
            snapshot_bytes < 64 * 1024 * 1024,
            "{label}: uncompressed snapshot {snapshot_bytes} exceeds 64 MiB guard"
        );
        let tick_start = Instant::now();
        world.advance_ticks(4);
        let tick_ms = tick_start.elapsed().as_millis();
        assert_eq!(world.deadline_metrics().ticks, 4);
        assert_eq!(
            world.deadline_metrics().stage_runs,
            4 * u64::try_from(DeadlineStage::ALL.len()).unwrap_or(0)
        );
        assert_eq!(world.deadline_metrics().late_skips, 0);
        assert_eq!(world.deadline_metrics().missed_stage_ticks, 0);
        let counters = world.bot_scheduler_counters();
        assert_eq!(counters.starved, 0, "{label}: starved slots");
        assert_eq!(counters.fairness_violations, 0, "{label}: fairness");
        assert!(
            counters.total_actions > 0,
            "{label}: scheduler made no actions"
        );
        assert!(
            world.profile(&profile).is_some(),
            "{label}: profile retained"
        );
        assert_full_invariants(&world, label, 48);
        let budget_ms = if cfg!(debug_assertions) {
            600_000
        } else {
            180_000
        };
        assert!(
            tick_ms < budget_ms,
            "{label}: 4 ticks took {tick_ms} ms >= {budget_ms} ms"
        );
        println!(
            "{}",
            serde_json::json!({
                "scenario": label,
                "population": expected,
                "bands": bands,
                "build_ms": build_ms,
                "ticks": 4,
                "tick_ms": tick_ms,
                "tick_budget_ms": budget_ms,
                "snapshot_uncompressed_bytes": snapshot_bytes,
                "bot_actions": counters.total_actions,
                "max_fairness_gap_ticks": counters.max_fairness_gap_ticks,
            })
        );
    }
}

fn normalize_snapshot(world: &World) -> serde_json::Value {
    let mut value = world.to_snapshot_value().expect("snapshot");
    value["revision"] = serde_json::json!(0);
    if let Some(entries) = value["tape"]["entries"].as_array_mut() {
        for entry in entries {
            entry["revision"] = serde_json::json!(0);
        }
    }
    value
}

#[test]
#[ignore = "nightly release x1000 chunked replay and 1-day catch-up equivalence; run with --release -- --ignored"]
fn x1000_chunked_replay_and_catchup_equivalence_release() {
    let configure = |config: &mut GameConfig| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = small_bands();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 64;
        config.simulation.population.max_archived = 64;
        config.clock.offline_catchup_speed = 1;
        config.simulation.scheduler.agent_actions_per_tick = 64;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 64;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 64;
        config.simulation.scheduler.fairness_window_ticks = 20;
    };
    let started = Instant::now();
    let mut continuous = build_world(741, |config| {
        configure(config);
    });
    continuous.speed = 1000;
    continuous
        .create_profile("x1000 Tester", Difficulty::Standard, None, T0)
        .expect("profile");
    let mut chunked = {
        let mut world = build_world(741, |config| {
            configure(config);
        });
        world.speed = 1000;
        world
            .create_profile("x1000 Tester", Difficulty::Standard, None, T0)
            .expect("profile");
        world
    };
    continuous.advance_ticks(DAY_TICKS);
    for chunk in [17_u64, 48, 96, 127] {
        chunked.advance_ticks(chunk);
    }
    assert_eq!(
        normalize_snapshot(&continuous),
        normalize_snapshot(&chunked),
        "x1000 continuous vs chunked 1-day replay must match"
    );
    assert_eq!(
        continuous.deadline_metrics(),
        chunked.deadline_metrics(),
        "x1000 deadlines must match chunked replay"
    );
    assert_full_invariants(&continuous, "x1000 1-day continuous", 32);

    let mut live = build_world(742, |config| {
        configure(config);
    });
    let live_profile = live
        .create_profile("Catchup Tester", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let mut caught = build_world(742, |config| {
        configure(config);
    });
    caught
        .create_profile("Catchup Tester", Difficulty::Standard, None, T0)
        .expect("profile");
    let target = T0 + i64::try_from(DAY_TICKS).expect("fits") * TICK;
    live.select_session(&live_profile, false, T0)
        .expect("live session");
    live.advance_online_to(target);
    caught
        .select_session_deferred(&live_profile, false, target)
        .expect("deferred session");
    let report = caught
        .run_full_deferred_catchup(7, target)
        .expect("catchup report");
    assert_eq!(report.ticks, DAY_TICKS);
    for world in [&mut live, &mut caught] {
        world.active_session = None;
        world.session_ended_at_ms = None;
        world.last_catchup = None;
        world.catchup_progress = None;
        world.offline_reports.clear();
        world.rng.draws = 0;
        for profile in &mut world.profiles {
            profile.last_played_at_ms = None;
        }
    }
    assert_eq!(
        normalize_snapshot(&live),
        normalize_snapshot(&caught),
        "1-day live x1 and chunked catch-up must match"
    );
    assert_eq!(live.deadline_metrics(), caught.deadline_metrics());
    assert_full_invariants(&live, "x1 live 1-day", 32);
    let elapsed = started.elapsed();
    let budget_ms = if cfg!(debug_assertions) {
        600_000
    } else {
        300_000
    };
    assert!(
        elapsed.as_millis() < budget_ms,
        "x1000/catch-up equivalence took {elapsed:?} >= {budget_ms} ms"
    );
    println!(
        "{}",
        serde_json::json!({
            "scenario": "x1000_chunked_replay_and_catchup",
            "ticks": DAY_TICKS,
            "elapsed_ms": elapsed.as_millis(),
            "budget_ms": budget_ms,
            "venues": BotVenue::ALL.len(),
            "supply_total_cents": money_supply(&live).total_cents,
        })
    );
}
