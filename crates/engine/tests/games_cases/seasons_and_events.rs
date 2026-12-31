//! Season math, seasonal/event availability, Case of the Day and minimum always-purchasable counts.

use domain::games::{GAME_MIN_ALWAYS_PURCHASABLE, GAME_SEASON_DAYS, GameCaseDef};
use engine::games::GameCaseQuery;
use engine::progression::time::{DAY_MS, day_index, day_start_ms};
use engine::world::World;

use crate::common;

use super::support::{T0, case_def, clear_events, full_world_at};

#[test]
fn season_math_four_30_day_seasons_and_countdown() {
    let (world, _profile) = full_world_at(0);
    let before = serde_json::to_value(&world).expect("snapshot value");
    let catalog = world.games_catalog.clone();

    let spring = catalog.current_season(0).expect("season at day 0");
    assert_eq!(spring.season_number, 0);
    assert_eq!(spring.season_index, 0);
    assert_eq!(spring.id, "spring");
    assert_eq!(spring.name, "Spring");
    assert_eq!(spring.day_index, 0);
    assert_eq!(spring.started_at_ms, 0);
    assert_eq!(spring.ends_at_ms, 30 * DAY_MS);
    assert_eq!(spring.remaining_ms, 30 * DAY_MS);
    assert_eq!(spring.next_season_id, "summer");
    assert_eq!(day_start_ms(spring.started_at_ms), spring.started_at_ms);
    assert_eq!(spring.theme.palette, "blossom_pastel");

    let t29 = 29 * DAY_MS + 12_345;
    let late_spring = catalog.current_season(t29).expect("day 29");
    assert_eq!(late_spring.season_number, 0);
    assert_eq!(late_spring.season_index, 0);
    assert_eq!(late_spring.id, "spring");
    assert_eq!(late_spring.day_index, 29);
    assert_eq!(late_spring.started_at_ms, 0);
    assert_eq!(late_spring.ends_at_ms, 30 * DAY_MS);
    assert_eq!(late_spring.remaining_ms, DAY_MS - 12_345);
    assert_eq!(late_spring.next_season_id, "summer");

    let summer = catalog.current_season(30 * DAY_MS).expect("day 30");
    assert_eq!(summer.season_number, 1);
    assert_eq!(summer.season_index, 1);
    assert_eq!(summer.id, "summer");
    assert_eq!(summer.name, "Summer");
    assert_eq!(summer.day_index, 30);
    assert_eq!(summer.started_at_ms, 30 * DAY_MS);
    assert_eq!(summer.ends_at_ms, 60 * DAY_MS);
    assert_eq!(summer.remaining_ms, 30 * DAY_MS);
    assert_eq!(summer.next_season_id, "autumn");

    let autumn = catalog.current_season(60 * DAY_MS).expect("day 60");
    assert_eq!(autumn.season_index, 2);
    assert_eq!(autumn.id, "autumn");
    assert_eq!(autumn.next_season_id, "winter");

    let winter = catalog.current_season(90 * DAY_MS).expect("day 90");
    assert_eq!(winter.season_index, 3);
    assert_eq!(winter.id, "winter");
    assert_eq!(winter.next_season_id, "spring");

    let spring_again = catalog.current_season(120 * DAY_MS + 777).expect("day 120");
    assert_eq!(spring_again.season_number, 4);
    assert_eq!(spring_again.season_index, 0);
    assert_eq!(spring_again.id, "spring");
    assert_eq!(spring_again.day_index, 120);
    assert_eq!(spring_again.started_at_ms, 120 * DAY_MS);
    assert_eq!(spring_again.ends_at_ms, 150 * DAY_MS);
    assert_eq!(spring_again.remaining_ms, 30 * DAY_MS - 777);
    assert_eq!(spring_again.next_season_id, "summer");

    assert_eq!(GAME_SEASON_DAYS, 30);
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot value"),
        before,
        "season reads must not mutate the world"
    );
}

