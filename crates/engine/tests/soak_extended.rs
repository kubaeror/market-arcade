//! Task T62: extended deterministic 14-day/30-day soak with bounded
//! invariants, supply/wealth budgets and a fast smoke/budget contract test.
//!
//! Heavy release soaks are `#[ignore]` and run only in the bounded nightly
//! jobs (`.github/workflows/nightly.yml`). The non-ignored smoke test runs a
//! single small-band day so the same day-boundary assertions and budget
//! contract stay covered in the regular workspace suite.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;
use std::time::Instant;

use domain::content::config::GameConfig;
use engine::economy::money_supply;
use engine::invariants::{INVARIANT_REGISTRY, InvariantScope, check_world};
use engine::sim::DeadlineStage;
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const DAY_TICKS: u64 = 288;

struct SoakPlan {
    days: u64,
    ticks: u64,
    budget_ms: u128,
    /// Maximum allowed absolute daily supply change (signed delta magnitude)
    /// in bps, matching the release harness inflation/contraction bound.
    max_daily_growth_abs_bps: i64,
}

fn soak_plan(days: u64, release: bool) -> SoakPlan {
    assert!(
        (1..=30).contains(&days),
        "extended soak days must be in 1..=30, got {days}"
    );
    // Release per-day budget: 14 days -> ~10.5 minutes, 30 days -> ~22.5
    // minutes. Debug builds get 8x headroom for unoptimized tick loops on
    // shared runners. All budgets are total wall-clock ceilings asserted at the
    // end of the soak.
    let per_day_release_ms: u128 = 45_000;
    let budget_ms = u128::from(days) * per_day_release_ms * if release { 1 } else { 8 };
    SoakPlan {
        days,
        ticks: days * DAY_TICKS,
        budget_ms,
        max_daily_growth_abs_bps: 1_000,
    }
}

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

fn build_world(seed: u64, bands: BTreeMap<String, u32>) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    {
        let config: &mut GameConfig = &mut content.config;
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = bands;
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
    }
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world
}

