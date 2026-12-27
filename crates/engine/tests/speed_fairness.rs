//! Task T48: deterministic speed semantics, deadline preservation and the
//! fair bounded scheduler at staged 1,000-agent scale.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use domain::content::config::GameConfig;
use domain::enums::{ContactId, Difficulty};
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::exchange::ExchangeOfferRequest;
use engine::lots::CreateLiquidationRequest;
use engine::predictions::PredictionMarketStatus;
use engine::quiet::QuietDealRequest;
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const DEADLINE_TICKS: i64 = 5;

fn load_world_with_profile() -> (World, String) {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    let profile = world
        .create_profile("Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}

fn population_world_with(
    seed: u64,
    bands: BTreeMap<String, u32>,
    configure: impl FnOnce(&mut GameConfig),
) -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, mut content) = common::load_catalog_and_content(&data_dir);
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = bands;
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 2_000;
    content.config.simulation.population.max_archived = 4_000;
    configure(&mut content.config);
    let config = content.config.clone();
    engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world")
}

fn small_band_config() -> BTreeMap<String, u32> {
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

#[test]
fn staged_1000_config_rejects_underprovisioned_fair_budget() {
    let mut config = domain::content::config::SimulationConfig::default();
    assert!(config.validate().is_ok(), "default staged config valid");
    config.population.enabled = true;
    assert!(config.validate().is_ok(), "1,000 staged config valid");
    // 10 actions/tick over a 2-tick window cannot serve 1,000 active agents.
    config.scheduler.agent_actions_per_tick = 10;
    config.scheduler.max_actions_per_agent_per_tick = 1;
    config.scheduler.max_actions_per_archetype_per_tick = 10;
    config.scheduler.max_actions_per_venue_per_tick = 10;
    config.scheduler.fairness_window_ticks = 2;
    assert!(
        config.validate().is_err(),
        "underprovisioned scheduler must be rejected when population is enabled"
    );
    // Per-archetype capability must cover the largest band within the window.
    let mut per_arch = domain::content::config::SimulationConfig::default();
    per_arch.population.enabled = true;
    per_arch.scheduler.max_actions_per_archetype_per_tick = 10;
    per_arch.scheduler.fairness_window_ticks = 20;
    per_arch.scheduler.agent_actions_per_tick = 500;
    assert!(
        per_arch.validate().is_err(),
        "archetype cap * window must cover the largest band"
    );
    // Offline catch-up remains x1-only.
    let (_, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut game = content.config.clone();
    game.clock.offline_catchup_speed = 2;
    assert!(game.validate().is_err(), "offline_catchup_speed must be 1");
    // Bounded catch-up batch config.
    let mut huge_batch = domain::content::config::SimulationConfig::default();
    huge_batch.scheduler.max_catchup_ticks_per_batch = 20_000;
    assert!(huge_batch.validate().is_err());
}

#[test]
fn speed_semantics_replay_epoch_and_continuous_speed_change() {
    let (mut world, profile) = load_world_with_profile();
    let semantics = world.speed_semantics();
    assert_eq!(semantics.scheduler_action_budget_bps(1), 10_000);
    assert!(semantics.scheduler_action_budget_bps(1000) < 10_000);
    assert!(semantics.scaled_scheduler_budget(500, 1000) < 500);
    let key_x1 = world.speed_replay_key();
    assert_eq!(key_x1, world.speed_replay_key());
    assert_eq!(key_x1.len(), 16);

    let start = world.select_session(&profile, false, T0).expect("session");
    let session_id = start.session.id.clone();
    world.advance_online_to(T0 + 6 * TICK);
    let speed = world.world_time_ms;
    assert!(speed > T0);
    let skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .take(6)
        .collect();
    assert!(!skus.is_empty());
    let before: Vec<_> = skus
        .iter()
        .map(|sku| world.derived_market_state(sku).expect("derived"))
        .collect();
    let phase_before = world.effective_dynamics_phase_ms();
    let epoch_before = world.speed_epoch;
    let key_before = world.speed_replay_key();
    world
        .set_speed(&session_id, 1000, T0 + 6 * TICK)
        .expect("set speed");
    assert_eq!(world.speed_epoch, epoch_before + 1);
    assert_ne!(world.speed_replay_key(), key_before);
    assert_eq!(world.effective_dynamics_phase_ms(), phase_before);
    for (sku, previous) in skus.iter().zip(&before) {
        let after = world.derived_market_state(sku).expect("derived after");
        assert_eq!(after.reference_cents, previous.reference_cents);
        assert_eq!(after.fvm_cents, previous.fvm_cents);
        assert_eq!(after.mid_offset_bps, previous.mid_offset_bps);
        assert!(after.volatility_bps >= previous.volatility_bps);
        assert!(after.speed_multiplier_bps <= 35_000);
    }
    // Speed change with no elapsed game time must not jump the world clock.
    assert_eq!(world.world_time_ms, speed);
}

#[test]
fn scheduler_1000_agents_bounded_fair_and_venue_connected() {
    let bands = domain::content::config::default_population_bands();
    assert_eq!(bands.values().sum::<u32>(), 1_000);
    let mut world = population_world_with(730, bands, |config| {
        config.simulation.scheduler.agent_actions_per_tick = 100;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 60;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 80;
        config.simulation.scheduler.fairness_window_ticks = 20;
    });
    assert_eq!(world.generated_active_agent_count(), 1_000);
    assert!(world.bots.active_count() >= 1_000);
    let active_count = world.bot_scheduler_active_count();
    assert!(active_count >= 1_000);
    world.ensure_prediction_markets(T0);
    let prediction_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .map(|market| market.id.clone())
        .expect("open prediction market");
    if let Some(market) = world.predictions.markets.get_mut(&prediction_id) {
        market.close_at_ms = T0 + 5 * TICK;
        market.resolve_at_ms = T0 + 6 * TICK;
        market.params.window_end_ms = Some(T0 + 6 * TICK);
    }
    let start = Instant::now();
    let mut per_agent_turns: BTreeMap<String, u64> = BTreeMap::new();
    let mut venue_actions: BTreeSet<String> = BTreeSet::new();
    let mut archetype_actions: BTreeSet<String> = BTreeSet::new();
    let mut deadline_stages: BTreeSet<String> = BTreeSet::new();
    let mut max_agents_visited = 0u32;
    for tick in 0..24_u64 {
        world.advance_ticks(1);
        let stats = world.bot_scheduler_last_tick_stats().clone();
        assert!(stats.total_actions <= 100, "total cap violated");
        assert!(stats.total_actions <= stats.effective_actions_per_tick);
        assert!(
            stats.agent_actions.values().all(|count| *count <= 1),
            "per-agent cap violated"
        );
        assert!(
            stats.archetype_actions.values().all(|count| *count <= 60),
            "per-archetype cap violated"
        );
        assert!(
            stats.venue_actions.values().all(|count| *count <= 80),
            "per-venue cap violated"
        );
        assert!(stats.order_book_skus_visited <= 48);
        assert!(stats.opportunity_entries_scanned <= 1_792);
        assert!(stats.quiet_inventory_items_visited <= 256);
        assert_eq!(stats.scheduler_budget_bps, 10_000);
        assert_eq!(stats.effective_actions_per_tick, 100);
        assert_eq!(
            stats.active_agents_scanned, 0,
            "no per-tick full agent scan"
        );
        assert_eq!(stats.scheduler_index_rebuilds, 0);
        assert_eq!(stats.scheduler_active_agents as usize, active_count);
        max_agents_visited = max_agents_visited.max(stats.scheduler_agents_visited);
        assert!(
            stats.scheduler_agents_visited <= 2 * 100 + 16,
            "scheduler agent touches must scale with action budget, got {}",
            stats.scheduler_agents_visited
        );
        let prediction_status = world
            .predictions
            .markets
            .get(&prediction_id)
            .map(|market| market.status)
            .expect("prediction market retained");
        match tick {
            3 => assert_eq!(
                prediction_status,
                PredictionMarketStatus::Open,
                "prediction closed before tick 5 deadline"
            ),
            4 => assert_eq!(
                prediction_status,
                PredictionMarketStatus::Closed,
                "prediction must close at exact tick 5 under saturated 1k budget"
            ),
            5 => assert!(
                prediction_status != PredictionMarketStatus::Open
                    && prediction_status != PredictionMarketStatus::Closed,
                "prediction must resolve at exact tick 6 under saturated 1k budget: {prediction_status:?}"
            ),
            _ => {}
        }
        if tick >= 12 {
            assert_eq!(
                stats.fairness_window_violations, 0,
                "fairness window violated at tick {tick}: {stats:?}"
            );
        }
        for (firm, count) in &stats.agent_actions {
            *per_agent_turns.entry(firm.clone()).or_insert(0) += u64::from(*count);
        }
        venue_actions.extend(stats.venue_actions.keys().cloned());
        archetype_actions.extend(stats.archetype_actions.keys().cloned());
        let deadline = world.deadline_last_tick_stats();
        assert_eq!(deadline.stages.len(), 13);
        assert_eq!(deadline.late_skips, 0);
        assert_eq!(deadline.missed_stage_ticks, 0);
        deadline_stages.extend(deadline.stages.iter().cloned());
        let active: Vec<String> = world
            .bots
            .bots
            .values()
            .filter(|bot| {
                bot.is_active()
                    && !world.firm_actor_is_inactive(&bot.actor_id)
                    && !world.leagues.bankrupt_firms.contains(&bot.id)
            })
            .map(|bot| bot.id.clone())
            .collect();
        for firm in active {
            if let Some(last) = world.bot_scheduler_last_turn_tick(&firm) {
                assert!(
                    tick.saturating_sub(last) <= 20,
                    "agent {firm} starved: last {last} now {tick}"
                );
            } else {
                assert!(
                    tick < 20,
                    "active agent {firm} never served inside the fairness window"
                );
            }
        }
    }
    let elapsed = start.elapsed();
    eprintln!(
        "1000-agent 24-tick scheduler run took {elapsed:?}; max agent slots visited/tick={max_agents_visited}"
    );
    let active_ids: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| {
            bot.is_active()
                && !world.firm_actor_is_inactive(&bot.actor_id)
                && !world.leagues.bankrupt_firms.contains(&bot.id)
        })
        .map(|bot| bot.id.clone())
        .collect();
    assert!(active_ids.len() >= 1_000);
    for id in &active_ids {
        assert!(
            per_agent_turns.get(id).copied().unwrap_or(0) > 0,
            "active agent {id} never received a scheduler turn"
        );
    }
    let min_turns = active_ids
        .iter()
        .map(|id| per_agent_turns.get(id).copied().unwrap_or(0))
        .min()
        .unwrap_or(0);
    let max_turns = active_ids
        .iter()
        .map(|id| per_agent_turns.get(id).copied().unwrap_or(0))
        .max()
        .unwrap_or(0);
    assert!(
        max_turns.saturating_sub(min_turns) <= 2,
        "unfair action share: min {min_turns} max {max_turns}"
    );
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
            archetype_actions.contains(archetype),
            "archetype {archetype} made no progress: {archetype_actions:?}"
        );
    }
    for venue in [
        "market",
        "vault",
        "exchange",
        "otc",
        "quiet",
        "wanted",
        "lots",
        "predictions",
        "circle",
        "craft",
        "armory",
    ] {
        assert!(
            venue_actions.contains(venue),
            "venue {venue} made no progress: {venue_actions:?}"
        );
    }
    let counters = world.bot_scheduler_counters();
    assert!(counters.total_actions > 2_000);
    assert_eq!(counters.fairness_violations, 0);
    assert_eq!(counters.late_skips, 0);
    assert!(counters.max_fairness_gap_ticks <= 20);
    let deadline_metrics = world.deadline_metrics();
    assert_eq!(deadline_metrics.ticks, 24);
    assert_eq!(deadline_metrics.stage_runs, 24 * 13);
    assert_eq!(deadline_metrics.missed_stage_ticks, 0);
    assert_eq!(deadline_metrics.late_skips, 0);
    assert_eq!(deadline_stages.len(), 13);
    let limit_ms = if cfg!(debug_assertions) {
        60_000
    } else {
        8_000
    };
    assert!(
        elapsed.as_millis() < limit_ms,
        "1,000-agent scheduler run too slow: {elapsed:?} >= {limit_ms} ms"
    );
}

