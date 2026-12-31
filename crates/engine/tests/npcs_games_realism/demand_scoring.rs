//! NPC game-demand scoring, calendar, cached pool and actor-day cap scenarios.

use std::collections::BTreeSet;

use engine::sim::bots::{
    BotGameDemandMetrics, BotGameDemandState, GAME_DEMAND_ACTOR_DAY_MAX, GameDemandActorDay,
};
use engine::valuation::SkuFundamentalFlow;
use engine::vault::Promo;
use engine::world_events::BoomRuntime;

use super::support::*;

#[test]
fn npc_game_demand_disabled_writes_no_state_and_preserves_legacy_behavior() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_disabled";
    add_agent(
        &mut world,
        "firm_npc_disabled",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    seed_craft_inventory(&mut world, actor);
    assert!(!world.rules.simulation.game_demand.enabled);
    assert_eq!(world.bots.game_demand, BotGameDemandState::default());
    assert_eq!(
        world.bots.game_demand.metrics,
        BotGameDemandMetrics::default()
    );
    assert!(world.bots.game_demand.is_empty());
    assert_eq!(
        world.game_demand_score_bps(actor, "case_open", 10),
        None,
        "disabled demand exposes no scoring/API delta"
    );
    let snapshot = serde_json::to_value(&world).expect("world snapshot json");
    assert!(
        snapshot["bots"].get("game_demand").is_none(),
        "empty demand state must stay omitted from snapshots"
    );
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);

    let mut replay = world.clone();
    run_sim_ticks(&mut world, 96);
    run_sim_ticks(&mut replay, 96);
    assert_eq!(
        serde_json::to_value(&world).expect("world json"),
        serde_json::to_value(&replay).expect("replay json"),
        "disabled demand simulation must replay deterministically"
    );
    assert_eq!(
        world.bots.game_demand,
        BotGameDemandState::default(),
        "disabled demand must not persist budgets/metrics"
    );
    assert!(world.bots.game_demand.metrics.is_empty());
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
}

#[test]
fn npc_game_demand_scores_respond_to_ev_price_regime_and_config_deterministically() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_npc_demand_probe";
    add_agent(
        &mut world,
        "firm_npc_demand_probe",
        actor,
        "whale",
        50_000_000,
        "active",
    );
    configure_enabled_demand(&mut world);
    let baseline = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("enabled demand score");
    assert!(baseline > 0, "baseline score should be positive");
    assert_eq!(
        world.game_demand_score_bps(actor, "case_open", 42),
        Some(baseline),
        "identical inputs must produce identical demand scores"
    );

    world.bots.regime.current = "euphoria".to_string();
    let euphoria = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("euphoria score");
    world.bots.regime.current = "crash".to_string();
    let crash = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("crash score");
    assert!(
        euphoria > crash,
        "regime must move demand deterministically ({euphoria} vs {crash})"
    );
    world.bots.regime.current = "neutral".to_string();

    // Price/EV collapse lowers demand; a tight per-action price cap gates it.
    let baseline_restored = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("restored score");
    let before_metrics = world.bots.game_demand.metrics.clone();
    let drop_skus: BTreeSet<String> = world
        .games_catalog
        .cases()
        .iter()
        .flat_map(|case| case.drop_table.iter().map(|entry| entry.sku.clone()))
        .collect();

    // Supply/fundamentals pressure raises demand attention deterministically.
    for sku in &drop_skus {
        world.fundamentals.skus.insert(
            sku.clone(),
            SkuFundamentalFlow {
                minted_units: 0,
                burned_units: 1_000,
                demand_events: 4,
                notional_cents: 10_000,
            },
        );
    }
    let pressured = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("pressured score");
    assert!(
        pressured > baseline_restored,
        "fundamental pressure must raise demand ({pressured} vs {baseline_restored})"
    );

    // Negative attention bonus (oversupply/minted pressure) lowers demand and
    // remains clamped to the 0..=10_000 score range.
    for sku in &drop_skus {
        world.fundamentals.skus.insert(
            sku.clone(),
            SkuFundamentalFlow {
                minted_units: 1_000_000,
                burned_units: 0,
                demand_events: 4,
                notional_cents: 10_000,
            },
        );
    }
    let pressured_down = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("negative-pressure score");
    assert!(
        pressured_down < baseline_restored,
        "negative attention bonus must lower demand ({pressured_down} vs {baseline_restored})"
    );
    assert!(
        (0..=10_000).contains(&pressured_down),
        "negative pressure score must stay clamped: {pressured_down}"
    );
    world.fundamentals.skus.clear();

    // Active event boom raises demand attention deterministically.
    world.world_events.active_booms.push(BoomRuntime {
        id: "boom_test".to_string(),
        kind: "case_opening_frenzy".to_string(),
        targets: drop_skus.iter().cloned().collect(),
        started_at_ms: world.world_time_ms.saturating_sub(1_000),
        ends_at_ms: world.world_time_ms.saturating_add(1_000_000),
        is_bust: false,
        ..BoomRuntime::default()
    });
    let event_boosted = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("event score");
    assert!(
        event_boosted > baseline_restored,
        "event boom must raise demand ({event_boosted} vs {baseline_restored})"
    );
    world.world_events.active_booms.clear();

    // Active Vault promo raises demand attention deterministically.
    let now_ms = world.world_time_ms;
    for (index, sku) in drop_skus.iter().enumerate() {
        world.vault.promos.push(Promo {
            id: format!("promo_test_{index}"),
            kind: "scheduled".to_string(),
            sku: sku.clone(),
            discount_bps: 2_000,
            qty_limit: 100,
            qty_sold: 0,
            start_at_ms: now_ms.saturating_sub(1_000),
            end_at_ms: now_ms.saturating_add(1_000_000),
            created_at_ms: now_ms,
            campaign_id: None,
            campaign_kind: None,
        });
    }
    let promo_boosted = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("promo score");
    assert!(
        promo_boosted > baseline_restored,
        "promo attention must raise demand ({promo_boosted} vs {baseline_restored})"
    );
    world.vault.promos.clear();

    for sku in &drop_skus {
        world.market.pricebook_references.insert(sku.clone(), 1);
    }
    let collapsed = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("collapsed score");
    assert!(
        collapsed < baseline_restored,
        "lower live EV/price must lower demand ({collapsed} vs {baseline_restored})"
    );
    world
        .rules
        .simulation
        .game_demand
        .max_spend_per_action_cents = 1;
    let price_capped = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("price-capped score");
    assert!(price_capped < baseline_restored);
    assert_eq!(
        world.bots.game_demand.metrics, before_metrics,
        "read-only scoring must not mutate demand metrics"
    );

    world.rules.simulation.game_demand.enabled = false;
    assert_eq!(world.game_demand_score_bps(actor, "case_open", 42), None);
    assert!(world.bots.game_demand.is_empty());
}

