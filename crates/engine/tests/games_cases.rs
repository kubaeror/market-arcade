//! Engine game case read models, seasons, event availability, Case of the Day
//! and live EV/RTP.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{
    GAME_MIN_ALWAYS_PURCHASABLE, GAME_SEASON_DAYS, GameCaseDef, GameCaseFamily, GameCaseRarity,
    GameDropEntry, GamesArtifact, PoolType, parse_games_artifact,
};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::games::{
    GameCaseQuery, GameCaseSort, OpenGameCasesRequest, OutcomeKind, SortOrder,
    select_case_drop_entry,
};
use engine::ledger::LedgerKind;
use engine::progression::time::{DAY_MS, day_index, day_start_ms};
use engine::vault::unique::pattern_for_catalog;
use engine::world::World;

const T0: i64 = 10 * DAY_MS;

type FullData = (Catalog, ContentBundle, PriceBook, GamesArtifact);

fn full_data() -> &'static FullData {
    static FULL: OnceLock<FullData> = OnceLock::new();
    FULL.get_or_init(|| {
        let dir = common::repository_data_dir();
        let catalog_text =
            std::fs::read_to_string(dir.join("catalog.json")).expect("read full catalog.json");
        let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
        let (_, content) = common::load_catalog_and_content(&dir);
        let pricebook_text =
            std::fs::read_to_string(dir.join("pricebook.json")).expect("read full pricebook.json");
        let book = parse_pricebook(&pricebook_text).expect("full pricebook parses");
        let games_text =
            std::fs::read_to_string(dir.join("games.json")).expect("read full games.json");
        let artifact = parse_games_artifact(&games_text).expect("games artifact parses");
        (catalog, content, book, artifact)
    })
}

fn full_world_at(now_ms: i64) -> (World, String) {
    let (catalog, content, book, artifact) = full_data();
    let sha = "a".repeat(64);
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        &content,
        &config,
        730,
        now_ms,
        Some((book, &sha)),
    )
    .expect("full world initializes");
    world
        .attach_games_catalog(artifact.clone())
        .expect("games catalog attaches");
    let profile = world
        .create_profile("Games Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn case_def(world: &World, case_id: &str) -> GameCaseDef {
    world
        .games_catalog
        .case(case_id)
        .cloned()
        .unwrap_or_else(|| panic!("case {case_id} exists"))
}

fn clear_events(world: &mut World) {
    let now = world.world_time_ms;
    world.world_events.active_booms.clear();
    for event in &mut world.world_events.events {
        if event.end_at_ms > now {
            event.end_at_ms = now;
        }
    }
    world.world_events.boom_history.clear();
}

#[allow(clippy::too_many_arguments)]
fn setting_query(
    family: Option<GameCaseFamily>,
    rarity: Option<GameCaseRarity>,
    pool_type: Option<PoolType>,
    season_id: Option<&str>,
    event_tag: Option<&str>,
    available: Option<bool>,
    sort: GameCaseSort,
    order: SortOrder,
) -> GameCaseQuery {
    GameCaseQuery {
        family,
        season_id: season_id.map(str::to_owned),
        available,
        rarity,
        pool_type,
        event_tag: event_tag.map(str::to_owned),
        sort,
        order,
    }
}

fn season_rank(world: &World, case_id: &str) -> u32 {
    let def = world.games_catalog.case(case_id).expect("case exists");
    def.season_id
        .as_deref()
        .and_then(|id| world.games_catalog.season(id))
        .map_or(0, |season| season.order)
}

fn assert_case_order(
    world: &World,
    cards: &[engine::games::GameCaseCard],
    sort: GameCaseSort,
    order: SortOrder,
) {
    for pair in cards.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (primary, tie) = match sort {
            GameCaseSort::Rarity => (a.rarity.cmp(&b.rarity), a.id.cmp(&b.id)),
            GameCaseSort::Price => (a.price_cents.cmp(&b.price_cents), a.id.cmp(&b.id)),
            GameCaseSort::Family => (a.family.cmp(&b.family), a.id.cmp(&b.id)),
            GameCaseSort::Name => (a.name.cmp(&b.name), a.id.cmp(&b.id)),
            GameCaseSort::TopChance => (a.top_chance_bps.cmp(&b.top_chance_bps), a.id.cmp(&b.id)),
            GameCaseSort::Season => (
                season_rank(world, &a.id).cmp(&season_rank(world, &b.id)),
                a.id.cmp(&b.id),
            ),
        };
        let expected = match order {
            SortOrder::Asc => primary.then(tie),
            SortOrder::Desc => primary.reverse().then(tie),
        };
        assert_eq!(
            expected,
            std::cmp::Ordering::Less,
            "sort {sort:?} {order:?} violated for {} then {}",
            a.id,
            b.id
        );
    }
}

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

fn assert_no_profile_fields(value: &serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                assert!(
                    !key.contains("favorite") && !key.contains("preference"),
                    "unexpected profile field {key}"
                );
                assert_no_profile_fields(child);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                assert_no_profile_fields(item);
            }
        }
        _ => {}
    }
}

