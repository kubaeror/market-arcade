//! Engine event-tagged game case availability, Case of the Day stability,
//! availability floors and locked execute rejection tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{
    GAME_EVENT_MIN_DURATION_MS, GAME_MIN_ALWAYS_PURCHASABLE, GameCaseDef, GameCaseFamily,
    GamesArtifact, parse_games_artifact, validate_games_event_tags,
};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::games::{CaseUnavailableReason, GameCaseQuery, OpenGameCasesRequest};
use engine::progression::time::DAY_MS;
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
            std::fs::read_to_string(dir.join("pricebook.json")).expect("full pricebook read");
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
        .create_profile("Events Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn clear_events_at(world: &mut World, now_ms: i64) {
    world.world_events.active_booms.clear();
    world.world_events.events.clear();
    world.world_events.boom_history.clear();
    world.world_time_ms = now_ms;
}

fn case_def(world: &World, case_id: &str) -> GameCaseDef {
    world
        .games_catalog
        .case(case_id)
        .cloned()
        .unwrap_or_else(|| panic!("case {case_id} exists"))
}

fn open(world: &mut World, profile: &str, case_id: &str, now_ms: i64) -> Result<(), WorldError> {
    world
        .open_game_cases(
            profile,
            case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            now_ms,
        )
        .map(|_| ())
}

#[test]
fn event_tagged_cases_are_exactly_four_long_lived_and_one_per_season() {
    let (_, content, _, artifact) = full_data();
    let tagged: Vec<&GameCaseDef> = artifact
        .cases
        .iter()
        .filter(|case| case.event_tag.is_some())
        .collect();
    assert_eq!(
        tagged.len(),
        4,
        "blueprint has exactly four event-tagged cases"
    );
    let mut per_season: BTreeMap<&str, usize> = BTreeMap::new();
    for case in &tagged {
        assert_eq!(case.family, GameCaseFamily::Seasonal);
        let season = case.season_id.as_deref().expect("seasonal event case");
        *per_season.entry(season).or_insert(0) += 1;
        let tag = case.event_tag.as_deref().expect("event tag");
        assert!(
            tag.starts_with("world_event:") || tag.starts_with("boom:"),
            "unexpected event tag {tag}"
        );
    }
    assert!(per_season.values().all(|count| *count <= 1));
    assert_eq!(per_season.len(), 4);
    let policy = domain::games::event_tag_policy(content).expect("event tag policy");
    assert!(
        policy
            .allowed
            .values()
            .all(|duration| *duration >= GAME_EVENT_MIN_DURATION_MS)
    );
    validate_games_event_tags(artifact, &policy).expect("artifact event tags valid");

    // Validation rejects short and malformed event tags.
    let mut short = artifact.clone();
    let short_case = short
        .cases
        .iter_mut()
        .find(|case| case.event_tag.is_some())
        .expect("tagged case");
    short_case.event_tag = Some("world_event:weekly_reset".to_string());
    assert!(validate_games_event_tags(&short, &policy).is_err());

    let mut malformed = artifact.clone();
    let malformed_case = malformed
        .cases
        .iter_mut()
        .find(|case| case.event_tag.is_some())
        .expect("tagged case");
    malformed_case.event_tag = Some("world_event:".to_string());
    assert!(validate_games_event_tags(&malformed, &policy).is_err());
}

#[test]
fn event_cases_availability_uses_active_world_events_and_booms_at_world_time() {
    let (mut world, _profile) = full_world_at(5 * DAY_MS);
    clear_events_at(&mut world, 5 * DAY_MS);
    let content_case = case_def(&world, "gcase_0029");
    assert_eq!(
        content_case.event_tag.as_deref(),
        Some("world_event:content_update")
    );
    assert_eq!(content_case.season_id.as_deref(), Some("spring"));
    let locked = world.games_catalog.case_availability(&world, &content_case);
    assert!(!locked.available);
    assert_eq!(locked.reason, Some(CaseUnavailableReason::Event));

    // Wrong kind stays locked.
    world
        .trigger_event_template("major", "test", world.world_time_ms)
        .expect("major triggers");
    assert!(
        !world
            .games_catalog
            .case_availability(&world, &content_case)
            .available
    );

    // Matching active event unlocks at world_time_ms.
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("content update triggers");
    assert!(
        world
            .world_events
            .has_active_kind("content_update", world.world_time_ms)
    );
    let open = world.games_catalog.case_availability(&world, &content_case);
    assert!(open.available);
    assert_eq!(open.reason, None);

    // Ending event relocks at world_time_ms.
    for event in &mut world.world_events.events {
        if event.kind == "content_update" {
            event.end_at_ms = world.world_time_ms;
        }
    }
    let ended = world.games_catalog.case_availability(&world, &content_case);
    assert!(!ended.available);
    assert_eq!(ended.reason, Some(CaseUnavailableReason::Event));

    // Boom-tagged case uses active boom kinds at world_time_ms.
    let autumn_time = (60 + 5) * DAY_MS;
    clear_events_at(&mut world, autumn_time);
    let boom_case = case_def(&world, "gcase_0039");
    assert_eq!(boom_case.event_tag.as_deref(), Some("boom:rifle_meta_boom"));
    assert_eq!(
        world
            .games_catalog
            .case_availability(&world, &boom_case)
            .reason,
        Some(CaseUnavailableReason::Event)
    );
    world
        .trigger_boom_template("rifle_meta_boom", "test", autumn_time)
        .expect("boom triggers");
    assert!(
        world
            .active_boom_kinds_at(autumn_time)
            .iter()
            .any(|kind| kind == "rifle_meta_boom")
    );
    assert!(
        world
            .games_catalog
            .case_availability(&world, &boom_case)
            .available
    );
    let boom_end = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "rifle_meta_boom")
        .map(|boom| boom.ends_at_ms)
        .expect("boom runtime");
    world.world_time_ms = boom_end;
    let ended = world.games_catalog.case_availability(&world, &boom_case);
    assert!(!ended.available);
    assert_eq!(ended.reason, Some(CaseUnavailableReason::Event));
}

