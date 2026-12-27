//! Games snapshot compatibility, legacy golden fixture and World catalog tests.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use domain::enums::Difficulty;
use domain::games::{BattleMode, GameCaseFamily, GameCaseRarity, PoolType};
use engine::WorldError;
use engine::games::{
    BotGameStats, CompactOutcome, GameFeedEntry, GameRecord, GamesCatalog, GamesPreferences,
    GamesState, OutcomeKind, ProfileGameStats, ProfileGamesState, SeasonProgress,
};
use engine::world::{WORLD_SCHEMA_VERSION, World, migrate_snapshot};
use serde_json::{Value, json};

mod common;

const T0: i64 = 1_700_006_400_000;

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/snapshots")
        .join(name)
}

fn load_fixture(name: &str) -> Value {
    let text = fs::read_to_string(fixture_path(name))
        .unwrap_or_else(|err| panic!("read fixture {name}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse fixture {name}: {err}"))
}

fn sample_outcome() -> CompactOutcome {
    CompactOutcome {
        kind: OutcomeKind::Instance,
        item_id: "inst_000001".to_string(),
        sku: "skin-24736fc09703_fn_normal".to_string(),
        estimated_value_cents: 1_250,
        roll_bps: 777,
        float_micro: Some(123_456),
        pattern_tier: Some("ruby".to_string()),
        pattern_seed: Some(42),
    }
}

fn sample_record(id: &str, serial: u64) -> GameRecord {
    GameRecord::CaseOpen {
        id: id.to_string(),
        serial,
        at_ms: T0 + 5,
        world_time_ms: T0,
        case_id: "gcase_0001".to_string(),
        family: GameCaseFamily::Standard,
        rarity: GameCaseRarity::Common,
        pool_type: PoolType::Mixed,
        qty: 1,
        price_per_open_cents: 100,
        total_cost_cents: 100,
        outcomes: vec![sample_outcome()],
        total_estimated_value_cents: 1_250,
        best_value_cents: 1_250,
        big_pull_count: 0,
    }
}

fn sample_state(profile_id: &str) -> GamesState {
    let mut profiles = BTreeMap::new();
    profiles.insert(
        profile_id.to_string(),
        ProfileGamesState {
            history: vec![sample_record("game_000001", 1)],
            stats: ProfileGameStats {
                cases_opened: 1,
                case_open_requests: 1,
                case_spend_cents: 100,
                case_prize_value_cents: 1_250,
                largest_single_pull_value_cents: 1_250,
                largest_single_pull_at_ms: T0,
                family_counts: [1, 0, 0, 0, 0, 0, 0],
                pool_type_counts: [0, 0, 0, 0, 0, 0, 1],
                ..ProfileGameStats::default()
            },
            preferences: GamesPreferences {
                favorite_case_ids: vec!["gcase_0001".to_string()],
                favorite_target_skus: vec!["skin-24736fc09703_fn_normal".to_string()],
                instant_resolve: true,
                default_battle_mode: BattleMode::Highest,
                auto_sell_threshold_cents: Some(500),
            },
            season: SeasonProgress {
                season_number: 0,
                season_index: 0,
                xp: 1,
                cases_opened: 1,
                largest_pull_value_cents: 1_250,
                largest_pull_at_ms: T0,
                xp_at_ms: T0,
                ..SeasonProgress::default()
            },
            achievements: BTreeMap::from([("games_first_case".to_string(), T0)]),
            titles: BTreeMap::from([("game_tier_1".to_string(), T0)]),
        },
    );
    let feed = GameFeedEntry {
        id: "feed_1".to_string(),
        at_ms: T0,
        world_time_ms: T0,
        kind: "case_open".to_string(),
        actor_id: profile_id.to_string(),
        actor_kind: "profile".to_string(),
        actor_name: "Alice".to_string(),
        case_id: Some("gcase_0001".to_string()),
        case_rarity: Some(GameCaseRarity::Common),
        pool_type: Some(PoolType::Mixed),
        sku: Some("skin-24736fc09703_fn_normal".to_string()),
        value_cents: 1_250,
        mode: None,
        big_pull: false,
    };
    let bot = BotGameStats {
        bot_id: "bot_1".to_string(),
        battles_played: 1,
        battle_wins: 1,
        underdog_wins: 0,
        last_battle_win_at_ms: T0,
        last_underdog_win_at_ms: 0,
        season_number: 0,
        season_battles_played: 1,
        season_battle_wins: 1,
        season_underdog_wins: 0,
        season_last_battle_win_at_ms: T0,
        season_last_underdog_win_at_ms: 0,
    };
    GamesState {
        next_serial: 2,
        profiles,
        feed: vec![feed],
        bot_stats: BTreeMap::from([("bot_1".to_string(), bot)]),
        npc_actors: BTreeMap::new(),
    }
}