#[test]
fn overview_filters_and_sorts_all_100_cases_with_stable_id_tiebreak() {
    let (world, _profile) = full_world_at(5 * DAY_MS);
    let overview = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview");
    assert!(overview.available);
    assert_eq!(overview.games_version.as_deref(), Some("1.0.0"));
    assert_eq!(overview.case_count, 100);
    assert_eq!(overview.cases.len(), 100);
    let current = overview.current_season.as_ref().expect("current season");
    assert_eq!(current.id, "spring");
    assert_eq!(current.season_number, 0);
    assert_eq!(
        overview.case_of_day.as_deref(),
        Some(
            world
                .games_catalog
                .case_of_day(&world)
                .expect("case of day")
                .as_str()
        )
    );
    let rules = &overview.upgrader_rules;
    assert_eq!(rules.house_edge_bps, 500);
    assert_eq!(rules.max_chance_bps, 8_000);
    assert_eq!(rules.min_raw_chance_bps, 100);
    assert_eq!(rules.max_stake_units, 20);
    assert_eq!(rules.max_plan_steps, 5);
    assert_eq!(rules.presets, vec!["×1.5", "×2", "×5", "×10", "50/50"]);
    let battle = &overview.battle_rules;
    assert_eq!(battle.min_cases, 1);
    assert_eq!(battle.max_cases, 5);
    assert_eq!(battle.min_opponents, 1);
    assert_eq!(battle.max_opponents, 3);
    assert_eq!(battle.modes.len(), 2);

    // Default query: rarity ascending then stable id ascending.
    assert_eq!(
        GameCaseQuery::default(),
        setting_query(
            None,
            None,
            None,
            None,
            None,
            None,
            GameCaseSort::Rarity,
            SortOrder::Asc
        )
    );
    assert_case_order(
        &world,
        &overview.cases,
        GameCaseSort::Rarity,
        SortOrder::Asc,
    );
    let mut ids: Vec<&str> = overview.cases.iter().map(|card| card.id.as_str()).collect();
    ids.sort_unstable();
    let catalog_ids: Vec<&str> = world
        .games_catalog
        .cases()
        .iter()
        .map(|case| case.id.as_str())
        .collect();
    assert_eq!(ids, catalog_ids);
    assert_eq!(ids.len(), 100);

    // No per-profile favorites/preferences fields anywhere in the payload.
    let json = serde_json::to_value(&overview).expect("serialize overview");
    assert_no_profile_fields(&json);

    // Family filter counts.
    let family_counts = [
        (GameCaseFamily::Standard, 24),
        (GameCaseFamily::Seasonal, 20),
        (GameCaseFamily::Chance1, 14),
        (GameCaseFamily::Chance5, 12),
        (GameCaseFamily::Chance10, 12),
        (GameCaseFamily::Coinflip50_50, 8),
        (GameCaseFamily::Ultra0_1, 10),
    ];
    for (family, expected_count) in family_counts {
        let query = GameCaseQuery {
            family: Some(family),
            ..GameCaseQuery::default()
        };
        let filtered = world.games_overview(&query).expect("family overview");
        assert_eq!(filtered.cases.len(), expected_count, "family {family:?}");
        assert!(filtered.cases.iter().all(|card| card.family == family));
    }

    // Standard rarity four-each and exact pool-type mix.
    let standard = world
        .games_overview(&GameCaseQuery {
            family: Some(GameCaseFamily::Standard),
            ..GameCaseQuery::default()
        })
        .expect("standard");
    for rarity in GameCaseRarity::ALL {
        assert_eq!(
            standard
                .cases
                .iter()
                .filter(|card| card.rarity == rarity)
                .count(),
            4,
            "standard rarity {rarity:?}"
        );
    }
    let standard_pools = [
        (PoolType::KnifeOnly, 4),
        (PoolType::GloveOnly, 3),
        (PoolType::StickerOnly, 3),
        (PoolType::AgentOnly, 2),
        (PoolType::CharmOnly, 1),
        (PoolType::WeaponOnly, 6),
        (PoolType::Mixed, 5),
    ];
    for (pool, expected_count) in standard_pools {
        let filtered = world
            .games_overview(&GameCaseQuery {
                family: Some(GameCaseFamily::Standard),
                pool_type: Some(pool),
                ..GameCaseQuery::default()
            })
            .expect("standard pool");
        assert_eq!(filtered.cases.len(), expected_count, "pool {pool:?}");
        assert!(filtered.cases.iter().all(|card| card.pool_type == pool));
    }

    // Rarity, season, event tag and availability filters.
    let rare = world
        .games_overview(&GameCaseQuery {
            rarity: Some(GameCaseRarity::Mythic),
            ..GameCaseQuery::default()
        })
        .expect("rarity");
    assert!(!rare.cases.is_empty());
    assert!(
        rare.cases
            .iter()
            .all(|card| card.rarity == GameCaseRarity::Mythic)
    );

    let spring = world
        .games_overview(&GameCaseQuery {
            season_id: Some("spring".to_string()),
            ..GameCaseQuery::default()
        })
        .expect("spring");
    assert_eq!(spring.cases.len(), 5);
    assert!(
        spring
            .cases
            .iter()
            .all(|card| card.season_id.as_deref() == Some("spring"))
    );

    let event = world
        .games_overview(&GameCaseQuery {
            event_tag: Some("world_event:content_update".to_string()),
            ..GameCaseQuery::default()
        })
        .expect("event");
    assert_eq!(event.cases.len(), 1);
    assert_eq!(event.cases[0].id, "gcase_0029");
    assert!(!event.cases[0].available);
    assert_eq!(
        event.cases[0].unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );

    let available = world
        .games_overview(&GameCaseQuery {
            available: Some(true),
            ..GameCaseQuery::default()
        })
        .expect("available");
    assert!(available.cases.iter().all(|card| card.available));
    assert_eq!(available.cases.len(), 84);
    let unavailable = world
        .games_overview(&GameCaseQuery {
            available: Some(false),
            ..GameCaseQuery::default()
        })
        .expect("unavailable");
    assert!(unavailable.cases.iter().all(|card| !card.available));
    assert_eq!(unavailable.cases.len(), 16);

    // Every sort asc/desc with stable id ascending tie-break.
    for sort in [
        GameCaseSort::Rarity,
        GameCaseSort::Price,
        GameCaseSort::Family,
        GameCaseSort::Name,
        GameCaseSort::TopChance,
        GameCaseSort::Season,
    ] {
        for order in [SortOrder::Asc, SortOrder::Desc] {
            let query = GameCaseQuery {
                sort,
                order,
                ..GameCaseQuery::default()
            };
            let sorted = world.games_overview(&query).expect("sorted overview");
            assert_eq!(sorted.cases.len(), 100);
            assert_case_order(&world, &sorted.cases, sort, order);
        }
    }
}