#[test]
fn scheduler_2000_agents_touched_work_is_budget_bounded() {
    let mut bands = domain::content::config::default_population_bands();
    for count in bands.values_mut() {
        *count = count.saturating_mul(2);
    }
    assert_eq!(bands.values().sum::<u32>(), 2_000);
    let mut world = population_world_with(731, bands, |config| {
        config.simulation.population.max_active = 4_000;
        config.simulation.scheduler.agent_actions_per_tick = 100;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 60;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 80;
        config.simulation.scheduler.fairness_window_ticks = 20;
    });
    assert_eq!(world.generated_active_agent_count(), 2_000);
    let active_count = world.bot_scheduler_active_count();
    assert!(active_count >= 2_000);
    assert_eq!(world.bots.active_count(), active_count);
    let mut max_visited = 0u32;
    for _ in 0..3 {
        world.advance_ticks(1);
        let stats = world.bot_scheduler_last_tick_stats().clone();
        assert_eq!(stats.scheduler_active_agents as usize, active_count);
        assert_eq!(
            stats.active_agents_scanned, 0,
            "2k agents must not trigger per-tick full scan"
        );
        assert_eq!(stats.scheduler_index_rebuilds, 0);
        assert!(stats.total_actions <= 100);
        assert!(stats.scheduler_agents_visited <= 2 * 100 + 16);
        max_visited = max_visited.max(stats.scheduler_agents_visited);
    }
    let counters = world.bot_scheduler_counters();
    assert_eq!(counters.agent_index_rebuilds, 0);
    assert!(counters.agent_slots_visited <= u64::from(max_visited) * 3);
    eprintln!("2000-agent max agent slots visited/tick={max_visited}");
}