fn assert_invariants(world: &World, label: &str, sample_limit: usize) {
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

fn signed_supply_change_bps(prev_supply_total: i64, current_supply_total: i64) -> i64 {
    if prev_supply_total <= 0 {
        return 0;
    }
    let delta = i128::from(current_supply_total) - i128::from(prev_supply_total);
    let delta = i64::try_from(delta).unwrap_or(if delta < 0 { i64::MIN } else { i64::MAX });
    engine::valuation::mul_div_sat(delta, 10_000, prev_supply_total)
}

fn run_extended_soak(days: u64, seed: u64, bands: BTreeMap<String, u32>, release: bool) -> u128 {
    let plan = soak_plan(days, release);
    let started = Instant::now();
    let mut world = build_world(seed, bands);
    let start_supply = money_supply(&world);
    let mut prev_supply_total = start_supply.total_cents;
    let mut max_daily_growth_abs_bps = 0i64;
    let mut day_boundaries = 0u64;
    for day in 0..plan.days {
        world.advance_ticks(DAY_TICKS);
        assert_invariants(&world, &format!("extended soak day {day}"), 32);
        let supply = money_supply(&world);
        assert_eq!(supply.conservation_residual_cents, 0);
        if prev_supply_total > 0 {
            let signed_growth_bps = signed_supply_change_bps(prev_supply_total, supply.total_cents);
            let abs_growth_bps = i128::from(signed_growth_bps).abs();
            assert!(
                abs_growth_bps <= i128::from(plan.max_daily_growth_abs_bps),
                "soak day {day}: daily supply growth {signed_growth_bps} bps (signed) exceeds absolute bound {} bps",
                plan.max_daily_growth_abs_bps
            );
            max_daily_growth_abs_bps =
                max_daily_growth_abs_bps.max(i64::try_from(abs_growth_bps).unwrap_or(i64::MAX));
        }
        prev_supply_total = supply.total_cents;
        day_boundaries += 1;
    }
    let counters = world.bot_scheduler_counters();
    assert_eq!(counters.starved, 0, "soak scheduler starvation");
    assert_eq!(counters.fairness_violations, 0, "soak scheduler fairness");
    assert_eq!(counters.late_skips, 0, "soak scheduler late skips");
    assert!(counters.max_fairness_gap_ticks <= 20);
    assert!(counters.total_actions > 0, "soak made no bot actions");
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
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let uncompressed_bytes = serde_json::to_vec(&snapshot).expect("snapshot json").len();
    assert!(
        uncompressed_bytes < 64 * 1024 * 1024,
        "soak snapshot {uncompressed_bytes} bytes exceeds bounded history budget"
    );
    let elapsed = started.elapsed();
    let elapsed_ms = elapsed.as_millis();
    assert!(
        elapsed_ms <= plan.budget_ms,
        "extended soak {days}d took {elapsed_ms} ms, exceeding budget {} ms",
        plan.budget_ms
    );
    println!(
        "{}",
        serde_json::json!({
            "scenario": "extended_soak",
            "days": plan.days,
            "ticks": plan.ticks,
            "day_boundaries": day_boundaries,
            "elapsed_ms": elapsed_ms,
            "budget_ms": plan.budget_ms,
            "snapshot_uncompressed_bytes": uncompressed_bytes,
            "max_daily_supply_growth_abs_bps": max_daily_growth_abs_bps,
            "supply_total_cents": prev_supply_total,
            "bot_actions": counters.total_actions,
            "max_fairness_gap_ticks": counters.max_fairness_gap_ticks,
        })
    );
    elapsed_ms
}

#[test]
fn soak_plan_is_bounded_and_budget_assertion_rejects_overruns() {
    let smoke = soak_plan(1, true);
    assert_eq!(smoke.ticks, DAY_TICKS);
    assert_eq!(smoke.budget_ms, 45_000);
    let release_14 = soak_plan(14, true);
    assert_eq!(release_14.ticks, 14 * DAY_TICKS);
    assert_eq!(release_14.budget_ms, 630_000);
    let manual_30 = soak_plan(30, true);
    assert_eq!(manual_30.ticks, 30 * DAY_TICKS);
    assert_eq!(manual_30.budget_ms, 1_350_000);
    // Debug budgets keep 8x headroom over release ceilings.
    assert_eq!(soak_plan(14, false).budget_ms, 8 * release_14.budget_ms);
    assert!(std::panic::catch_unwind(|| soak_plan(0, true)).is_err());
    assert!(std::panic::catch_unwind(|| soak_plan(31, true)).is_err());
}

#[test]
fn signed_supply_change_bps_preserves_negative_contractions() {
    assert_eq!(signed_supply_change_bps(0, 1_000), 0);
    assert_eq!(signed_supply_change_bps(1_000, 1_000), 0);
    assert_eq!(signed_supply_change_bps(1_000, 1_100), 1_000);
    assert_eq!(signed_supply_change_bps(1_000, 900), -1_000);
    assert_eq!(signed_supply_change_bps(1_000, 999), -10);
    // Extreme contraction clamps i128 delta to i64::MIN before mul_div_sat and
    // stays negative (previously saturating_sub clamped contraction to 0).
    assert!(signed_supply_change_bps(i64::MAX, i64::MIN) < 0);
}

#[test]
fn soak_extended_one_day_smoke_holds_invariants_and_budget() {
    // Small 8-agent bands keep the non-ignored CI smoke test fast while
    // exercising the exact day-boundary assertions and runtime budget check.
    let bands = small_bands()
        .into_keys()
        .map(|archetype| (archetype, 1_u32))
        .collect();
    let elapsed_ms = run_extended_soak(1, 730, bands, cfg!(not(debug_assertions)));
    assert!(elapsed_ms <= soak_plan(1, cfg!(not(debug_assertions))).budget_ms);
}

#[test]
#[ignore = "nightly release 14-day deterministic soak; run with --release -- --ignored --nocapture --test-threads=1"]
fn soak_14_day_release_budget_and_invariants() {
    run_extended_soak(14, 730, small_bands(), cfg!(not(debug_assertions)));
}

#[test]
#[ignore = "manual 30-day deterministic soak; run with --release -- --ignored --nocapture --test-threads=1"]
fn soak_30_day_release_manual_budget_and_invariants() {
    assert_eq!(
        std::env::var("VAULT730_RUN_30D_SOAK").as_deref(),
        Ok("1"),
        "set VAULT730_RUN_30D_SOAK=1 to confirm the manual 30-day soak tier"
    );
    run_extended_soak(30, 730, small_bands(), cfg!(not(debug_assertions)));
}