#[test]
fn case_detail_drop_table_sums_10000_exposes_top_tier_and_live_reference_values() {
    let (world, _profile) = full_world_at(5 * DAY_MS);
    for case_id in [
        "gcase_0001",
        "gcase_0008",
        "gcase_0021",
        "gcase_0029",
        "gcase_0039",
        "gcase_0085",
    ] {
        let def = case_def(&world, case_id);
        let detail = world.game_case_detail(case_id).expect("detail");
        assert_eq!(detail.card.id, def.id);
        assert_eq!(detail.card.name, def.name);
        assert_eq!(detail.card.description, def.description);
        assert_eq!(detail.card.family, def.family);
        assert_eq!(detail.card.rarity, def.rarity);
        assert_eq!(detail.card.pool_type, def.pool_type);
        assert_eq!(detail.card.season_id, def.season_id);
        assert_eq!(detail.card.event_tag, def.event_tag);
        assert_eq!(detail.card.price_cents, def.price_cents);
        assert_eq!(detail.card.top_chance_bps, def.top_chance_bps);
        assert_eq!(detail.card.theme, def.theme);
        assert_eq!(detail.card.tags, def.tags);
        assert_eq!(detail.card.reference_ev_cents, def.reference_ev_cents);
        assert_eq!(detail.card.reference_rtp_bps, def.computed_rtp_bps);
        assert_eq!(detail.card.pricing_source, def.price_basis);
        assert_eq!(detail.card.drop_count, def.drop_table.len());
        assert_eq!(detail.drop_table.len(), def.drop_table.len());

        let prob_sum: i64 = def
            .drop_table
            .iter()
            .map(|entry| entry.probability_bps)
            .sum();
        assert_eq!(prob_sum, 10_000);
        let top_sum: i64 = def
            .drop_table
            .iter()
            .filter(|entry| entry.is_top_tier)
            .map(|entry| entry.probability_bps)
            .sum();
        assert_eq!(top_sum, def.top_chance_bps);
        assert!(def.drop_table.iter().any(|entry| entry.is_top_tier));

        let mut weighted: i128 = 0;
        for (entry, view) in def.drop_table.iter().zip(&detail.drop_table) {
            assert_eq!(view.sku, entry.sku);
            assert_eq!(view.probability_bps, entry.probability_bps);
            assert_eq!(view.is_top_tier, entry.is_top_tier);
            let meta = world.catalog.sku(&entry.sku).expect("catalog sku");
            assert_eq!(view.stackable, meta.stackable);
            assert_eq!(view.category, meta.category);
            assert_eq!(view.rarity, meta.rarity);
            assert!(!view.name.is_empty());
            assert!(!view.image.is_empty());
            let expected_value = engine::games::world_expected_sku_value_cents(&world, &entry.sku)
                .expect("expected value");
            assert_eq!(view.expected_intrinsic_value_cents, expected_value);
            assert_eq!(view.live_intrinsic_value_cents, expected_value);
            weighted += i128::from(entry.probability_bps) * i128::from(expected_value);
        }
        let live_ev = i64::try_from(weighted / 10_000).expect("ev fits");
        assert_eq!(detail.card.live_ev_cents, live_ev);
        let live_rtp =
            i64::try_from(i128::from(live_ev) * 10_000 / i128::from(detail.card.price_cents))
                .expect("rtp fits");
        assert_eq!(detail.card.live_rtp_bps, live_rtp);
    }

    // Detail still returns off-season/event-locked cases with false availability.
    let off_season = world.game_case_detail("gcase_0041").expect("winter detail");
    assert!(!off_season.card.available);
    assert_eq!(
        off_season.card.unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Season)
    );
    let event_locked = world.game_case_detail("gcase_0029").expect("event detail");
    assert!(!event_locked.card.available);
    assert_eq!(
        event_locked.card.unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );

    assert!(matches!(
        world.game_case_detail("gcase_9999"),
        Err(WorldError::GameCaseNotFound(_))
    ));
}