#[test]
fn seasonal_cases_lock_off_season_but_detail_remains_available_false() {
    let (mut world, _profile) = full_world_at(T0);
    let spring_case = case_def(&world, "gcase_0025");
    assert_eq!(spring_case.season_id.as_deref(), Some("spring"));
    assert_eq!(spring_case.event_tag, None);

    let spring_av = world.games_catalog.case_availability(&world, &spring_case);
    assert!(spring_av.available);
    assert_eq!(spring_av.reason, None);
    assert_eq!(spring_av.event_tag, None);

    let detail = world.game_case_detail("gcase_0025").expect("detail");
    assert!(detail.card.available);
    assert_eq!(detail.card.unavailable_reason, None);

    world.world_time_ms = 35 * DAY_MS;
    let before = serde_json::to_value(&world).expect("snapshot value");
    let summer_av = world.games_catalog.case_availability(&world, &spring_case);
    assert!(!summer_av.available);
    assert_eq!(
        summer_av.reason,
        Some(engine::games::CaseUnavailableReason::Season)
    );
    assert_eq!(summer_av.event_tag, None);

    let detail = world.game_case_detail("gcase_0025").expect("detail");
    assert!(!detail.card.available);
    assert_eq!(
        detail.card.unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Season)
    );
    assert_eq!(detail.card.id, "gcase_0025");

    let overview = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview");
    let card = overview
        .cases
        .iter()
        .find(|card| card.id == "gcase_0025")
        .expect("seasonal case card");
    assert!(!card.available);
    assert_eq!(
        card.unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Season)
    );

    let standard = case_def(&world, "gcase_0001");
    assert!(
        world
            .games_catalog
            .case_availability(&world, &standard)
            .available
    );
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot value"),
        before,
        "season boundary reads must not mutate the world"
    );

    world.world_time_ms = 5 * DAY_MS;
    assert!(
        world
            .games_catalog
            .case_availability(&world, &spring_case)
            .available
    );
}

#[test]
fn event_cases_require_active_long_lived_event_or_boom_and_report_reason() {
    let (mut world, _profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);
    // Wrong-kind active event must not unlock a different tagged case.
    world
        .trigger_event_template("major", "test", world.world_time_ms)
        .expect("major event triggers");

    let content_case = case_def(&world, "gcase_0029");
    assert_eq!(
        content_case.event_tag.as_deref(),
        Some("world_event:content_update")
    );
    let locked = world.games_catalog.case_availability(&world, &content_case);
    assert!(!locked.available);
    assert_eq!(
        locked.reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );
    assert_eq!(
        locked.event_tag.as_deref(),
        Some("world_event:content_update")
    );
    let detail = world.game_case_detail("gcase_0029").expect("detail");
    assert!(!detail.card.available);
    assert_eq!(
        detail.card.unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );

    // Active matching world event kind at world_time_ms unlocks it.
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("content update event triggers");
    assert!(
        world
            .world_events
            .has_active_kind("content_update", world.world_time_ms)
    );
    let open = world.games_catalog.case_availability(&world, &content_case);
    assert!(open.available);
    assert_eq!(open.reason, None);

    // Ending the event relocks immediately.
    for event in &mut world.world_events.events {
        if event.kind == "content_update" {
            event.end_at_ms = world.world_time_ms;
        }
    }
    let ended = world.games_catalog.case_availability(&world, &content_case);
    assert!(!ended.available);
    assert_eq!(
        ended.reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );

    // Boom-tagged case: needs an active boom kind at world_time_ms, not a
    // shortened/scheduled or different-kind event.
    let autumn_time = (60 + 5) * DAY_MS;
    world.world_time_ms = autumn_time;
    clear_events_at(&mut world, autumn_time);
    let boom_case = case_def(&world, "gcase_0039");
    assert_eq!(boom_case.event_tag.as_deref(), Some("boom:rifle_meta_boom"));
    let locked = world.games_catalog.case_availability(&world, &boom_case);
    assert!(!locked.available);
    assert_eq!(
        locked.reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );
    world
        .trigger_boom_template("rifle_meta_boom", "test", autumn_time)
        .expect("rifle meta boom triggers");
    assert!(
        world
            .active_boom_kinds_at(autumn_time)
            .iter()
            .any(|kind| kind == "rifle_meta_boom")
    );
    let open = world.games_catalog.case_availability(&world, &boom_case);
    assert!(open.available);
    assert_eq!(open.reason, None);
    // Availability evaluates world.world_time_ms: moving gameplay time past
    // the boom end relocks it even though the boom record still exists.
    let boom_end = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "rifle_meta_boom")
        .map(|boom| boom.ends_at_ms)
        .expect("active boom");
    world.world_time_ms = boom_end;
    let ended = world.games_catalog.case_availability(&world, &boom_case);
    assert!(!ended.available);
    assert_eq!(
        ended.reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );

    // Off-season event case reports the season reason even while its event is active.
    world.world_time_ms = 5 * DAY_MS;
    let now = world.world_time_ms;
    clear_events_at(&mut world, now);
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("content update event triggers");
    world.world_time_ms = 35 * DAY_MS;
    let off_season = world.games_catalog.case_availability(&world, &content_case);
    assert!(!off_season.available);
    assert_eq!(
        off_season.reason,
        Some(engine::games::CaseUnavailableReason::Season)
    );
}

fn clear_events_at(world: &mut World, now: i64) {
    world.world_events.active_booms.clear();
    world.world_events.events.clear();
    world.world_events.boom_history.clear();
    world.world_time_ms = now;
}

