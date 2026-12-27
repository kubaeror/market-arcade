//! Task T55: deterministic activity seasonality, burst caps, seasonal league
//! metadata and chunk-invariant calendar schedules.

#![allow(clippy::too_many_lines, clippy::assert_is_empty, clippy::similar_names)]

mod common;

use std::collections::BTreeMap;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::progression::time::{
    DAY_MS, day_index, day_start_ms, season_end_ms, season_index, season_start_ms, weekday_index,
};
use engine::world::World;
use engine::world_events::leagues::LEAGUE_WEEK_MS;

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;

fn schedule_bands() -> BTreeMap<String, u32> {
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

fn schedule_world_with(
    seed: u64,
    now_ms: i64,
    speed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = schedule_bands();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 64;
    content.config.simulation.population.max_archived = 64;
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world = engine::world::initialize_new_world(&catalog, &content, &config, seed, now_ms)
        .expect("world initializes");
    world.world_time_ms = now_ms;
    world.last_clock_real_ms = now_ms;
    world.speed = speed;
    world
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

#[test]
fn calendar_epoch_helpers_are_fixed_and_disabled_config_is_neutral() {
    // Fixed Unix/game epoch: day 19,676 is midnight Wednesday 2023-11-14.
    assert_eq!(day_index(T0), 19_676);
    assert_eq!(weekday_index(T0), 2, "Wednesday with Monday=0");
    assert_eq!(day_start_ms(T0), T0);
    assert_eq!(weekday_index(T0 + DAY_MS), 3);
    assert_eq!(weekday_index(T0 + 5 * DAY_MS), 0, "Monday after weekend");
    let season_days = 56_u64;
    assert_eq!(season_index(T0, season_days), 19_676 / season_days);
    assert_eq!(
        season_start_ms(season_index(T0, season_days), season_days) % DAY_MS,
        0
    );
    assert!(season_end_ms(season_index(T0, season_days), season_days) > T0);

    // Disabled config is strictly neutral for every archetype/venue.
    let world = schedule_world_with(730, T0, 1, |config| {
        config.simulation.calendar.enabled = false;
    });
    let view = world.calendar_activity_view(T0);
    assert!(!view.enabled);
    assert_eq!(view.base_activity_multiplier_bps, 10_000);
    assert_eq!(view.activity_multiplier_bps, 10_000);
    assert_eq!(
        world.calendar_activity_multiplier_bps(T0, Some("casual_cohort"), Some("games")),
        10_000
    );
    assert!(view.active_burst.is_none());
    assert_eq!(view.bursts_today, 0);
    assert!(
        view.archetype_multipliers_bps
            .values()
            .all(|v| *v == 10_000)
    );
    assert!(view.venue_multipliers_bps.values().all(|v| *v == 10_000));

    // Even with an active event, disabled calendar reports no active campaign.
    let mut disabled_with_event = schedule_world_with(730, T0, 1, |config| {
        config.simulation.calendar.enabled = false;
    });
    let _ = disabled_with_event
        .trigger_event_template("evt_capsule_flood", "t55-disabled", T0)
        .expect("event");
    let disabled_event_view = disabled_with_event.calendar_activity_view(T0);
    assert!(!disabled_event_view.enabled);
    assert!(
        !disabled_event_view.campaign_active,
        "disabled calendar must not report campaign_active: {disabled_event_view:?}"
    );
    assert_eq!(disabled_event_view.activity_multiplier_bps, 10_000);

    // Coarse buckets use midpoint semantics for the 18:00-22:59 peak window.
    let coarse = schedule_world_with(730, T0, 1, |config| {
        config.simulation.calendar.buckets_per_day = 12;
    });
    let evening = coarse.calendar_activity_view(T0 + 20 * 3_600_000);
    let late = coarse.calendar_activity_view(T0 + 22 * 3_600_000);
    assert!(evening.is_peak, "20:00 in 12-bucket day is inside peak");
    assert!(
        !late.is_peak,
        "22:00-24:00 bucket midpoint 23:00 is outside 18:00-22:59 peak"
    );
}

#[test]
fn casual_and_collector_activity_is_higher_on_weekend_evening_and_campaigns() {
    let mut world = schedule_world_with(731, T0, 1, |_| {});
    let weekday_offpeak = T0;
    // Saturday 20:00 game time in the same season.
    let weekend_evening = T0 + 3 * DAY_MS + 20 * 3_600_000;
    assert_eq!(weekday_index(weekend_evening), 5, "Saturday");

    let offpeak_view = world.calendar_activity_view(weekday_offpeak);
    let evening_view = world.calendar_activity_view(weekend_evening);
    assert!(offpeak_view.enabled && evening_view.enabled);
    assert!(!offpeak_view.is_weekend && evening_view.is_weekend);
    assert!(!offpeak_view.is_peak && evening_view.is_peak);
    assert!(evening_view.activity_multiplier_bps > offpeak_view.activity_multiplier_bps);

    let casual_off = world.calendar_activity_multiplier_bps(
        weekday_offpeak,
        Some("casual_cohort"),
        Some("games"),
    );
    let casual_even = world.calendar_activity_multiplier_bps(
        weekend_evening,
        Some("casual_cohort"),
        Some("games"),
    );
    let collector_off = world.calendar_activity_multiplier_bps(
        weekday_offpeak,
        Some("collector_fund"),
        Some("exchange"),
    );
    let collector_even = world.calendar_activity_multiplier_bps(
        weekend_evening,
        Some("collector_fund"),
        Some("exchange"),
    );
    assert!(casual_even > casual_off, "casual evening activity");
    assert!(collector_even > collector_off, "collector evening activity");
    assert!(casual_even > collector_even, "casual weekend sensitivity");
    assert!(evening_view.archetype_multipliers_bps["casual_cohort"] > 10_000);

    // Active campaign/event window lifts collector demand at the same time.
    // Isolate the baseline by removing pre-seeded active windows first.
    let saved_templates = world.world_events.content.world_events.clone();
    world.world_events.content.world_events.clear();
    world.world_events.events.clear();
    world.world_events.active_booms.clear();
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    let baseline_view = world.calendar_activity_view(weekday_offpeak);
    assert!(!baseline_view.campaign_active);
    let baseline = world.calendar_activity_multiplier_bps(
        weekday_offpeak,
        Some("collector_fund"),
        Some("exchange"),
    );
    world.world_events.content.world_events = saved_templates;
    let _event = world
        .trigger_event_template("evt_capsule_flood", "t55", weekday_offpeak)
        .expect("event triggered");
    let campaign_view = world.calendar_activity_view(weekday_offpeak);
    assert!(
        campaign_view.campaign_active,
        "triggered event should open a campaign window: {campaign_view:?}"
    );
    let campaign = world.calendar_activity_multiplier_bps(
        weekday_offpeak,
        Some("collector_fund"),
        Some("exchange"),
    );
    assert!(
        campaign > baseline,
        "collector campaign activity {campaign} must exceed baseline {baseline}"
    );

    // Per-archetype/per-venue config override maps drive the multiplier too.
    let mut overridden = world.clone();
    overridden
        .rules
        .simulation
        .calendar
        .archetype_activity_multipliers_bps
        .insert("casual_cohort".to_string(), 20_000);
    overridden
        .rules
        .simulation
        .calendar
        .venue_activity_multipliers_bps
        .insert("games".to_string(), 15_000);
    let boosted = overridden.calendar_activity_multiplier_bps(
        weekend_evening,
        Some("casual_cohort"),
        Some("games"),
    );
    let base_world = world.calendar_activity_multiplier_bps(
        weekend_evening,
        Some("casual_cohort"),
        Some("games"),
    );
    assert!(boosted > base_world);
    assert!(boosted <= 50_000);
    assert_ne!(
        world.calendar_schedule_fingerprint(weekend_evening),
        overridden.calendar_schedule_fingerprint(weekend_evening),
        "override map changes must move the schedule fingerprint"
    );

    // T43/T50 agent read hook uses the same pure per-archetype/venue multiplier.
    let mut hook_world = schedule_world_with(731, T0, 1, |_| {});
    hook_world.ensure_bots_initialized(T0);
    let casual_bot = hook_world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "casual_cohort")
        .map(|bot| bot.id.clone())
        .expect("casual bot");
    let hook_off = hook_world
        .agent_calendar_activity_multiplier_bps(&casual_bot, Some("games"), weekday_offpeak)
        .expect("hook multiplier offpeak");
    let hook_even = hook_world
        .agent_calendar_activity_multiplier_bps(&casual_bot, Some("games"), weekend_evening)
        .expect("hook multiplier evening");
    assert!(hook_even > hook_off);
    assert!(hook_even <= 50_000);
}

#[test]
fn burst_schedule_respects_daily_caps_and_campaign_windows() {
    let world = schedule_world_with(732, T0, 1, |_| {});
    let view = world.calendar_activity_view(T0);
    let cap = u32::from(view.max_bursts_per_day);
    assert!(cap >= 1 && view.bursts_today <= view.max_bursts_per_day);
    let mut seen_burst = None;
    for tick in 0..288_i64 {
        let now = T0 + tick * TICK;
        let current = world.calendar_activity_view(now);
        assert!(current.bursts_today <= current.max_bursts_per_day);
        if let Some(burst) = current.active_burst.clone() {
            assert!(burst.bonus_bps >= 0);
            assert!(burst.ends_at_ms > burst.starts_at_ms);
            assert!(now >= burst.starts_at_ms && now < burst.ends_at_ms);
            assert!(current.activity_multiplier_bps >= current.base_activity_multiplier_bps);
            seen_burst = Some(burst);
            break;
        }
    }
    assert!(
        seen_burst.is_some(),
        "a full day must contain a burst window"
    );

    // Campaign/event windows increase the burst count without exceeding cap.
    let mut with_event = world.clone();
    let _ = with_event
        .trigger_event_template("evt_capsule_flood", "t55-burst", T0)
        .expect("event");
    let active = with_event.calendar_activity_view(T0);
    assert!(active.campaign_active);
    assert!(active.bursts_today <= active.max_bursts_per_day);
    assert!(active.bursts_today >= view.bursts_today);
    assert_ne!(
        world.calendar_schedule_fingerprint(T0),
        with_event.calendar_schedule_fingerprint(T0),
        "active event/campaign state must move the schedule fingerprint"
    );
}

#[test]
fn scheduler_caps_and_fairness_hold_during_peak_and_burst() {
    let probe = schedule_world_with(733, T0, 1, |_| {});
    let mut burst_tick = None;
    for tick in 0..288_i64 {
        let now = T0 + tick * TICK;
        let view = probe.calendar_activity_view(now);
        if let Some(burst) = view.active_burst
            && burst.slot_index > 0
        {
            burst_tick = Some(now);
            break;
        }
    }
    let burst_now = burst_tick.expect("event/campaign burst slot");
    let mut world = schedule_world_with(733, burst_now, 1, |config| {
        config.simulation.scheduler.agent_actions_per_tick = 8;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 4;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 4;
        config.simulation.scheduler.fairness_window_ticks = 20;
        config.simulation.calendar.max_bursts_per_day = 6;
        config.simulation.calendar.max_burst_actions_per_tick = 2;
        config.simulation.calendar.burst_window_ticks = 12;
    });
    let active_count = world.bot_scheduler_active_count();
    assert!(active_count > 0);
    let mut saw_burst = false;
    for tick in 0..24_u64 {
        world.advance_ticks(1);
        let stats = world.bot_scheduler_last_tick_stats().clone();
        assert!(stats.total_actions <= 8);
        assert!(stats.total_actions <= stats.effective_actions_per_tick);
        assert!(stats.effective_actions_per_tick <= 8);
        assert!(stats.agent_actions.values().all(|count| *count <= 1));
        assert!(stats.archetype_actions.values().all(|count| *count <= 4));
        assert!(stats.venue_actions.values().all(|count| *count <= 4));
        assert_eq!(
            stats.calendar_season_index,
            season_index(world.world_time_ms, 56)
        );
        assert!(stats.calendar_activity_multiplier_bps >= 1);
        if stats.calendar_burst_active {
            saw_burst = true;
            assert_eq!(stats.calendar_burst_actions_cap, 2);
        }
        if tick >= 12 {
            assert_eq!(stats.fairness_window_violations, 0, "fairness: {stats:?}");
        }
    }
    assert!(saw_burst, "scheduler observed an active burst window");
    let counters = world.bot_scheduler_counters();
    assert_eq!(counters.fairness_violations, 0);
    for firm_id in world.bots.bots.keys() {
        assert!(
            world.bot_scheduler_last_turn_tick(firm_id).is_some(),
            "agent {firm_id} must receive fair turns during burst"
        );
    }
}

#[test]
fn x1_x1000_and_chunked_catchup_share_calendar_schedule_and_fingerprints() {
    let configure = |config: &mut GameConfig| {
        config.simulation.scheduler.agent_actions_per_tick = 16;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 8;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 8;
        config.simulation.scheduler.fairness_window_ticks = 20;
        config.simulation.calendar.burst_window_ticks = 12;
    };
    // Same game time span contains weekday/offpeak, evening and a burst.
    let start = T0;
    let mut x1 = schedule_world_with(734, start, 1, configure);
    let mut x1000 = schedule_world_with(734, start, 1000, configure);
    let mut chunked = schedule_world_with(734, start, 1, configure);

    for tick in 0..24_i64 {
        let now = start + (tick + 1) * TICK;
        assert_eq!(
            x1.calendar_schedule_fingerprint(now),
            x1000.calendar_schedule_fingerprint(now),
            "calendar schedule must be speed-independent at tick {tick}"
        );
        assert_eq!(
            x1.calendar_activity_view(now),
            x1000.calendar_activity_view(now)
        );
        x1.advance_ticks(1);
        x1000.advance_ticks(1);
        let stats_x1_tick = x1.bot_scheduler_last_tick_stats();
        let stats_x1000_tick = x1000.bot_scheduler_last_tick_stats();
        assert_eq!(
            stats_x1_tick.calendar_activity_multiplier_bps,
            stats_x1000_tick.calendar_activity_multiplier_bps,
            "per-tick calendar multiplier must match x1 vs x1000 at tick {tick}"
        );
        assert_eq!(
            stats_x1_tick.calendar_season_index,
            stats_x1000_tick.calendar_season_index
        );
        assert_eq!(
            stats_x1_tick.calendar_burst_active,
            stats_x1000_tick.calendar_burst_active
        );
        assert_eq!(
            stats_x1_tick.calendar_burst_actions_cap,
            stats_x1000_tick.calendar_burst_actions_cap
        );
        assert_eq!(
            x1.calendar_schedule_fingerprint(x1.world_time_ms),
            x1000.calendar_schedule_fingerprint(x1000.world_time_ms)
        );
    }

    chunked.advance_ticks(5);
    chunked.advance_ticks(7);
    chunked.advance_ticks(12);

    assert_eq!(
        normalize_revision_snapshot(&x1),
        normalize_revision_snapshot(&chunked),
        "continuous x1 and chunked replay must match per-tick seasonality"
    );
    assert_eq!(
        x1.bot_scheduler_counters(),
        chunked.bot_scheduler_counters()
    );
    let stats_x1 = x1.bot_scheduler_last_tick_stats();
    let stats_x1000 = x1000.bot_scheduler_last_tick_stats();
    assert_eq!(
        stats_x1.calendar_activity_multiplier_bps,
        stats_x1000.calendar_activity_multiplier_bps
    );
    assert_eq!(
        stats_x1.calendar_burst_active,
        stats_x1000.calendar_burst_active
    );
    assert_eq!(
        stats_x1.calendar_season_index,
        stats_x1000.calendar_season_index
    );
    assert!(
        stats_x1000.effective_actions_per_tick > 0 && stats_x1000.effective_actions_per_tick <= 16
    );
    assert_eq!(
        x1.calendar_schedule_fingerprint(x1.world_time_ms),
        x1000.calendar_schedule_fingerprint(x1000.world_time_ms)
    );
}

#[test]
fn league_season_metadata_titles_and_archive_are_deterministic_and_bounded() {
    let mut world = schedule_world_with(735, T0, 1, |_| {});
    let profile = world
        .create_profile("Season Tester", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.join_league(&profile, T0).expect("join league");
    let season_weeks = u64::from(world.rules.leagues.season_weeks.max(1));
    let base_week = engine::progression::time::week_index(T0);
    let seasons_to_settle = 18_u64;
    for week_offset in 0..seasons_to_settle * season_weeks {
        let week = base_week + week_offset;
        let now = T0 + i64::try_from(week_offset + 1).unwrap_or(1) * LEAGUE_WEEK_MS;
        world.note_league_activity(&profile, 1);
        assert!(
            world.league_settle_week(week, now).is_some(),
            "week {week} settles once"
        );
    }
    let view = world.league_view(Some(&profile), world.world_time_ms.max(T0));
    assert!(view.current_season.title.contains("Season"));
    assert!(!view.current_season.rotation.is_empty());
    assert!(!view.current_season.theme.is_empty());
    assert!(!view.current_season.campaign.is_empty());
    assert_eq!(
        view.current_season.season_index,
        season_index(view.current_season.start_ms, 56)
    );
    assert_eq!(
        view.current_season.season_days,
        u64::from(view.season_weeks) * 7
    );
    assert!(view.current_season.rotation_index < 4);
    assert_eq!(view.season_narratives.len(), view.seasons.len());
    assert!(
        view.season_narratives.len() <= 16,
        "archive must be bounded"
    );
    assert!(view.seasons.len() <= 16, "stored seasons must be bounded");
    assert!(view.seasons.iter().all(|season| !season.title.is_empty()));
    assert!(
        view.seasons
            .iter()
            .all(|season| !season.campaign.is_empty())
    );
    if let Some(completed) = view.season_narratives.iter().find(|s| s.completed) {
        assert!(completed.completed_at_ms.is_some());
        assert!(completed.champion_headline.is_some());
    }
    for trophy in world.leagues.league.trophies.values().flatten() {
        assert!(
            !trophy.season_title.is_empty(),
            "season trophy title metadata"
        );
    }

    // Deterministic across twin worlds; disabled calendar keeps season
    // metadata stable and leaves neutral activity multipliers.
    let mut twin = schedule_world_with(735, T0, 1, |_| {});
    let twin_profile = twin
        .create_profile("Season Tester", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    twin.join_league(&twin_profile, T0).expect("join league");
    for week_offset in 0..seasons_to_settle * season_weeks {
        let week = base_week + week_offset;
        let now = T0 + i64::try_from(week_offset + 1).unwrap_or(1) * LEAGUE_WEEK_MS;
        twin.note_league_activity(&twin_profile, 1);
        let _ = twin.league_settle_week(week, now);
    }
    let twin_view = twin.league_view(Some(&twin_profile), world.world_time_ms.max(T0));
    assert_eq!(view.current_season, twin_view.current_season);
    assert_eq!(view.season_narratives, twin_view.season_narratives);

    let disabled = schedule_world_with(735, T0, 1, |config| {
        config.simulation.calendar.enabled = false;
    });
    let disabled_view = disabled.calendar_activity_view(T0);
    assert_eq!(disabled_view.activity_multiplier_bps, 10_000);
    let metadata = disabled.calendar_season_metadata(3);
    assert_eq!(metadata.season_index, 3);
    assert!(!metadata.title.is_empty());
}

#[test]
fn calendar_read_model_has_no_persisted_state_and_remains_bounded() {
    let mut world = schedule_world_with(736, T0, 1, |config| {
        config.simulation.scheduler.agent_actions_per_tick = 8;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 4;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 4;
    });
    let before = serde_json::to_vec(&world.to_snapshot_value().expect("snapshot"))
        .expect("json")
        .len();
    for _ in 0..12 {
        world.advance_ticks(1);
    }
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let text = serde_json::to_vec(&snapshot).expect("json");
    assert!(
        snapshot.get("calendar").is_none(),
        "calendar activity/bursts derive purely from game time and config"
    );
    assert!(
        text.len() < before.saturating_add(10_000_000) && text.len() < 32_000_000,
        "bounded snapshot bytes: before {before}, after {}",
        text.len()
    );
    let view = world.calendar_activity_view(world.world_time_ms);
    assert_eq!(view.archetype_multipliers_bps.len(), 8);
    assert_eq!(view.venue_multipliers_bps.len(), 12);
    let venues: Vec<&str> = engine::sim::bots::BotVenue::ALL
        .iter()
        .map(|venue| venue.as_str())
        .collect();
    assert_eq!(
        venues,
        domain::content::config::CALENDAR_VENUE_IDS.to_vec(),
        "engine venue keys and domain calendar allowlist must not drift"
    );
    assert!(view.active_campaigns.len() <= 8);
    assert!(view.active_event_kinds.len() <= 16);
}