fn cap_saturated_bands(factor: u32) -> BTreeMap<String, u32> {
    [
        ("market_maker", 485 * factor),
        ("flipper", 485 * factor),
        ("sniper", 5 * factor),
        ("collector_fund", 5 * factor),
        ("whale", 5 * factor),
        ("casual_cohort", 5 * factor),
        ("unboxer_alchemist", 5 * factor),
        ("analyst", 5 * factor),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect()
}

fn run_cap_saturated(factor: u32, seed: u64) -> u32 {
    let max_arch = 25 * factor;
    let bands = cap_saturated_bands(factor);
    assert_eq!(bands.values().sum::<u32>(), 1_000 * factor);
    let mut world = population_world_with(seed, bands, |config| {
        config.simulation.population.max_active = 2_000 * factor;
        config.simulation.scheduler.agent_actions_per_tick = 100;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = max_arch;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 100;
        config.simulation.scheduler.fairness_window_ticks = 20;
    });
    let active_count = world.bot_scheduler_active_count();
    assert!(active_count >= usize::try_from(1_000 * factor).unwrap_or(1_000));
    let mut twin = world.clone();
    let mut max_visited = 0u32;
    let mut archetypes_seen: BTreeSet<String> = BTreeSet::new();
    for tick in 0..4 {
        world.advance_ticks(1);
        twin.advance_ticks(1);
        let stats = world.bot_scheduler_last_tick_stats().clone();
        assert_eq!(stats.active_agents_scanned, 0);
        assert_eq!(stats.scheduler_index_rebuilds, 0);
        assert!(stats.total_actions <= 100);
        assert!(
            stats.agent_actions.values().all(|count| *count <= 1),
            "per-agent cap violated at tick {tick}"
        );
        assert!(
            stats
                .archetype_actions
                .values()
                .all(|count| *count <= max_arch),
            "per-archetype cap violated at tick {tick}: {:?}",
            stats.archetype_actions
        );
        assert!(stats.venue_actions.values().all(|count| *count <= 100));
        assert!(
            stats.scheduler_agents_visited <= 2 * 100 + 64,
            "cap-saturated visited work too high: {} at {} active",
            stats.scheduler_agents_visited,
            active_count
        );
        assert!(
            usize::try_from(stats.scheduler_agents_visited).unwrap_or(usize::MAX)
                < active_count / 4,
            "cap-saturated selection walked too many active slots: {} / {}",
            stats.scheduler_agents_visited,
            active_count
        );
        max_visited = max_visited.max(stats.scheduler_agents_visited);
        archetypes_seen.extend(stats.archetype_actions.keys().cloned());
    }
    assert_eq!(
        world.to_snapshot_value().expect("cap saturated world"),
        twin.to_snapshot_value().expect("cap saturated twin"),
        "cap-saturated scheduling must stay deterministic"
    );
    assert_eq!(archetypes_seen.len(), 8, "all archetypes still progress");
    let total_actions = world.bot_scheduler_counters().total_actions;
    assert!(
        total_actions < u64::try_from(active_count).unwrap_or(u64::MAX),
        "cap-saturated run should not exhaust all active agents"
    );
    eprintln!(
        "{factor}000-agent cap-saturated max agent slots visited/tick={max_visited} active={active_count}"
    );
    max_visited
}

#[test]
fn scheduler_cap_saturated_1000_and_2000_visited_work_is_bounded() {
    let visited_1k = run_cap_saturated(1, 746);
    let visited_2k = run_cap_saturated(2, 747);
    assert!(visited_1k <= 2 * 100 + 64);
    assert!(visited_2k <= 2 * 100 + 64);
    assert!(
        visited_2k.saturating_sub(visited_1k) <= 64,
        "visited work must not scale with active population: 1k={visited_1k} 2k={visited_2k}"
    );
}

#[test]
fn scheduler_lifecycle_birth_and_retirement_preserve_fairness_counters() {
    let configure = |config: &mut GameConfig| {
        config.simulation.scheduler.agent_actions_per_tick = 20;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 20;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 20;
        config.simulation.scheduler.fairness_window_ticks = 4;
    };
    let mut world = population_world_with(745, small_band_config(), configure);
    let mut twin = world.clone();
    for _ in 0..10 {
        world.advance_ticks(1);
        twin.advance_ticks(1);
    }
    assert_eq!(world.bot_scheduler_counters().fairness_violations, 0);
    let baseline_active = world.bot_scheduler_active_count();
    assert_eq!(baseline_active, world.bots.active_count());
    assert!(baseline_active >= 50);
    let now = world.world_time_ms;
    let born = world
        .birth_agent("flipper", now)
        .expect("birth after ramp-up");
    let born_twin = twin.birth_agent("flipper", now).expect("twin birth");
    assert_eq!(born, born_twin);
    let retired = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id.starts_with("firm_")
                && bot.archetype == "flipper"
                && bot.id != born
        })
        .map(|bot| bot.id.clone())
        .expect("retirable flipper");
    let retired_last = world.bot_scheduler_last_turn_tick(&retired);
    assert!(world.retire_agent(&retired, now));
    assert!(twin.retire_agent(&retired, now));
    assert_eq!(world.bot_scheduler_active_count(), baseline_active);
    assert_eq!(retired_last, world.bot_scheduler_last_turn_tick(&retired));
    for _ in 0..12 {
        world.advance_ticks(1);
        twin.advance_ticks(1);
        let stats = world.bot_scheduler_last_tick_stats().clone();
        assert_eq!(
            stats.fairness_window_violations, 0,
            "lifecycle birth/retire must not create false fairness violations: {stats:?}"
        );
        assert_eq!(stats.active_agents_scanned, 0);
        let counters = world.bot_scheduler_counters();
        assert_eq!(counters.fairness_violations, 0);
        assert!(counters.max_fairness_gap_ticks <= 4);
    }
    assert!(
        world.bot_scheduler_last_turn_tick(&born).is_some(),
        "newly born agent must receive a fair turn inside the window"
    );
    assert_eq!(
        world.to_snapshot_value().expect("world"),
        twin.to_snapshot_value().expect("twin")
    );
    assert_eq!(world.bot_scheduler_active_count(), baseline_active);
}