#[test]
fn legacy_v1_golden_fixture_roundtrips_byte_identically_without_games_field() {
    let text = fs::read_to_string(fixture_path("v2_current.json")).expect("read fixture");
    let value = load_fixture("v2_current.json");
    assert_eq!(value["schema_version"], json!(WORLD_SCHEMA_VERSION));
    let migrated = migrate_snapshot(value.clone()).expect("migrate fixture");
    let world = World::from_snapshot_value(migrated).expect("decode fixture");
    assert!(world.games.is_empty());
    assert_eq!(world.games, GamesState::default());
    assert!(!world.games_available());
    assert!(world.games_artifact().is_none());

    let serialized = world.to_snapshot_value().expect("serialize world");
    assert_eq!(serialized, value);
    let canonical = serde_json::to_string(&serialized).expect("canonical json");
    let fixture_canonical = serde_json::to_string(&value).expect("fixture json");
    assert_eq!(
        canonical, fixture_canonical,
        "canonical snapshot bytes differ"
    );
    let pretty = format!(
        "{}\n",
        serde_json::to_string_pretty(&serialized).expect("pretty json")
    );
    assert_eq!(
        pretty, text,
        "pretty golden fixture bytes must stay identical"
    );
    let object = serialized.as_object().expect("snapshot object");
    assert!(!object.contains_key("games"));
    assert!(!object.contains_key("games_catalog"));
}

#[test]
fn legacy_minimal_snapshot_decodes_empty_games_state() {
    let value = load_fixture("legacy_v1_minimal.json");
    let migrated = migrate_snapshot(value.clone()).expect("legacy v1 migrates");
    let world = World::from_snapshot_value(migrated).expect("decode legacy fixture");
    assert_eq!(world.games, GamesState::default());
    assert!(world.games.is_empty());
    assert_eq!(world.games.next_serial, 1);
    assert!(!world.games_available());
    assert!(world.games_catalog.artifact().is_none());
    assert!(world.games_catalog.cases().is_empty());

    let serialized = world.to_snapshot_value().expect("serialize legacy");
    let object = serialized.as_object().expect("snapshot object");
    assert!(!object.contains_key("games"));
    assert!(!object.contains_key("games_catalog"));
    let decoded_again = World::from_snapshot_value(serialized).expect("decode again");
    assert_eq!(decoded_again, world);
}

#[test]
fn games_state_with_usage_roundtrips_and_skips_catalog() {
    let (mut world, _catalog) = common::market_world(T0);
    let profile_id = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let artifact = common::games_artifact::valid_artifact();
    world
        .attach_games_catalog(artifact.clone())
        .expect("valid artifact attaches");
    let state = sample_state(&profile_id);
    world.games = state.clone().into();
    world.validate_invariants().expect("valid state passes");

    let snapshot = world.to_snapshot_value().expect("snapshot");
    let object = snapshot.as_object().expect("object");
    assert!(object.contains_key("games"), "games state is serialized");
    assert!(
        !object.contains_key("games_catalog"),
        "games catalog is skipped"
    );
    assert_eq!(
        snapshot["games"],
        serde_json::to_value(&state).expect("state value")
    );

    let mut decoded = World::from_snapshot_value(snapshot).expect("decode snapshot");
    assert_eq!(decoded.games, state);
    assert!(!decoded.games_available());
    assert!(decoded.games_artifact().is_none());
    assert!(decoded.games_catalog.cases().is_empty());

    let catalog = Arc::new(GamesCatalog::from_artifact(artifact).expect("catalog rebuilds"));
    decoded
        .attach_games_catalog_arc(catalog)
        .expect("catalog reattaches");
    assert!(decoded.games_available());
    assert_eq!(decoded.games, state);
    decoded
        .validate_invariants()
        .expect("reattached world valid");

    let mut invalid = world.clone();
    invalid
        .games
        .profiles
        .get_mut(&profile_id)
        .expect("profile state")
        .preferences
        .favorite_case_ids = vec!["x".repeat(65)];
    assert!(
        invalid.validate_invariants().is_err(),
        "invalid games state must be rejected"
    );
}