#[test]
fn live_ev_rtp_matches_drop_table_and_missing_price_fails_closed() {
    let (mut world, _profile) = full_world_at(5 * DAY_MS);
    let def = case_def(&world, "gcase_0021");
    let recompute = |world: &World, def: &GameCaseDef| -> (i64, i64, Vec<i64>) {
        let mut weighted: i128 = 0;
        let mut values = Vec::new();
        for entry in &def.drop_table {
            let value = engine::games::world_expected_sku_value_cents(world, &entry.sku)
                .expect("expected value");
            values.push(value);
            weighted += i128::from(entry.probability_bps) * i128::from(value);
        }
        let ev = i64::try_from(weighted / 10_000).expect("ev fits");
        let rtp =
            i64::try_from(i128::from(ev) * 10_000 / i128::from(def.price_cents)).expect("rtp fits");
        (ev, rtp, values)
    };
    let (ev, rtp, values) = recompute(&world, &def);
    let economics = world
        .games_catalog
        .live_case_economics(&world, &def)
        .expect("live economics");
    assert_eq!(economics.live_ev_cents, ev);
    assert_eq!(economics.live_rtp_bps, rtp);
    assert_eq!(economics.reference_ev_cents, def.reference_ev_cents);
    assert_eq!(economics.reference_rtp_bps, def.computed_rtp_bps);
    assert_eq!(economics.price_cents, def.price_cents);
    assert_eq!(economics.pricing_source, def.price_basis);
    let detail = world.game_case_detail("gcase_0021").expect("detail");
    for (view, value) in detail.drop_table.iter().zip(&values) {
        assert_eq!(view.expected_intrinsic_value_cents, *value);
        assert_eq!(view.live_intrinsic_value_cents, *value);
    }

    // Live EV/RTP drifts with the server price source; stored reference fields stay fixed.
    let first = &def.drop_table[0];
    let old_price = world
        .market
        .pricebook_references
        .get(&first.sku)
        .copied()
        .expect("price exists");
    let new_price = old_price.saturating_mul(4).saturating_add(1_000);
    world
        .market
        .pricebook_references
        .insert(first.sku.clone(), new_price);
    let (ev2, rtp2, values2) = recompute(&world, &def);
    assert_ne!(ev2, ev);
    let economics2 = world
        .games_catalog
        .live_case_economics(&world, &def)
        .expect("live economics drift");
    assert_eq!(economics2.live_ev_cents, ev2);
    assert_eq!(economics2.live_rtp_bps, rtp2);
    assert_eq!(economics2.reference_ev_cents, def.reference_ev_cents);
    assert_eq!(economics2.reference_rtp_bps, def.computed_rtp_bps);
    let detail2 = world.game_case_detail("gcase_0021").expect("detail drift");
    assert_eq!(detail2.card.live_ev_cents, ev2);
    assert_eq!(detail2.card.live_rtp_bps, rtp2);
    assert_eq!(detail2.card.reference_ev_cents, def.reference_ev_cents);
    assert_eq!(detail2.card.reference_rtp_bps, def.computed_rtp_bps);
    assert_eq!(detail2.drop_table[0].live_intrinsic_value_cents, values2[0]);

    // Missing one usable reference fails closed without mutation.
    let second = &def.drop_table[1];
    world.market.pricebook_references.remove(&second.sku);
    let before = serde_json::to_value(&world).expect("snapshot value");
    assert!(matches!(
        world.games_catalog.live_case_economics(&world, &def),
        Err(WorldError::GamesUnavailable)
    ));
    assert!(matches!(
        world.game_case_detail("gcase_0021"),
        Err(WorldError::GamesUnavailable)
    ));
    assert!(matches!(
        world.games_overview(&GameCaseQuery::default()),
        Err(WorldError::GamesUnavailable)
    ));
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot value"),
        before,
        "failed reads must not mutate the world"
    );
}

#[test]
fn overview_without_artifact_reports_unavailable() {
    let (world, _) = common::market_world(T0);
    assert!(!world.games_available());
    let overview = world
        .games_overview(&GameCaseQuery::default())
        .expect("unavailable overview");
    assert!(!overview.available);
    assert_eq!(overview.games_version, None);
    assert_eq!(overview.case_count, 0);
    assert_eq!(overview.current_season, None);
    assert_eq!(overview.case_of_day, None);
    assert!(overview.cases.is_empty());
    assert_eq!(overview.upgrader_rules.house_edge_bps, 500);
    assert_eq!(overview.upgrader_rules.max_chance_bps, 8_000);
    assert_eq!(overview.upgrader_rules.min_raw_chance_bps, 100);
    assert_eq!(overview.upgrader_rules.max_stake_units, 20);
    assert_eq!(overview.upgrader_rules.max_plan_steps, 5);
    assert_eq!(overview.battle_rules.min_cases, 1);
    assert_eq!(overview.battle_rules.max_cases, 5);
    assert_eq!(overview.battle_rules.min_opponents, 1);
    assert_eq!(overview.battle_rules.max_opponents, 3);
    assert!(matches!(
        world.game_case_detail("gcase_0001"),
        Err(WorldError::GamesUnavailable)
    ));
    assert!(matches!(
        world.games_catalog.current_season(T0),
        Err(WorldError::GamesUnavailable)
    ));
    assert_eq!(world.games_catalog.case_of_day(&world), None);
}