#[test]
fn catchup_step_respects_max_catchup_ticks_per_batch() {
    let (mut world, profile) = load_world_with_profile();
    world.rules.simulation.scheduler.max_catchup_ticks_per_batch = 4;
    let target = T0 + 20 * TICK;
    let (start, _) = world
        .select_session_deferred(&profile, false, target)
        .expect("deferred session");
    assert!(start.session.catching_up);
    let step = world.advance_catchup_step(100);
    assert!(
        step.processed_ticks <= 4,
        "catch-up batch exceeded configured max_catchup_ticks_per_batch: {}",
        step.processed_ticks
    );
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct DeadlineObservation {
    wanted: String,
    exchange: String,
    quiet: String,
    lot: String,
    prediction: String,
    promo_active: bool,
    boom_active: bool,
    boom_ended_at: Option<i64>,
    margin_deadline: Option<i64>,
    margin_call_at: Option<i64>,
    liquidation_at: Option<i64>,
    loan_present: bool,
    accrued_interest: i64,
    last_accrual_ms: Option<i64>,
}

struct DeadlineFixture {
    world: World,
    profile: String,
    wanted_id: String,
    exchange_id: String,
    quiet_id: String,
    lot_id: String,
    prediction_id: String,
    promo_id: String,
    boom_id: String,
}

fn crash_fvm(world: &mut World, sku: &str, factor_bps: i64) {
    if let Some(state) = world.market.skus.get_mut(sku) {
        let new_ref =
            engine::valuation::mul_div_sat(state.reference_price_cents, factor_bps, 10_000).max(1);
        state.reference_price_cents = new_ref;
        state.reference_anchor_cents = new_ref;
        let new_fvm = engine::valuation::mul_div_sat(state.fvm_cents, factor_bps, 10_000).max(1);
        state.fvm_cents = new_fvm;
        state.fvm_tick_start_cents = new_fvm;
    }
}

fn deadline_fixture(seed: u64) -> DeadlineFixture {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut config = content.config.clone();
    config.clock.offline_catchup_speed = 1;
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world.rules.simulation.scheduler.max_catchup_ticks_per_batch = 64;
    let profile = world
        .create_profile("Deadline Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.bots.initialized = true;
    world.bots.bots.clear();
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.vault_cents = 50_000_000;
        p.balances.market_cents = 50_000_000;
        let cipher = p
            .contacts
            .get_mut(&ContactId::CipherNowak)
            .expect("cipher contact");
        cipher.unlocked = true;
        cipher.level = 1;
    }
    let deadline_ms = T0 + DEADLINE_TICKS * TICK;
    world.rules.offer_expiry_ms = u64::try_from(deadline_ms - T0).expect("expiry");

    let stack_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| {
            meta.stackable
                && world.is_sku_tradable(sku)
                && world.vault.promos.iter().all(|promo| promo.sku != **sku)
        })
        .map(|(sku, _)| sku.clone())
        .take(4)
        .collect();
    assert!(stack_skus.len() >= 4);
    let wanted_sku = stack_skus[0].clone();
    let exchange_sku = stack_skus[1].clone();
    let credit_stack_sku = stack_skus[2].clone();
    let promo_sku = stack_skus[3].clone();

    let wanted = world
        .create_wanted_ad(
            &profile,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(wanted_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(deadline_ms - T0),
                title: "Deadline wanted ad".to_string(),
            },
            T0,
        )
        .expect("wanted ad");

    let _ = world
        .mint_stack(&profile, &exchange_sku, 4, 4_000, "test", None, None)
        .expect("exchange stack");
    let desk_stack = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == "vault_trade_desk" && stack.qty > 0 && !stack.is_collateral()
        })
        .map(|stack| stack.sku.clone())
        .expect("desk stack");
    let exchange = world
        .create_incoming_exchange_offer(
            &profile,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                give_stacks: vec![StackLine {
                    sku: exchange_sku.clone(),
                    qty: 1,
                }],
                receive_stacks: vec![StackLine {
                    sku: desk_stack,
                    qty: 1,
                }],
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("exchange offer");

    let quiet = world
        .create_incoming_quiet_offer(
            &profile,
            &QuietDealRequest {
                counterparty_id: Some("qc_1".to_string()),
                profile_topup_cents: 10,
                message: Some("deadline quiet deal".to_string()),
                ..QuietDealRequest::default()
            },
            T0,
        )
        .expect("quiet deal");

    let unique_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| {
            !meta.stackable && meta.seed_price_cents >= 2_000 && world.is_sku_tradable(sku)
        })
        .map(|(sku, _)| sku.clone())
        .take(2)
        .collect();
    assert!(unique_skus.len() >= 2);
    let lot_instance = world
        .mint_instance(
            &profile,
            &unique_skus[1],
            100_000,
            None,
            None,
            4_000,
            "test",
            None,
            None,
        )
        .expect("lot instance");
    let lot = world
        .create_liquidation_lot(
            &profile,
            &CreateLiquidationRequest {
                title: "Deadline lot".to_string(),
                description: "Deadline test lot".to_string(),
                instances: vec![lot_instance],
                start_price_cents: 100,
                buy_now_cents: Some(4_000),
                duration_ms: 86_400_000,
                source: "liquidation:deadline".to_string(),
                ..Default::default()
            },
            T0,
        )
        .expect("liquidation lot");
    if let Some(stored) = world.lots.lots.get_mut(&lot.id) {
        stored.end_at_ms = deadline_ms;
    }

    let promo = world
        .create_vault_promo(&promo_sku, "deadline_test", 1_000, 10, T0, deadline_ms)
        .expect("promo");

    world.world_events.active_booms.clear();
    world.world_events.boom_history.clear();
    let boom_event = world
        .trigger_boom_template("boom_capsule_container", "deadline_test", T0)
        .expect("boom");
    let boom_id = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.event_id == boom_event.id)
        .map(|boom| boom.id.clone())
        .expect("boom runtime");
    if let Some(stored) = world
        .world_events
        .active_booms
        .iter_mut()
        .find(|boom| boom.id == boom_id)
    {
        stored.ends_at_ms = deadline_ms;
    }

    world.ensure_prediction_markets(T0);
    let prediction_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .map(|market| market.id.clone())
        .expect("prediction market");
    if let Some(market) = world.predictions.markets.get_mut(&prediction_id) {
        market.close_at_ms = deadline_ms;
        market.resolve_at_ms = deadline_ms + TICK;
        market.params.window_end_ms = Some(deadline_ms + TICK);
    }

    // Credit interest/loan + margin grace deadline at T0 + 5 ticks.
    world.rules.credit.grace_period_ms = u64::try_from(4 * TICK).expect("grace");
    let credit_instance = world
        .mint_instance(
            &profile,
            &unique_skus[0],
            100_000,
            None,
            None,
            10_000,
            "test",
            None,
            None,
        )
        .expect("credit instance");
    let _ = world
        .mint_stack(&profile, &credit_stack_sku, 10, 20_000, "test", None, None)
        .expect("credit stack");
    world
        .add_credit_collateral(
            &profile,
            &CreditCollateralRequest {
                instance_ids: vec![credit_instance],
                stacks: vec![StackLine {
                    sku: credit_stack_sku.clone(),
                    qty: 10,
                }],
            },
            T0,
        )
        .expect("collateral");
    let summary = world.credit_summary(&profile);
    let principal = summary.credit_limit_cents / 2;
    world
        .borrow_credit(
            &profile,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    world.market.ensure_state(&unique_skus[0]).expect("state");
    world.market.ensure_state(&credit_stack_sku).expect("state");
    let coll = world.credit_account_collateral_values(&profile).0;
    let factor =
        engine::valuation::mul_div_sat(principal * 10_000 / 7_000, 10_000, coll).clamp(1, 9_999);
    crash_fvm(&mut world, &unique_skus[0], factor);
    crash_fvm(&mut world, &credit_stack_sku, factor);

    DeadlineFixture {
        world,
        profile,
        wanted_id: wanted.id,
        exchange_id: exchange.id,
        quiet_id: quiet.id,
        lot_id: lot.id,
        prediction_id,
        promo_id: promo.id,
        boom_id,
    }
}