#[test]
fn retire_cleanup_preserves_snapshot_shape_when_no_games_used() {
    let (mut world, _catalog) = common::market_world(T0);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("alice")
        .id;
    let _bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    world
        .retire_profile(&alice, T0 + 1_000)
        .expect("retire alice");
    world.validate_invariants().expect("retire world valid");
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let object = snapshot.as_object().expect("object");
    assert!(!object.contains_key("games"));
    assert!(!object.contains_key("games_catalog"));
    let decoded = World::from_snapshot_value(snapshot.clone()).expect("decode retired world");
    assert!(decoded.games.is_empty());
    assert!(!decoded.games_available());
    assert_eq!(
        decoded.to_snapshot_value().expect("reserialize"),
        snapshot,
        "retire cleanup keeps the exact snapshot shape"
    );
}

#[test]
fn attach_games_catalog_is_idempotent_and_rejects_invalid_artifact() {
    let (mut world, _catalog) = common::market_world(T0);
    let revision = world.revision;
    let artifact = common::games_artifact::valid_artifact();

    let empty = GamesCatalog::empty();
    assert_eq!(empty, GamesCatalog::default());
    assert!(!empty.is_available());
    assert_eq!(empty.version(), None);
    assert!(empty.artifact().is_none());
    assert_eq!(empty.case_count(), 0);
    assert!(empty.cases().is_empty());
    assert!(empty.seasons().is_empty());
    assert!(empty.case("gcase_0001").is_none());
    assert!(empty.season("spring").is_none());

    world
        .attach_games_catalog(artifact.clone())
        .expect("attach catalog");
    assert_eq!(world.revision, revision, "attach must not bump revision");
    assert!(world.games_available());
    assert_eq!(world.games_artifact(), Some(&artifact));
    assert_eq!(world.games_catalog.version(), Some("1.0.0"));
    assert_eq!(world.games_catalog.case_count(), 100);
    assert_eq!(world.games_catalog.cases().len(), 100);
    assert_eq!(
        world
            .games_catalog
            .case("gcase_0001")
            .map(|case| case.id.as_str()),
        Some("gcase_0001")
    );
    assert_eq!(world.games_catalog.seasons().len(), 4);
    assert_eq!(
        world
            .games_catalog
            .season("spring")
            .map(|season| season.name.as_str()),
        Some("Spring")
    );

    world
        .attach_games_catalog(artifact.clone())
        .expect("idempotent artifact attach");
    let shared = world.games_catalog.clone();
    world
        .attach_games_catalog_arc(shared.clone())
        .expect("idempotent arc attach");
    assert!(Arc::ptr_eq(&shared, &world.games_catalog));
    assert_eq!(world.revision, revision);
    assert_eq!(world.games_artifact(), Some(&artifact));

    let mut invalid = artifact;
    invalid.cases.pop();
    let (mut fresh, _catalog) = common::market_world(T0);
    let fresh_revision = fresh.revision;
    assert!(
        fresh.attach_games_catalog(invalid).is_err(),
        "invalid artifact rejected"
    );
    assert!(!fresh.games_available());
    assert!(fresh.games_artifact().is_none());
    assert_eq!(fresh.games_catalog.case_count(), 0);
    assert_eq!(fresh.revision, fresh_revision);
}