#[test]
fn open_single_debits_vault_books_house_and_mints_exact_unlocked_sku_with_basis() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);
    let case = case_def(&world, "gcase_0001");
    let balance_before = world.venue_balance(&profile, Wallet::Vault);
    let fees_before = world.vault.house.treasury.fees_cents;
    let ledger_before = world.ledger.len();
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;
    let mib_before = world.mib.total_emitted;
    let notifications_before = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .len();
    let journal_before = world.profile(&profile).expect("profile").journal.len();
    let now_ms = 123_456_789_i64;

    let result = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: None },
            now_ms,
        )
        .expect("single open succeeds");
    assert_eq!(result.serial, serial_before);
    assert_eq!(result.record_id, format!("game_{serial_before:06}"));
    assert_eq!(result.case_id, "gcase_0001");
    assert_eq!(result.qty, 1);
    assert_eq!(result.price_per_open_cents, case.price_cents);
    assert_eq!(result.total_cost_cents, case.price_cents);
    assert_eq!(result.outcomes.len(), 1);
    assert_eq!(world.games.next_serial, serial_before + 1);
    assert_eq!(world.revision, revision_before + 1);
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        balance_before - case.price_cents
    );
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        fees_before + case.price_cents,
        "house fee intake must equal player debit"
    );
    assert_eq!(world.ledger.len(), ledger_before + 1);
    let entry = world.ledger.last().expect("ledger entry");
    assert_eq!(entry.kind, LedgerKind::GameCaseOpen);
    assert_eq!(entry.wallet, Wallet::Vault);
    assert_eq!(entry.profile_id, profile);
    assert_eq!(entry.amount_cents, -case.price_cents);
    assert_eq!(entry.reference.as_deref(), Some(result.record_id.as_str()));
    assert_eq!(entry.at_ms, now_ms);

    let outcome = &result.outcomes[0];
    assert_eq!(outcome.kind, OutcomeKind::Instance);
    let selected = select_case_drop_entry(&case, outcome.roll_bps).expect("roll selects entry");
    assert_eq!(selected.sku, outcome.sku);
    let meta = world.catalog.sku(&outcome.sku).expect("meta");
    assert!(!meta.stackable);
    let instance = world
        .inventory
        .instances
        .get(&outcome.item_id)
        .expect("instance minted");
    assert_eq!(instance.owner_id, profile);
    assert_eq!(instance.sku, outcome.sku);
    assert_eq!(instance.cost_basis_cents, case.price_cents);
    assert_eq!(instance.source, "game_case");
    assert!(!instance.promo_purchase);
    assert_eq!(instance.lock_kind, None);
    assert!(instance.unlock_at_ms.is_none());
    assert!(instance.stickers.is_empty());
    assert_eq!(
        instance.float_micro,
        outcome.float_micro.expect("unique float")
    );
    assert_eq!(instance.pattern_tier, outcome.pattern_tier);
    assert_eq!(instance.pattern_seed, outcome.pattern_seed);
    let seed = outcome.pattern_seed.expect("pattern seed");
    let (expected_tier, _label) = pattern_for_catalog(&world.catalog, &outcome.sku, seed);
    assert_eq!(outcome.pattern_tier, expected_tier);
    assert_eq!(instance.pattern_tier, expected_tier);
    if world.sku_is_provenance_eligible(&outcome.sku) {
        assert!(
            instance
                .provenance
                .entries
                .iter()
                .any(|entry| entry.kind == "game_case")
        );
    } else {
        assert!(instance.provenance.entries.is_empty());
    }
    assert!(world.mib.total_emitted > mib_before);
    let intrinsic = engine::games::world_intrinsic_instance_value_cents(&world, instance);
    assert_eq!(outcome.estimated_value_cents, intrinsic);
    assert_eq!(result.total_estimated_value_cents, intrinsic);
    assert_eq!(result.best_value_cents, intrinsic);

    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.stats.cases_opened, 1);
    assert_eq!(games_profile.stats.case_open_requests, 1);
    assert_eq!(games_profile.stats.case_spend_cents, case.price_cents);
    assert_eq!(games_profile.stats.case_prize_value_cents, intrinsic);
    assert_eq!(games_profile.stats.knife_only_cases_opened, 1);
    assert_eq!(
        games_profile.stats.family_counts[GameCaseFamily::Standard.index()],
        1
    );
    assert_eq!(
        games_profile.stats.pool_type_counts[PoolType::KnifeOnly.index()],
        1
    );
    assert_eq!(games_profile.season.cases_opened, 1);
    assert_eq!(games_profile.season.knife_only_cases_opened, 1);
    assert_eq!(games_profile.season.xp, 1);
    assert_eq!(games_profile.season.xp_at_ms, world.world_time_ms);
    assert_eq!(games_profile.history.len(), 1);
    match &games_profile.history[0] {
        engine::games::GameRecord::CaseOpen {
            id,
            serial,
            at_ms,
            world_time_ms,
            case_id,
            family,
            rarity,
            pool_type,
            qty,
            price_per_open_cents,
            total_cost_cents,
            outcomes,
            total_estimated_value_cents,
            best_value_cents,
            big_pull_count,
        } => {
            assert_eq!(id, &result.record_id);
            assert_eq!(*serial, result.serial);
            assert_eq!(*at_ms, now_ms);
            assert_eq!(*world_time_ms, world.world_time_ms);
            assert_eq!(case_id, "gcase_0001");
            assert_eq!(*family, case.family);
            assert_eq!(*rarity, case.rarity);
            assert_eq!(*pool_type, case.pool_type);
            assert_eq!(*qty, 1);
            assert_eq!(*price_per_open_cents, case.price_cents);
            assert_eq!(*total_cost_cents, case.price_cents);
            assert_eq!(outcomes.len(), 1);
            // Compact persisted outcomes intentionally omit derived display_name.
            assert_eq!(
                outcomes[0],
                engine::games::CompactOutcome::from_wire(outcome)
            );
            assert_eq!(*total_estimated_value_cents, intrinsic);
            assert_eq!(*best_value_cents, intrinsic);
            assert_eq!(*big_pull_count, result.big_pull_count);
        }
        other => panic!("unexpected record {other:?}"),
    }

    let profile_obj = world.profile(&profile).expect("profile");
    assert_eq!(profile_obj.notifications.len(), notifications_before + 1);
    let notification = profile_obj.notifications.last().expect("notification");
    assert_eq!(notification.kind, "game_case_open");
    assert_eq!(notification.at_ms, now_ms);
    assert_eq!(notification.world_time_ms, world.world_time_ms);
    let text = format!("{} {}", notification.title, notification.message);
    assert!(text.contains(&case.name));
    assert!(text.contains(&domain::format_usd_cents(case.price_cents)));
    assert!(!text.contains("gcase_0001"));
    assert!(!text.to_ascii_lowercase().contains("cents"));
    assert_eq!(profile_obj.journal.len(), journal_before + 1);
    let journal = profile_obj.journal.last().expect("journal");
    assert_eq!(journal.kind, "game_case_open");
    assert!(journal.text.contains(&case.name));
    assert!(!journal.text.contains("gcase_0001"));
    assert!(!journal.text.to_ascii_lowercase().contains("cents"));
}