fn observe_deadlines(fixture: &DeadlineFixture) -> DeadlineObservation {
    let world = &fixture.world;
    let now = world.world_time_ms;
    let wanted = world
        .wanted
        .ads
        .get(&fixture.wanted_id)
        .map(|ad| format!("{:?}", ad.status))
        .unwrap_or_default();
    let exchange = world
        .exchange
        .offers
        .get(&fixture.exchange_id)
        .map(|offer| format!("{:?}", offer.status))
        .unwrap_or_default();
    let quiet = world
        .quiet
        .deals
        .get(&fixture.quiet_id)
        .map(|deal| format!("{:?}", deal.status))
        .unwrap_or_default();
    let lot = world
        .lots
        .lots
        .get(&fixture.lot_id)
        .map(|lot| format!("{:?}", lot.status))
        .unwrap_or_default();
    let prediction = world
        .predictions
        .markets
        .get(&fixture.prediction_id)
        .map(|market| format!("{:?}", market.status))
        .unwrap_or_default();
    let promo_active = world
        .vault
        .promos
        .iter()
        .find(|promo| promo.id == fixture.promo_id)
        .is_some_and(|promo| promo.is_active(now));
    let boom_active = world
        .world_events
        .active_booms
        .iter()
        .any(|boom| boom.id == fixture.boom_id && boom.is_active_at(now));
    let boom_ended_at = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.id == fixture.boom_id)
        .map(|record| record.ended_at_ms);
    let loan = world.credit_summary(&fixture.profile).loan;
    let history = world.credit_history(&fixture.profile);
    let margin_call_at = history
        .iter()
        .find(|entry| entry.kind == "margin_call")
        .map(|entry| entry.at_ms);
    let liquidation_at = history
        .iter()
        .find(|entry| entry.kind == "liquidation")
        .map(|entry| entry.at_ms);
    DeadlineObservation {
        wanted,
        exchange,
        quiet,
        lot,
        prediction,
        promo_active,
        boom_active,
        boom_ended_at,
        margin_deadline: loan.as_ref().and_then(|loan| loan.margin_deadline_ms),
        margin_call_at,
        liquidation_at,
        loan_present: loan.is_some(),
        accrued_interest: loan.as_ref().map_or(0, |loan| loan.accrued_interest_cents),
        last_accrual_ms: world
            .credit
            .accounts
            .get(&fixture.profile)
            .and_then(|account| account.loan.as_ref())
            .map(|loan| loan.last_accrual_ms),
    }
}