#[test]
fn case_of_day_is_stable_across_event_changes_and_uses_non_event_candidates() {
    let (mut world, _profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);

    let expected_candidates = |world: &World| -> Vec<String> {
        let current = world
            .games_catalog
            .current_season(world.world_time_ms)
            .expect("season");
        world
            .games_catalog
            .cases()
            .iter()
            .filter(|case| {
                case.event_tag.is_none()
                    && (case.season_id.is_none()
                        || case.season_id.as_deref() == Some(current.id.as_str()))
            })
            .map(|case| case.id.clone())
            .collect()
    };
    let candidates = expected_candidates(&world);
    assert!(candidates.iter().all(|id| id != "gcase_0029"));
    assert_eq!(
        candidates.len(),
        world
            .games_catalog
            .cases()
            .iter()
            .filter(|case| case.event_tag.is_none()
                && (case.season_id.is_none() || case.season_id.as_deref() == Some("spring")))
            .count()
    );
    let idx = usize::try_from(day_index(world.world_time_ms)).unwrap_or(0) % candidates.len();
    let expected = candidates[idx].clone();
    let picked = world
        .games_catalog
        .case_of_day(&world)
        .expect("case of day");
    assert_eq!(picked, expected);
    let picked_def = case_def(&world, &picked);
    assert!(picked_def.event_tag.is_none());
    assert!(picked_def.season_id.is_none() || picked_def.season_id.as_deref() == Some("spring"));

    // Event start/end cannot change the spotlight mid-day.
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("event triggers");
    assert_eq!(
        world
            .games_catalog
            .case_of_day(&world)
            .expect("case of day"),
        picked
    );
    world
        .trigger_boom_template("knife_glove_fever", "test", world.world_time_ms)
        .expect("boom triggers");
    assert_eq!(
        world
            .games_catalog
            .case_of_day(&world)
            .expect("case of day"),
        picked
    );
    clear_events(&mut world);
    assert_eq!(
        world
            .games_catalog
            .case_of_day(&world)
            .expect("case of day"),
        picked
    );
    // Different millisecond within the same day is identical.
    world.world_time_ms += 3_600_000;
    assert_eq!(
        world
            .games_catalog
            .case_of_day(&world)
            .expect("case of day"),
        picked
    );

    // Different day advances deterministically.
    world.world_time_ms = 6 * DAY_MS + 100;
    let candidates_day6 = expected_candidates(&world);
    let expected_day6 = candidates_day6
        [usize::try_from(day_index(world.world_time_ms)).unwrap_or(0) % candidates_day6.len()]
    .clone();
    let picked_day6 = world
        .games_catalog
        .case_of_day(&world)
        .expect("case of day");
    assert_eq!(picked_day6, expected_day6);
    assert_ne!(picked_day6, picked);

    // Event-gated candidate is never picked even while active.
    let mut saw_event_case = false;
    for day in 0..4 {
        world.world_time_ms = (day * 30 + 5) * DAY_MS;
        for _ in 0..3 {
            let id = world
                .games_catalog
                .case_of_day(&world)
                .expect("case of day");
            assert_eq!(case_def(&world, &id).event_tag, None);
            if id == "gcase_0029" || id == "gcase_0034" || id == "gcase_0039" || id == "gcase_0040"
            {
                saw_event_case = true;
            }
            world.world_time_ms += DAY_MS;
        }
    }
    assert!(!saw_event_case);
    // Disabled catalog returns None.
    let (curated, _) = common::market_world(T0);
    assert_eq!(curated.games_catalog.case_of_day(&curated), None);
}

#[test]
fn always_purchasable_minimum_is_at_least_80_in_every_season_and_event_state() {
    let (mut world, _profile) = full_world_at(0);
    clear_events(&mut world);
    let all_cases: Vec<GameCaseDef> = world.games_catalog.cases().to_vec();
    assert_eq!(all_cases.len(), 100);

    for season_number in 0..4_u64 {
        for offset_day in [0_u64, 15, 29] {
            let day = season_number * 30 + offset_day;
            world.world_time_ms = i64::try_from(day).expect("day fits") * DAY_MS + 1_234;
            clear_events(&mut world);
            let available_without = all_cases
                .iter()
                .filter(|case| {
                    world
                        .games_catalog
                        .case_availability(&world, case)
                        .available
                })
                .count();
            assert!(
                available_without >= GAME_MIN_ALWAYS_PURCHASABLE,
                "season {season_number} day {offset_day}: {available_without} available"
            );
            assert_eq!(
                available_without, 84,
                "blueprint exact always-purchasable count in season {season_number} day {offset_day}"
            );
        }
    }
}