#[test]
fn insufficient_funds_qty_0_qty_101_unknown_and_locked_cases_leave_world_byte_identical() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);
    let case = case_def(&world, "gcase_0001");
    let available = case.price_cents * 2 - 1;
    world
        .profile_mut(&profile)
        .expect("profile")
        .balances
        .vault_cents = available;
    let baseline = serde_json::to_value(&world).expect("baseline");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;

    let err = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(2) },
            999,
        )
        .expect_err("insufficient funds rejected");
    match err {
        WorldError::InsufficientFunds {
            required_cents,
            available_cents,
        } => {
            assert_eq!(required_cents, case.price_cents * 2);
            assert_eq!(available_cents, available);
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert_eq!(serde_json::to_value(&world).expect("after"), baseline);

    for qty in [0_u32, 101] {
        let err = world
            .open_game_cases(
                &profile,
                "gcase_0001",
                &OpenGameCasesRequest { qty: Some(qty) },
                999,
            )
            .expect_err("qty bounds rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)));
        assert_eq!(serde_json::to_value(&world).expect("after"), baseline);
    }

    let err = world
        .open_game_cases(
            &profile,
            "gcase_9999",
            &OpenGameCasesRequest { qty: Some(1) },
            999,
        )
        .expect_err("unknown case rejected");
    assert!(matches!(err, WorldError::GameCaseNotFound(_)));
    assert_eq!(serde_json::to_value(&world).expect("after"), baseline);

    // Off-season seasonal case (winter in spring).
    let balance = world
        .profile_mut(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    world
        .profile_mut(&profile)
        .expect("profile")
        .balances
        .vault_cents = balance.max(100_000_000);
    let baseline_funded = serde_json::to_value(&world).expect("baseline funded");
    let err = world
        .open_game_cases(
            &profile,
            "gcase_0041",
            &OpenGameCasesRequest { qty: Some(1) },
            999,
        )
        .expect_err("off-season case rejected");
    assert!(matches!(err, WorldError::GameCaseUnavailableSeason(_)));
    assert_eq!(
        serde_json::to_value(&world).expect("after"),
        baseline_funded
    );

    // Event-gated in-season case without active matching event.
    let err = world
        .open_game_cases(
            &profile,
            "gcase_0029",
            &OpenGameCasesRequest { qty: Some(1) },
            999,
        )
        .expect_err("event-gated case rejected");
    assert!(matches!(err, WorldError::GameCaseUnavailableEvent(_)));
    assert_eq!(
        serde_json::to_value(&world).expect("after"),
        baseline_funded
    );
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);

    // Availability uses world.world_time_ms, not the real now_ms argument.
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("event triggers");
    let far_future_now = world.world_time_ms + 365 * DAY_MS;
    let result = world
        .open_game_cases(
            &profile,
            "gcase_0029",
            &OpenGameCasesRequest { qty: Some(1) },
            far_future_now,
        )
        .expect("active event case opens using world time");
    assert_eq!(result.qty, 1);
    assert_eq!(result.outcomes.len(), 1);
    let entry = world.ledger.last().expect("ledger entry");
    assert_eq!(entry.at_ms, far_future_now);
    match &world
        .games
        .profile(&profile)
        .expect("games profile")
        .history[0]
    {
        engine::games::GameRecord::CaseOpen { world_time_ms, .. } => {
            assert_eq!(*world_time_ms, world.world_time_ms);
        }
        other => panic!("unexpected record {other:?}"),
    }

    // Curated world without a games artifact fails closed unchanged.
    let (mut curated, _catalog) = common::market_world(T0);
    let curated_profile = curated
        .create_profile("No Games", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    curated
        .profile_mut(&curated_profile)
        .expect("profile")
        .balances
        .vault_cents = 100_000_000;
    let curated_before = serde_json::to_value(&curated).expect("curated baseline");
    let err = curated
        .open_game_cases(
            &curated_profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            T0,
        )
        .expect_err("games unavailable");
    assert!(matches!(err, WorldError::GamesUnavailable));
    assert_eq!(
        serde_json::to_value(&curated).expect("curated after"),
        curated_before
    );
}

#[test]
fn drop_roll_boundaries_map_to_first_cumulative_strictly_greater() {
    let (world, _profile) = full_world_at(T0);
    let mut temp = case_def(&world, "gcase_0021");
    temp.drop_table = vec![
        GameDropEntry {
            sku: "first".to_string(),
            probability_bps: 500,
            is_top_tier: false,
        },
        GameDropEntry {
            sku: "second".to_string(),
            probability_bps: 9_500,
            is_top_tier: true,
        },
    ];
    assert_eq!(select_case_drop_entry(&temp, 0).expect("0").sku, "first");
    assert_eq!(
        select_case_drop_entry(&temp, 499).expect("499").sku,
        "first"
    );
    assert_eq!(
        select_case_drop_entry(&temp, 500).expect("500").sku,
        "second"
    );
    assert_eq!(
        select_case_drop_entry(&temp, 9_999).expect("9999").sku,
        "second"
    );
    for roll in [-1, 10_000, 123_456] {
        assert!(matches!(
            select_case_drop_entry(&temp, roll),
            Err(WorldError::InvalidGameRequest(_))
        ));
    }

    // Empty, short and non-positive tables are invalid.
    let mut empty = temp.clone();
    empty.drop_table.clear();
    assert!(matches!(
        select_case_drop_entry(&empty, 0),
        Err(WorldError::InvalidGameRequest(_))
    ));
    let mut short = temp.clone();
    short.drop_table[1].probability_bps = 9_000;
    assert!(matches!(
        select_case_drop_entry(&short, 9_999),
        Err(WorldError::InvalidGameRequest(_))
    ));
    let mut zero_prob = temp.clone();
    zero_prob.drop_table[0].probability_bps = 0;
    assert!(matches!(
        select_case_drop_entry(&zero_prob, 0),
        Err(WorldError::InvalidGameRequest(_))
    ));
    let mut negative = temp.clone();
    negative.drop_table[0].probability_bps = -1;
    assert!(matches!(
        select_case_drop_entry(&negative, 0),
        Err(WorldError::InvalidGameRequest(_))
    ));

    // Real table: every cumulative boundary maps to the first entry whose
    // cumulative tail strictly exceeds the roll.
    let real = case_def(&world, "gcase_0021");
    let mut cumulative = 0_i64;
    for (index, entry) in real.drop_table.iter().enumerate() {
        cumulative += entry.probability_bps;
        assert_eq!(
            select_case_drop_entry(&real, cumulative - 1)
                .expect("boundary hit")
                .sku,
            entry.sku,
            "entry {index}"
        );
        if cumulative < 10_000 {
            assert_eq!(
                select_case_drop_entry(&real, cumulative).expect("next").sku,
                real.drop_table[index + 1].sku,
                "next entry after {index}"
            );
        }
    }
}

#[test]
fn profile_retired_blocks_open() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);
    let other = world
        .create_profile("Other Player", Difficulty::Standard, None, 5 * DAY_MS)
        .expect("second profile")
        .id;
    world
        .retire_profile(&profile, 5 * DAY_MS + 1_000)
        .expect("retire");
    let before = serde_json::to_value(&world).expect("baseline");
    let err = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            5 * DAY_MS + 2_000,
        )
        .expect_err("retired profile rejected");
    assert!(matches!(err, WorldError::ProfileRetired));
    assert_eq!(serde_json::to_value(&world).expect("after"), before);

    let err = world
        .open_game_cases(
            "p_9999",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            5 * DAY_MS + 2_000,
        )
        .expect_err("unknown profile rejected");
    assert!(matches!(err, WorldError::ProfileNotFound));
    assert_eq!(serde_json::to_value(&world).expect("after"), before);

    // Active second profile still works.
    let result = world
        .open_game_cases(
            &other,
            "gcase_0001",
            &OpenGameCasesRequest::default(),
            5 * DAY_MS + 2_000,
        )
        .expect("active profile opens");
    assert_eq!(result.qty, 1);
}