#[test]
fn game_demand_calendar_multiplier_uses_tick_boundary_end_time() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_npc_calendar_boundary";
    add_agent(
        &mut world,
        "firm_npc_calendar_boundary",
        actor,
        "casual_cohort",
        50_000_000,
        "active",
    );
    configure_enabled_demand(&mut world);

    let tick_ms = world.rules.tick_ms.max(1);
    let peak_end_ms = T0 + 18 * 3_600_000;
    let peak_tick = u64::try_from(peak_end_ms.div_euclid(tick_ms)).unwrap_or(0) - 1;
    assert_eq!(
        i64::try_from(peak_tick + 1).unwrap_or(0) * tick_ms,
        peak_end_ms,
        "tick_index maps to tick_end = (tick_index + 1) * tick_ms"
    );
    let peak_multiplier = world
        .game_demand_calendar_multiplier_bps(actor, peak_tick)
        .expect("peak calendar multiplier");
    assert_eq!(
        peak_multiplier,
        world.calendar_activity_multiplier_bps(peak_end_ms, Some("casual_cohort"), Some("games")),
        "Games demand hook must evaluate seasonality at tick_end_ms"
    );

    let offpeak_tick = peak_tick - 1;
    let offpeak_end_ms = peak_end_ms - tick_ms;
    let offpeak_multiplier = world
        .game_demand_calendar_multiplier_bps(actor, offpeak_tick)
        .expect("offpeak calendar multiplier");
    assert_eq!(
        offpeak_multiplier,
        world.calendar_activity_multiplier_bps(
            offpeak_end_ms,
            Some("casual_cohort"),
            Some("games")
        )
    );
    assert!(
        peak_multiplier > offpeak_multiplier,
        "18:00 peak bucket must beat 17:55 offpeak bucket"
    );

    let peak_score = world
        .game_demand_score_bps(actor, "case_open", peak_tick)
        .expect("peak score");
    let peak_score_explicit = world
        .game_demand_score_bps_at(actor, "case_open", peak_tick, peak_end_ms)
        .expect("explicit-time score");
    assert_eq!(
        peak_score, peak_score_explicit,
        "public tick hook must use tick_end_ms consistently with explicit game time"
    );
}