fn assert_deadline_timeline(
    observations: &[DeadlineObservation],
    label: &str,
) -> Vec<DeadlineObservation> {
    let deadline_ms = T0 + DEADLINE_TICKS * TICK;
    // Tick 4 (index 3): every timed artifact is still open/active.
    let tick4 = &observations[3];
    assert_eq!(tick4.wanted, "Open", "{label} wanted early");
    assert_eq!(tick4.exchange, "Pending", "{label} exchange early");
    assert!(tick4.quiet == "PendingProfile" || tick4.quiet == "PendingPartner");
    assert_eq!(tick4.lot, "Live", "{label} lot early");
    assert_eq!(tick4.prediction, "Open", "{label} prediction early");
    assert!(tick4.promo_active, "{label} promo early");
    assert!(tick4.boom_active, "{label} boom early");
    assert!(tick4.loan_present, "{label} loan liquidated early");
    assert!(tick4.margin_call_at.is_some());
    assert_eq!(
        tick4.last_accrual_ms,
        Some(T0 + 4 * TICK),
        "{label} credit interest deadline"
    );
    assert!(tick4.accrued_interest >= 0);
    assert!(tick4.liquidation_at.is_none());
    // Tick 5 (index 4): exact deadline fires on every venue/finance pipeline.
    let tick5 = &observations[4];
    assert_eq!(tick5.wanted, "Expired", "{label} wanted deadline");
    assert_eq!(tick5.exchange, "Expired", "{label} exchange deadline");
    assert_eq!(tick5.quiet, "Expired", "{label} quiet deadline");
    assert_eq!(tick5.lot, "Unsold", "{label} lot deadline");
    assert_eq!(tick5.prediction, "Closed", "{label} prediction close");
    assert!(!tick5.promo_active, "{label} promo deadline");
    assert!(!tick5.boom_active, "{label} boom end");
    assert_eq!(tick5.boom_ended_at, Some(deadline_ms));
    assert_eq!(tick5.liquidation_at, Some(deadline_ms));
    assert!(!tick5.loan_present, "{label} margin deadline liquidated");
    // Tick 6: prediction resolves on its own exact deadline.
    let tick6 = &observations[5];
    assert!(
        tick6.prediction != "Open" && tick6.prediction != "Closed",
        "{label} prediction resolve: {}",
        tick6.prediction
    );
    observations.to_vec()
}