fn souvenir_only_sku() -> String {
    let (catalog, _, _, _) = full_data();
    let base = catalog
        .base_items
        .iter()
        .find(|base| base.souvenir_only)
        .expect("souvenir-only base");
    catalog
        .skus
        .iter()
        .find(|sku| sku.base_id == base.id)
        .expect("souvenir-only SKU")
        .id
        .clone()
}

#[test]
fn open_game_case_runtime_guard_rejects_souvenir_only_drop_sku() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let souvenir = souvenir_only_sku();
    let (_, _, _, artifact) = full_data();
    let mut artifact = artifact.clone();
    let case = artifact
        .cases
        .iter_mut()
        .find(|case| case.season_id.is_none() && case.event_tag.is_none())
        .expect("unconditional standard case");
    let old_sku = std::mem::replace(&mut case.drop_table[0].sku, souvenir.clone());
    for hero in &mut case.theme.hero_skus {
        if *hero == old_sku {
            *hero = souvenir.clone();
        }
    }
    case.drop_table.sort_by(|left, right| {
        right
            .probability_bps
            .cmp(&left.probability_bps)
            .then_with(|| left.sku.cmp(&right.sku))
    });
    let case_id = case.id.clone();
    world
        .attach_games_catalog(artifact)
        .expect("games artifact attaches");
    let before = serde_json::to_value(&world).expect("before");
    let err = world
        .open_game_cases(
            &profile,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            5 * DAY_MS,
        )
        .expect_err("souvenir-only drop SKU rejected");
    assert!(
        matches!(err, WorldError::InvalidGameRequest(ref message) if message.contains("souvenir-only")),
        "unexpected error: {err:?}"
    );
    assert_eq!(serde_json::to_value(&world).expect("after"), before);
}