#[test]
fn execute_rejects_off_season_and_event_locked_cases_without_mutation() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events_at(&mut world, 5 * DAY_MS);

    // Off-season summer event case reports season error and does not mutate.
    let _ = case_def(&world, "gcase_0034");
    let snapshot = serde_json::to_value(&world).expect("snapshot");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;
    let err = open(&mut world, &profile, "gcase_0034", T0).expect_err("off-season rejected");
    assert!(matches!(err, WorldError::GameCaseUnavailableSeason(_)));
    assert_eq!(serde_json::to_value(&world).expect("snapshot"), snapshot);
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);

    // Off-season even while its matching event is active still reports season.
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("content update triggers");
    world.world_time_ms = 35 * DAY_MS;
    let off = world
        .games_catalog
        .case_availability(&world, &case_def(&world, "gcase_0029"));
    assert_eq!(off.reason, Some(CaseUnavailableReason::Season));

    // In-season event-locked case rejects with event error and no mutation.
    world.world_time_ms = 5 * DAY_MS;
    clear_events_at(&mut world, 5 * DAY_MS);
    let snapshot = serde_json::to_value(&world).expect("snapshot");
    let err = open(&mut world, &profile, "gcase_0029", T0).expect_err("event locked rejected");
    assert!(matches!(err, WorldError::GameCaseUnavailableEvent(_)));
    assert_eq!(serde_json::to_value(&world).expect("snapshot"), snapshot);

    // Activating the matching event permits execution after revalidation.
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("content update triggers");
    open(&mut world, &profile, "gcase_0029", T0).expect("event case opens");
}

#[test]
fn case_of_day_is_stable_across_event_transitions_and_never_event_gated() {
    let (mut world, _profile) = full_world_at(5 * DAY_MS);
    clear_events_at(&mut world, 5 * DAY_MS);
    let before = world
        .games_catalog
        .case_of_day(&world)
        .expect("case of day");
    let before_def = case_def(&world, &before);
    assert_eq!(before_def.event_tag, None);
    assert_eq!(before_def.season_id, None);

    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("event triggers");
    assert_eq!(
        world.games_catalog.case_of_day(&world).as_deref(),
        Some(before.as_str())
    );

    world
        .trigger_boom_template("knife_glove_fever", "test", world.world_time_ms)
        .expect("boom triggers");
    assert_eq!(
        world.games_catalog.case_of_day(&world).as_deref(),
        Some(before.as_str())
    );
    let overview = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview");
    assert_eq!(overview.case_of_day.as_deref(), Some(before.as_str()));
    let picked = overview
        .cases
        .iter()
        .find(|case| case.id == before)
        .expect("picked case");
    assert!(!picked.available || picked.event_tag.is_none());
    assert!(picked.event_tag.is_none());
}

#[test]
fn always_purchasable_at_least_80_and_non_event_cases_unaffected_by_events() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events_at(&mut world, 5 * DAY_MS);
    let all_cases: Vec<GameCaseDef> = world.games_catalog.cases().to_vec();
    for season_number in 0..4_u64 {
        for offset_day in [0_u64, 15, 29] {
            let day = season_number * 30 + offset_day;
            let now = i64::try_from(day).expect("day") * DAY_MS + 1_234;
            clear_events_at(&mut world, now);
            let available = all_cases
                .iter()
                .filter(|case| {
                    world
                        .games_catalog
                        .case_availability(&world, case)
                        .available
                })
                .count();
            assert!(
                available >= GAME_MIN_ALWAYS_PURCHASABLE,
                "season {season_number} day {offset_day} has {available} available"
            );
            assert_eq!(available, 84);
        }
    }

    // Standard non-event case stays purchasable before/after event changes.
    clear_events_at(&mut world, 5 * DAY_MS);
    let standard = case_def(&world, "gcase_0015");
    assert_eq!(standard.event_tag, None);
    assert!(
        world
            .games_catalog
            .case_availability(&world, &standard)
            .available
    );
    open(&mut world, &profile, "gcase_0015", T0).expect("standard opens before");
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("event triggers");
    world
        .trigger_boom_template("knife_glove_fever", "test", world.world_time_ms)
        .expect("boom triggers");
    let after_av = world.games_catalog.case_availability(&world, &standard);
    assert!(after_av.available);
    assert_eq!(after_av.reason, None);
    open(&mut world, &profile, "gcase_0015", T0 + 1).expect("standard opens after events");
}