fn run_timed_deadline_case(mode: &str) -> Vec<DeadlineObservation> {
    let mut fixture = deadline_fixture(730);
    let mut observations = Vec::new();
    match mode {
        "x1" => {
            fixture.world.speed = 1;
            for _ in 0..6 {
                fixture.world.advance_ticks(1);
                observations.push(observe_deadlines(&fixture));
            }
        }
        "x1000" => {
            fixture.world.speed = 1000;
            for _ in 0..6 {
                fixture.world.advance_ticks(1);
                observations.push(observe_deadlines(&fixture));
            }
        }
        "catchup" => {
            let target = T0 + 6 * TICK;
            let profile = fixture.profile.clone();
            let (start, _) = fixture
                .world
                .select_session_deferred(&profile, false, target)
                .expect("deferred");
            assert!(start.session.catching_up);
            for _ in 0..6 {
                let step = fixture.world.advance_catchup_step(1);
                observations.push(observe_deadlines(&fixture));
                assert_eq!(
                    usize::try_from(step.processed_ticks).unwrap_or(0),
                    observations.len()
                );
            }
        }
        other => panic!("unknown mode {other}"),
    }
    observations
}

#[test]
fn deadlines_fire_at_exact_times_across_x1_x1000_and_catchup() {
    let x1 = assert_deadline_timeline(&run_timed_deadline_case("x1"), "x1");
    let x1000 = assert_deadline_timeline(&run_timed_deadline_case("x1000"), "x1000");
    let catchup = assert_deadline_timeline(&run_timed_deadline_case("catchup"), "catchup");
    assert_eq!(x1, x1000);
    assert_eq!(x1, catchup);
}

#[test]
fn duplicate_deadline_stage_skips_hook_and_records_late_skip() {
    let (mut world, _profile) = load_world_with_profile();
    let tick_index = world.current_tick();
    engine::sim::run_one_tick(&mut world, tick_index);
    assert_eq!(world.deadline_metrics().ticks, 1);
    assert_eq!(world.deadline_metrics().stage_runs, 13);
    assert_eq!(world.deadline_metrics().late_skips, 0);
    engine::sim::run_one_tick(&mut world, tick_index);
    assert_eq!(world.deadline_metrics().ticks, 1);
    assert_eq!(world.deadline_metrics().stage_runs, 13);
    assert_eq!(world.deadline_metrics().late_skips, 13);
    if tick_index > 0 {
        engine::sim::run_one_tick(&mut world, tick_index - 1);
        assert_eq!(world.deadline_metrics().stage_runs, 13);
        assert_eq!(world.deadline_metrics().late_skips, 26);
    }
}