#[test]
fn game_prize_mint_guard_rejects_souvenir_only_without_mutation() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let souvenir = souvenir_only_sku();
    let before = serde_json::to_value(&world).expect("before");
    let err = engine::games::mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        &souvenir,
        100,
        "game_case",
        "game_case",
        "test",
        None,
        false,
        None,
    )
    .expect_err("souvenir-only prize rejected");
    assert!(
        matches!(err, WorldError::InvalidGameRequest(ref message) if message.contains("souvenir-only")),
        "unexpected error: {err:?}"
    );
    assert_eq!(serde_json::to_value(&world).expect("after"), before);
}

#[test]
fn games_eligibility_favorites_and_cleanup_reject_non_tradable_targets() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let (catalog, _, _, _) = full_data();
    let souvenir = catalog
        .skus
        .iter()
        .find(|sku| {
            catalog
                .base_items
                .iter()
                .any(|base| base.id == sku.base_id && base.souvenir_only)
                && world.market.pricebook_references.contains_key(&sku.id)
        })
        .expect("priced souvenir-only SKU")
        .id
        .clone();
    let valid_target = "sticker-34_stack";
    let collectible = "collectible-5110_stack";
    assert!(
        world.market.pricebook_references.contains_key(valid_target),
        "sticker-34_stack has a live reference price"
    );
    assert!(
        world.market.pricebook_references.contains_key(collectible),
        "collectible-5110_stack has a live PriceBook reference"
    );
    assert!(
        !engine::games::is_games_eligible_sku(&world, &souvenir),
        "souvenir-only SKU is never a game target"
    );
    assert!(
        !engine::games::is_games_eligible_sku(&world, collectible),
        "non-tradable collectible is not an Upgrader target/favorite"
    );
    assert!(
        engine::games::is_games_eligible_sku(&world, valid_target),
        "ordinary priced sticker remains eligible"
    );
    let before_patch = serde_json::to_value(&world).expect("before patch");
    for rejected in [souvenir.clone(), collectible.to_string()] {
        let err = world
            .update_game_preferences(
                &profile,
                &engine::games::GamePreferencesPatch {
                    favorite_target_skus: Some(vec![rejected]),
                    ..engine::games::GamePreferencesPatch::default()
                },
            )
            .expect_err("non-eligible favorite rejected");
        assert!(
            matches!(err, WorldError::InvalidGamePreferences(_)),
            "unexpected error: {err:?}"
        );
        assert_eq!(
            serde_json::to_value(&world).expect("after rejected patch"),
            before_patch
        );
    }

    // The non-tradable collectible may still be delivered as a passive game
    // prize reward (policy: valid game reward, never an Upgrader stake/target).
    let prize = engine::games::mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        collectible,
        65,
        "game_case",
        "game_case",
        "collectible reward",
        None,
        false,
        None,
    )
    .expect("non-tradable collectible remains a valid game prize reward");
    assert_eq!(prize.kind, OutcomeKind::Stack);
    assert_eq!(prize.sku, collectible);
    let reward_stack = world
        .inventory
        .stacks
        .get(&prize.item_id)
        .expect("prize stack minted");
    assert!(!world.is_sku_tradable(&reward_stack.sku));
    // Remove the reward before snapshot validation/cleanup assertions.
    world.inventory.stacks.remove(&prize.item_id);

    // Legacy stored favorites: validation rejects them until cleanup drops them.
    world
        .games
        .profiles
        .entry(profile.clone())
        .or_default()
        .preferences
        .favorite_target_skus = vec![
        souvenir.clone(),
        collectible.to_string(),
        valid_target.to_string(),
    ];
    let stale = world.clone();
    let err = stale
        .validate_against_catalog(catalog)
        .expect_err("stale non-eligible favorites rejected by validation");
    assert!(err.to_string().contains("favorite"), "{err}");
    let stats = world.sanitize_non_tradable_state();
    assert_eq!(stats.removed_game_favorite_targets, 2);
    assert_eq!(
        world.games.profiles[&profile]
            .preferences
            .favorite_target_skus,
        vec![valid_target.to_string()]
    );
    world
        .validate_against_catalog(catalog)
        .expect("cleaned world validates");
    let snapshot_once = serde_json::to_value(&world).expect("snapshot once");
    let second = world.sanitize_non_tradable_state();
    assert_eq!(second.removed_game_favorite_targets, 0);
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after second pass"),
        snapshot_once
    );
}

#[test]
fn open_request_defaults_and_denies_unknown_fields() {
    let default_request: OpenGameCasesRequest =
        serde_json::from_str("{}").expect("empty request defaults");
    assert_eq!(default_request.qty, None);
    let null_qty: OpenGameCasesRequest =
        serde_json::from_str(r#"{"qty":null}"#).expect("null qty defaults");
    assert_eq!(null_qty.qty, None);
    let qty: OpenGameCasesRequest = serde_json::from_str(r#"{"qty":7}"#).expect("qty parses");
    assert_eq!(qty.qty, Some(7));
    assert!(
        serde_json::from_str::<OpenGameCasesRequest>(r#"{"qty":1,"extra":true}"#).is_err(),
        "unknown fields must be rejected"
    );
    assert!(
        serde_json::from_str::<OpenGameCasesRequest>(r#"{"qty":"1"}"#).is_err(),
        "wrong qty type must be rejected"
    );
}