#[test]
fn stored_game_refs_validation_handles_artifact_drift_without_rejecting_denormalized_history() {
    let (mut world, catalog) = common::market_world(T0);
    let profile_id = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let artifact = common::games_artifact::valid_artifact();
    world
        .attach_games_catalog(artifact)
        .expect("attach valid artifact");

    let mut stale_record = sample_record("game_000001", 1);
    if let GameRecord::CaseOpen {
        case_id, outcomes, ..
    } = &mut stale_record
    {
        *case_id = "gcase_removed".to_string();
        outcomes[0].sku = "stale_sku_missing_from_catalog".to_string();
    }
    let mut state = sample_state(&profile_id);
    let profile_state = state.profiles.get_mut(&profile_id).expect("profile state");
    profile_state.history = vec![stale_record];
    state.feed[0].case_id = Some("gcase_removed".to_string());
    state.feed[0].sku = Some("stale_sku_missing_from_catalog".to_string());
    world.games = state.into();
    world
        .validate_against_catalog(&catalog)
        .expect("denormalized history/feed refs are exempt from artifact drift");

    let mut bad_case = world.clone();
    bad_case
        .games
        .profiles
        .get_mut(&profile_id)
        .expect("profile state")
        .preferences
        .favorite_case_ids = vec!["gcase_missing".to_string()];
    let err = bad_case
        .validate_against_catalog(&catalog)
        .expect_err("unknown favorite case rejected with artifact present");
    assert!(err.to_string().contains("favorite"), "{err}");

    let mut bad_target = world.clone();
    bad_target
        .games
        .profiles
        .get_mut(&profile_id)
        .expect("profile state")
        .preferences
        .favorite_target_skus = vec!["sku_missing".to_string()];
    let err = bad_target
        .validate_against_catalog(&catalog)
        .expect_err("unknown favorite target rejected");
    assert!(err.to_string().contains("favorite"), "{err}");

    let mut bad_title = world.clone();
    bad_title
        .games
        .profiles
        .get_mut(&profile_id)
        .expect("profile state")
        .titles
        .insert("title_missing".to_string(), T0);
    let err = bad_title
        .validate_against_catalog(&catalog)
        .expect_err("unknown title rejected with artifact present");
    assert!(err.to_string().contains("title"), "{err}");

    let mut bad_achievement = world.clone();
    bad_achievement
        .games
        .profiles
        .get_mut(&profile_id)
        .expect("profile state")
        .achievements
        .insert("achievement_missing".to_string(), T0);
    let err = bad_achievement
        .validate_against_catalog(&catalog)
        .expect_err("unknown achievement rejected with artifact present");
    assert!(err.to_string().contains("achievement"), "{err}");

    let mut no_artifact = bad_case;
    no_artifact
        .attach_games_catalog_arc(Arc::new(GamesCatalog::default()))
        .expect("detach to empty catalog");
    no_artifact
        .validate_against_catalog(&catalog)
        .expect("missing artifact skips game catalog-reference checks");
}

#[test]
fn games_catalog_caches_expected_premiums_matching_closed_form_helpers() {
    let (mut world, _catalog) = common::market_world(T0);
    let artifact = common::games_artifact::valid_artifact();
    world
        .attach_games_catalog(artifact)
        .expect("attach catalog");
    let sku = "skin-24736fc09703_fn_normal";
    let cached = world
        .games_catalog
        .cached_expected_premiums_bps_exact(&world.rules.crafting, sku)
        .expect("cached expected premiums");
    let float =
        engine::games::expected_float_premium_bps_exact(&world.catalog, &world.rules.crafting, sku)
            .expect("float helper");
    let pattern = engine::games::expected_pattern_premium_bps_exact(
        &world.catalog,
        &world.rules.crafting,
        sku,
    )
    .expect("pattern helper");
    assert_eq!(cached, (float.0, float.1, pattern.0, pattern.1));
    let again = world
        .games_catalog
        .cached_expected_premiums_bps_exact(&world.rules.crafting, sku)
        .expect("cached second");
    assert_eq!(again, cached);
    let equality_before = world.games_catalog.clone();
    let _ = world
        .games_catalog
        .cached_expected_premiums_bps_exact(&world.rules.crafting, sku)
        .expect("cached third");
    assert_eq!(
        world.games_catalog, equality_before,
        "transient cache is ignored by equality"
    );
    let err = world
        .games_catalog
        .cached_expected_premiums_bps_exact(&world.rules.crafting, "missing_sku");
    assert!(matches!(err, Err(WorldError::InvalidSku(_))));
}

#[test]
fn default_games_preferences_serialize_canonical_defaults() {
    let (world, _catalog) = common::market_world(T0);
    assert_eq!(world.schema_version, WORLD_SCHEMA_VERSION);
    assert!(world.games.is_empty());
    assert!(!world.games_available());
    assert_eq!(
        serde_json::to_value(GamesPreferences::default()).expect("prefs json"),
        json!({
            "favorite_case_ids": [],
            "favorite_target_skus": [],
            "instant_resolve": false,
            "default_battle_mode": "highest",
            "auto_sell_threshold_cents": null,
        })
    );
}