#[test]
fn live_x1_and_chunked_catchup_with_deadlines_are_fingerprint_identical() {
    let base = deadline_fixture(730);
    let mut live = deadline_fixture(730);
    let mut caught = base;
    let profile = live.profile.clone();
    let target = T0 + 6 * TICK;
    let _start = live
        .world
        .select_session(&profile, false, T0)
        .expect("session");
    live.world.advance_online_to(target);
    assert!(caught.world.active_session.is_none());
    let _ = caught
        .world
        .select_session_deferred(&profile, false, target)
        .expect("deferred");
    let report = caught
        .world
        .run_full_deferred_catchup(2, target)
        .expect("catchup report");
    assert_eq!(report.ticks, 6);
    for world in [&mut live.world, &mut caught.world] {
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
    let live_snapshot = {
        let _ = live.world.refresh_profile_inventory_fvm(&profile);
        live.world.to_snapshot_value().expect("live snapshot")
    };
    let caught_snapshot = caught.world.to_snapshot_value().expect("caught snapshot");
    if live_snapshot != caught_snapshot {
        let left = live_snapshot.as_object().expect("object");
        let right = caught_snapshot.as_object().expect("object");
        let mut diff = Vec::new();
        for key in left.keys().chain(right.keys()) {
            if !diff.contains(key) && left.get(key) != right.get(key) {
                diff.push(key.clone());
            }
        }
        panic!("live x1 and chunked catch-up snapshot differs at keys: {diff:?}");
    }
    assert_eq!(
        live.world.deadline_metrics(),
        caught.world.deadline_metrics()
    );
    assert_eq!(
        live.world.speed_replay_key(),
        caught.world.speed_replay_key()
    );
}

fn normalize_revision_snapshot(world: &World) -> serde_json::Value {
    let mut value = world.to_snapshot_value().expect("snapshot");
    value["revision"] = serde_json::json!(0);
    if let Some(entries) = value["tape"]["entries"].as_array_mut() {
        for entry in entries {
            entry["revision"] = serde_json::json!(0);
        }
    }
    value
}

#[allow(clippy::similar_names)]
fn sixteen_agent_world_with_profile(
    seed: u64,
    speed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (World, String) {
    let data_dir = common::curated_data_dir();
    let (catalog, mut content) = common::load_catalog_and_content(&data_dir);
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = small_band_config();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 64;
    content.config.simulation.population.max_archived = 64;
    content.config.clock.offline_catchup_speed = 1;
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    let profile = world
        .create_profile("Speed Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.speed = speed;
    (world, profile)
}

#[test]
fn x1000_replay_fingerprint_is_deterministic_and_chunk_invariant() {
    let configure = |config: &mut GameConfig| {
        config.simulation.scheduler.agent_actions_per_tick = 64;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 64;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 64;
        config.simulation.scheduler.fairness_window_ticks = 20;
    };
    let mut continuous = sixteen_agent_world_with_profile(741, 1000, configure).0;
    continuous.advance_ticks(24);
    let mut chunked = sixteen_agent_world_with_profile(741, 1000, configure).0;
    chunked.advance_ticks(5);
    chunked.advance_ticks(7);
    chunked.advance_ticks(12);
    assert_eq!(
        normalize_revision_snapshot(&continuous),
        normalize_revision_snapshot(&chunked),
        "x1000 continuous and chunked replay must produce identical fingerprints"
    );
    assert_eq!(
        continuous.bot_scheduler_counters(),
        chunked.bot_scheduler_counters()
    );
    assert_eq!(continuous.deadline_metrics(), chunked.deadline_metrics());
    assert_eq!(continuous.speed_replay_key().len(), 16);
    let stats = continuous.bot_scheduler_last_tick_stats();
    assert_eq!(stats.scheduler_budget_bps, 3_076);
    assert!(stats.effective_actions_per_tick <= 64);
    assert!(stats.effective_actions_per_tick > 0);
    let deadline = continuous.deadline_last_tick_stats();
    assert_eq!(deadline.stages.len(), 13);
    assert_eq!(deadline.missed_stage_ticks, 0);
}

#[test]
fn offline_catchup_preserves_scheduler_and_deadline_counters() {
    let configure = |config: &mut GameConfig| {
        config.simulation.scheduler.agent_actions_per_tick = 64;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 64;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 64;
        config.simulation.scheduler.fairness_window_ticks = 20;
    };
    let target = T0 + 48 * TICK;
    let (mut live, profile) = sixteen_agent_world_with_profile(742, 1, configure);
    let (mut caught, _) = sixteen_agent_world_with_profile(742, 1, configure);
    live.select_session(&profile, false, T0)
        .expect("live session");
    live.advance_online_to(target);
    let (start, _) = caught
        .select_session_deferred(&profile, false, target)
        .expect("deferred");
    assert_eq!(start.offline.ticks, 48);
    let report = caught
        .run_full_deferred_catchup(7, target)
        .expect("catchup report");
    assert_eq!(report.ticks, 48);
    assert_eq!(
        live.bot_scheduler_counters(),
        caught.bot_scheduler_counters(),
        "catch-up batches must produce identical scheduler distribution"
    );
    assert_eq!(live.deadline_metrics(), caught.deadline_metrics());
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
        live.to_snapshot_value().expect("live"),
        caught.to_snapshot_value().expect("caught"),
        "offline catch-up must equal live x1 including deadlines and scheduler"
    );
    let counters = caught.bot_scheduler_counters();
    assert!(counters.total_actions > 0);
    assert_eq!(counters.fairness_violations, 0);
    let active_ids: Vec<String> = caught
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && !caught.firm_actor_is_inactive(&bot.actor_id))
        .map(|bot| bot.id.clone())
        .collect();
    for id in active_ids {
        assert!(
            caught.bot_scheduler_last_turn_tick(&id).is_some(),
            "active agent {id} starved during catch-up"
        );
    }
}