#[test]
fn npc_upgrader_demand_uses_cached_bounded_pool_and_deterministic_scores() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_pool_probe";
    add_agent(
        &mut world,
        "firm_pool_probe",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    world
        .mint_stack(actor, "keychain-5_stack", 4, 1_000, "test", None, None)
        .expect("mint stake stack");
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = false;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = true;

    let first_score = world
        .game_demand_score_bps(actor, "upgrader", 100)
        .expect("initial upgrader score");
    for tick in 1..2_000_u64 {
        let score = world
            .game_demand_score_bps(actor, "upgrader", 100 + tick)
            .expect("upgrader score");
        assert!(score > 0, "upgrader score tick {tick}: {score}");
    }
    assert_eq!(
        world
            .game_demand_score_bps(actor, "upgrader", 100)
            .expect("repeated upgrader score"),
        first_score,
        "read-only score queries must be deterministic and side-effect free"
    );
    assert_eq!(
        world.games_catalog.upgrader_demand_pool_builds(),
        0,
        "read-only scoring must not scan/build the full target pool"
    );
    assert_eq!(world.games_catalog.upgrader_demand_catalog_scans(), 0);

    run_sim_ticks(&mut world, 240);
    assert_eq!(
        world.games_catalog.upgrader_demand_pool_builds(),
        1,
        "demand plan must build one shared cached pool"
    );
    let pool_len = world.games_catalog.upgrader_demand_pool_len();
    assert!(pool_len > 0 && pool_len <= 512, "pool_len={pool_len}");
    assert_eq!(world.games_catalog.upgrader_demand_catalog_scans(), 1);
    let checks = world.games_catalog.upgrader_demand_candidate_checks();
    assert!(
        checks > 0 && checks <= 512 * 16,
        "candidate checks={checks}"
    );
}

#[test]
fn npc_game_demand_actor_days_cap_is_bounded_deterministically() {
    let mut state = BotGameDemandState::default();
    let mut active = BTreeSet::new();
    for index in 0..2_000_usize {
        let id = format!("bot_active_{index:04}");
        active.insert(id.clone());
        state.actor_days.insert(
            id,
            GameDemandActorDay {
                day: 7,
                actions: 1,
                spent_cents: 50,
                inventory_spent_cents: 25,
            },
        );
    }
    let entry = state.prepare_actor_day("bot_below_cap_new", &active, 7);
    assert_eq!(entry.actions, 0);
    assert!(state.actor_days.contains_key("bot_active_0000"));
    assert_eq!(state.actor_days.len(), 2_001);

    let mut full = BotGameDemandState::default();
    for index in 0..GAME_DEMAND_ACTOR_DAY_MAX {
        let id = format!("bot_active_{index:04}");
        active.insert(id.clone());
        full.actor_days.insert(
            id,
            GameDemandActorDay {
                day: 7,
                actions: u32::try_from(index % 3).unwrap_or(0),
                spent_cents: i64::try_from(index).unwrap_or(0) * 10,
                inventory_spent_cents: 0,
            },
        );
    }
    let entry = full.prepare_actor_day("bot_new", &active, 7);
    entry.actions = 1;
    assert_eq!(full.actor_days.len(), GAME_DEMAND_ACTOR_DAY_MAX);
    assert!(full.actor_days.contains_key("bot_new"));
    assert!(
        !full.actor_days.contains_key("bot_active_0000"),
        "deterministic oldest-tie actor must be evicted"
    );
    let mut replay_a = full.clone();
    let mut replay_b = full.clone();
    for target in ["bot_new_2", "bot_new_3"] {
        replay_a.prepare_actor_day(target, &active, 8).actions = 1;
        replay_b.prepare_actor_day(target, &active, 8).actions = 1;
    }
    assert!(replay_a.actor_days.len() <= GAME_DEMAND_ACTOR_DAY_MAX);
    assert_eq!(replay_a.actor_days, replay_b.actor_days);

    // Inactive entries are pruned before any active entry is evicted.
    let mut with_inactive = BotGameDemandState::default();
    for index in 0..(GAME_DEMAND_ACTOR_DAY_MAX - 1) {
        let id = format!("bot_active_{index:04}");
        active.insert(id.clone());
        with_inactive
            .actor_days
            .insert(id, GameDemandActorDay::default());
    }
    with_inactive
        .actor_days
        .insert("bot_inactive".to_string(), GameDemandActorDay::default());
    with_inactive.prepare_actor_day("bot_new", &active, 9);
    assert_eq!(with_inactive.actor_days.len(), GAME_DEMAND_ACTOR_DAY_MAX);
    assert!(!with_inactive.actor_days.contains_key("bot_inactive"));
    assert!(with_inactive.actor_days.contains_key("bot_active_0000"));

    // New day resets budget counters.
    let mut reset = BotGameDemandState::default();
    reset.actor_days.insert(
        "bot_reset".to_string(),
        GameDemandActorDay {
            day: 7,
            actions: 4,
            spent_cents: 500,
            inventory_spent_cents: 100,
        },
    );
    let entry = reset.prepare_actor_day("bot_reset", &BTreeSet::new(), 8);
    assert_eq!(entry.day, 8);
    assert_eq!(entry.actions, 0);
    assert_eq!(entry.spent_cents, 0);
    assert_eq!(entry.inventory_spent_cents, 0);
}
