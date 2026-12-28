//! Engine game history, stats, feed and preferences read models.
#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{
    BattleMode, GAME_FEED_LIMIT, GAME_FEED_MIN_VALUE_CENTS, GAME_HISTORY_LIMIT,
    GAME_HISTORY_RECORD_MAX_BYTES, GAME_PREFERENCES_MAX_FAVORITES, GamesArtifact,
    parse_games_artifact,
};
use domain::pricebook::{MAX_PRICE_CENTS, PriceBook, parse_pricebook};
use engine::WorldError;
use engine::games::{
    CompactOutcome, GameFeedEntry, GamePreferencesPatch, GameRecord, GamesCatalog,
    GamesPreferences, OpenGameCasesRequest, OutcomeKind, is_games_eligible_sku,
};
use engine::progression::time::DAY_MS;
use engine::world::World;
use serde::Serialize;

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
        .create_profile("Read Models Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn sample_record(id: &str, serial: u64, sku: &str) -> GameRecord {
    GameRecord::CaseOpen {
        id: id.to_string(),
        serial,
        at_ms: T0 + i64::try_from(serial).unwrap_or(0),
        world_time_ms: T0,
        case_id: "gcase_0001".to_string(),
        family: domain::games::GameCaseFamily::Standard,
        rarity: domain::games::GameCaseRarity::Common,
        pool_type: domain::games::PoolType::KnifeOnly,
        qty: 1,
        price_per_open_cents: 100,
        total_cost_cents: 100,
        outcomes: vec![CompactOutcome {
            kind: OutcomeKind::Stack,
            item_id: format!("stk_{serial:06}"),
            sku: sku.to_string(),
            estimated_value_cents: 600,
            roll_bps: 12,
            float_micro: None,
            pattern_tier: None,
            pattern_seed: None,
        }],
        total_estimated_value_cents: 600,
        best_value_cents: 600,
        big_pull_count: 1,
    }
}

fn sample_feed(index: usize) -> GameFeedEntry {
    GameFeedEntry {
        id: format!("feed_{index}"),
        at_ms: T0 + i64::try_from(index).unwrap_or(0),
        world_time_ms: T0,
        kind: "case_open".to_string(),
        actor_id: "p_0001".to_string(),
        actor_kind: "profile".to_string(),
        actor_name: "Feed Tester".to_string(),
        case_id: Some("gcase_0001".to_string()),
        case_rarity: Some(domain::games::GameCaseRarity::Common),
        pool_type: Some(domain::games::PoolType::KnifeOnly),
        sku: Some("unknown_new_sku".to_string()),
        value_cents: 600,
        mode: None,
        big_pull: true,
    }
}

fn eligible_target(world: &World) -> String {
    world
        .catalog
        .skus
        .keys()
        .find(|sku| is_games_eligible_sku(world, sku))
        .cloned()
        .expect("full world has an eligible game target SKU")
}

fn vanilla_unique_sku(world: &World) -> String {
    world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| {
            !meta.stackable && (meta.min_float_micro.is_none() || meta.max_float_micro.is_none())
        })
        .map(|(sku, _)| sku.clone())
        .expect("full catalog has a vanilla/no-float unique")
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn request_hash<T: Serialize>(value: &T) -> u64 {
    fnv1a(&serde_json::to_vec(value).expect("request serializes"))
}

fn simulate_idempotent_commit(
    cache: &mut BTreeMap<String, u64>,
    key: &str,
    hash: u64,
) -> Result<bool, &'static str> {
    match cache.get(key) {
        Some(existing) if *existing != hash => Err("idempotency_key_reused"),
        Some(_) => Ok(true),
        None => {
            cache.insert(key.to_string(), hash);
            Ok(false)
        }
    }
}

#[test]
fn history_is_newest_first_bounded_cursor_and_readable_without_artifact() {
    let (mut world, profile) = full_world_at(T0);
    for serial in 1..=60_u64 {
        assert!(
            world.games.push_history(
                &profile,
                sample_record(
                    &format!("game_{serial:06}"),
                    serial,
                    "unknown_newer_artifact_sku"
                )
            ),
            "record {serial} is compact and inserted"
        );
    }
    let stored = world.games.profile(&profile).expect("games profile");
    assert_eq!(stored.history.len(), GAME_HISTORY_LIMIT);
    assert_eq!(stored.history[0].id(), "game_000060");
    assert_eq!(
        stored.history.last().expect("history tail").id(),
        "game_000011"
    );

    let before_reads = serde_json::to_value(&world).expect("snapshot before reads");
    let default_page = world
        .game_history(&profile, None, None)
        .expect("default history page");
    assert_eq!(default_page.items.len(), 20);
    assert_eq!(default_page.total, 50);
    assert_eq!(default_page.next_cursor.as_deref(), Some("o:20"));
    assert_eq!(default_page.items[0].id(), "game_000060");
    assert_eq!(default_page.items[19].id(), "game_000041");

    let page2 = world
        .game_history(&profile, Some("o:20"), Some(20))
        .expect("second page");
    assert_eq!(page2.items.len(), 20);
    assert_eq!(page2.total, 50);
    assert_eq!(page2.next_cursor.as_deref(), Some("o:40"));
    assert_eq!(page2.items[0].id(), "game_000040");
    assert_eq!(page2.items[19].id(), "game_000021");

    let page3 = world
        .game_history(&profile, Some("o:40"), Some(20))
        .expect("third page");
    assert_eq!(page3.items.len(), 10);
    assert_eq!(page3.next_cursor, None);
    assert_eq!(page3.items[0].id(), "game_000020");
    assert_eq!(page3.items[9].id(), "game_000011");

    let mut ids: Vec<String> = [&default_page.items, &page2.items, &page3.items]
        .into_iter()
        .flat_map(|items| items.iter().map(|record| record.id().to_string()))
        .collect();
    let unique = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), unique, "cursor pages have no duplicates");
    assert_eq!(ids.len(), 50);

    let past_end = world
        .game_history(&profile, Some("o:50"), Some(20))
        .expect("offset at length");
    assert!(past_end.items.is_empty());
    assert_eq!(past_end.next_cursor, None);
    assert_eq!(past_end.total, 50);
    let far_past_end = world
        .game_history(&profile, Some("o:500"), Some(50))
        .expect("offset beyond length");
    assert!(far_past_end.items.is_empty());
    assert_eq!(far_past_end.next_cursor, None);

    for limit in [0_usize, 51, 100] {
        let err = world
            .game_history(&profile, None, Some(limit))
            .expect_err("out-of-range limit rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)), "{err:?}");
    }
    for cursor in ["bad", "o:", "o:-1", "o:1x", "o:+1", "x:0", "o: 1"] {
        let err = world
            .game_history(&profile, Some(cursor), None)
            .expect_err("invalid cursor rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)), "{err:?}");
    }
    let err = world
        .game_history("p_missing", None, None)
        .expect_err("unknown profile rejected");
    assert_eq!(err, WorldError::ProfileNotFound);
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after reads"),
        before_reads,
        "history reads never mutate"
    );

    // Reads do not require the games artifact or catalog resolution.
    world.games_catalog = Arc::new(GamesCatalog::empty());
    let without_artifact = world
        .game_history(&profile, None, None)
        .expect("history readable without artifact");
    assert_eq!(without_artifact, default_page);
    assert_eq!(without_artifact.items[0].id(), "game_000060");

    // Retired/purged profiles keep no readable games history.
    world
        .retire_profile(&profile, T0 + 10_000)
        .expect("profile retires");
    let err = world
        .game_history(&profile, None, None)
        .expect_err("retired profile rejected");
    assert_eq!(err, WorldError::ProfileRetired);
    world.games.cleanup_profile(&profile);
    assert!(world.games.profile(&profile).is_none());
    let err = world
        .game_history(&profile, None, None)
        .expect_err("retired profile still rejected without games state");
    assert_eq!(err, WorldError::ProfileRetired);
}

#[test]
fn preferences_patch_absent_vs_explicit_null_serialize_and_hash_differ() {
    let (mut world, profile) = full_world_at(T0);
    let absent: GamePreferencesPatch =
        serde_json::from_str("{}").expect("absent patch deserializes");
    let explicit_null: GamePreferencesPatch =
        serde_json::from_str(r#"{"auto_sell_threshold_cents":null}"#)
            .expect("explicit null patch deserializes");
    let absent_json = serde_json::to_string(&absent).expect("absent serializes");
    let null_json = serde_json::to_string(&explicit_null).expect("null serializes");
    assert_eq!(absent_json, "{}");
    assert_eq!(null_json, r#"{"auto_sell_threshold_cents":null}"#);
    assert_ne!(absent_json, null_json);
    let absent_hash = request_hash(&absent);
    let null_hash = request_hash(&explicit_null);
    assert_ne!(absent_hash, null_hash);

    let mut cache = BTreeMap::new();
    let key = "pref-key-1";
    assert_eq!(
        simulate_idempotent_commit(&mut cache, key, absent_hash),
        Ok(false)
    );
    assert_eq!(
        simulate_idempotent_commit(&mut cache, key, null_hash),
        Err("idempotency_key_reused")
    );
    assert_eq!(
        simulate_idempotent_commit(&mut cache, key, absent_hash),
        Ok(true)
    );

    let set_patch: GamePreferencesPatch =
        serde_json::from_str(r#"{"auto_sell_threshold_cents":500}"#).expect("set patch");
    let updated = world
        .update_game_preferences(&profile, &set_patch)
        .expect("threshold set");
    assert_eq!(updated.auto_sell_threshold_cents, Some(500));
    assert_eq!(
        world
            .game_preferences(&profile)
            .expect("prefs read")
            .auto_sell_threshold_cents,
        Some(500)
    );
    let cleared = world
        .update_game_preferences(&profile, &explicit_null)
        .expect("explicit null clears threshold");
    assert_eq!(cleared.auto_sell_threshold_cents, None);
    assert_eq!(
        world
            .game_preferences(&profile)
            .expect("prefs read after clear")
            .auto_sell_threshold_cents,
        None
    );
    let unchanged = world
        .update_game_preferences(&profile, &absent)
        .expect("absent patch leaves prefs unchanged");
    assert_eq!(unchanged, cleared);
}

#[test]
fn stats_survive_history_trim_and_season_view_derives_read_only() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    for index in 0..60_i64 {
        world
            .open_game_cases(
                &profile,
                "gcase_0001",
                &OpenGameCasesRequest { qty: Some(1) },
                5 * DAY_MS + index,
            )
            .expect("single open");
    }
    let stored = world.games.profile(&profile).expect("games profile");
    assert_eq!(stored.history.len(), 50, "history trims to 50");
    assert_eq!(stored.stats.cases_opened, 60, "stats survive history trim");

    let stats = world.game_stats(&profile).expect("stats view");
    assert_eq!(stats.history_limit, 50);
    assert_eq!(stats.lifetime.cases_opened, 60);
    assert_eq!(stats.lifetime.case_open_requests, 60);
    assert_eq!(stats.lifetime.family_counts.len(), 7);
    assert_eq!(stats.lifetime.pool_type_counts.len(), 7);
    assert_eq!(
        stats.lifetime.family_counts.values().sum::<u64>(),
        60,
        "family counts total opened qty"
    );
    assert_eq!(
        stats.lifetime.pool_type_counts.values().sum::<u64>(),
        60,
        "pool type counts total opened qty"
    );
    assert_eq!(stats.lifetime.family_counts.get("standard"), Some(&60));
    let case_pool = world
        .games_catalog
        .case("gcase_0001")
        .expect("case")
        .pool_type;
    assert_eq!(
        stats.lifetime.pool_type_counts.get(case_pool.as_str()),
        Some(&60)
    );
    assert_eq!(stats.season.season_number, 0);
    assert_eq!(stats.season.season_index, 0);
    assert_eq!(stats.season.xp, 60);
    assert_eq!(stats.season.cases_opened, 60);
    assert_eq!(stats.season.claimed_tier_count, 0);
    assert_eq!(stats.season.claimed_mission_count, 0);

    // Roll the world clock into the next season; the read derives a zeroed
    // current-season view without resetting or mutating persisted state.
    world.world_time_ms = 35 * DAY_MS;
    let before_stats = serde_json::to_value(&world).expect("snapshot before stats");
    let rolled = world.game_stats(&profile).expect("rolled stats view");
    assert_eq!(rolled.lifetime.cases_opened, 60);
    assert_eq!(rolled.season.season_number, 1);
    assert_eq!(rolled.season.season_index, 1);
    assert_eq!(rolled.season.xp, 0);
    assert_eq!(rolled.season.cases_opened, 0);
    assert_eq!(rolled.season.knife_only_cases_opened, 0);
    assert_eq!(rolled.season.largest_pull_value_cents, 0);
    assert_eq!(rolled.season.xp_at_ms, 0);
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after stats"),
        before_stats,
        "game_stats is strictly read-only"
    );
    let stored_after = world.games.profile(&profile).expect("games profile");
    assert_eq!(stored_after.season.season_number, 0);
    assert_eq!(stored_after.season.xp, 60);

    // A missing games profile still returns a derived current-season view.
    let (world_without_state, profile_without_state) = full_world_at(35 * DAY_MS);
    let empty_stats = world_without_state
        .game_stats(&profile_without_state)
        .expect("empty stats view");
    assert_eq!(empty_stats.lifetime.cases_opened, 0);
    assert_eq!(empty_stats.season.season_number, 1);
    assert_eq!(empty_stats.season.season_index, 1);
    assert_eq!(empty_stats.season.xp, 0);
}

#[test]
fn feed_is_bounded_newest_first_public_safe() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let floor_case = world
        .games_catalog
        .case("gcase_0087")
        .cloned()
        .expect("coinflip case");
    world
        .market
        .pricebook_references
        .insert(floor_case.drop_table[0].sku.clone(), 499);
    world
        .market
        .pricebook_references
        .insert(floor_case.drop_table[1].sku.clone(), 500);
    let result = world
        .open_game_cases(
            &profile,
            "gcase_0087",
            &OpenGameCasesRequest { qty: Some(20) },
            5 * DAY_MS + 100,
        )
        .expect("floor open");
    let count_499 = result
        .outcomes
        .iter()
        .filter(|outcome| outcome.estimated_value_cents == 499)
        .count();
    let count_500 = result
        .outcomes
        .iter()
        .filter(|outcome| outcome.estimated_value_cents == 500)
        .count();
    assert!(count_499 > 0 && count_500 > 0);
    assert_eq!(GAME_FEED_MIN_VALUE_CENTS, 500);
    assert_eq!(world.games.feed.len(), count_500);
    assert!(
        world
            .games
            .feed
            .iter()
            .all(|entry| entry.value_cents == 500 && entry.value_cents >= GAME_FEED_MIN_VALUE_CENTS)
    );

    for index in 0..60_usize {
        world.games.push_feed(sample_feed(index));
    }
    assert_eq!(world.games.feed.len(), GAME_FEED_LIMIT);
    assert_eq!(world.games.feed[0].id, "feed_59");
    assert_eq!(world.games.feed[49].id, "feed_10");

    let before_reads = serde_json::to_value(&world).expect("snapshot before feed reads");
    let page = world.game_feed(None).expect("default feed page");
    assert_eq!(page.total, GAME_FEED_LIMIT);
    assert_eq!(page.items.len(), GAME_FEED_LIMIT);
    assert_eq!(page.items[0].id, "feed_59");
    assert_eq!(page.items[49].id, "feed_10");
    let limited = world.game_feed(Some(7)).expect("limited feed");
    assert_eq!(limited.total, 50);
    assert_eq!(limited.items.len(), 7);
    assert_eq!(limited.items[0].id, "feed_59");
    assert_eq!(limited.items[6].id, "feed_53");
    for limit in [0_usize, 51] {
        let err = world
            .game_feed(Some(limit))
            .expect_err("out-of-range feed limit rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)));
    }

    let json = serde_json::to_value(&page).expect("feed serializes");
    let object = json.as_object().expect("feed object");
    assert_eq!(object.len(), 2);
    let item_object = json["items"][0].as_object().expect("feed entry object");
    let expected_keys = [
        "id",
        "at_ms",
        "world_time_ms",
        "kind",
        "actor_id",
        "actor_kind",
        "actor_name",
        "case_id",
        "case_rarity",
        "pool_type",
        "sku",
        "value_cents",
        "mode",
        "big_pull",
    ];
    assert_eq!(item_object.len(), expected_keys.len());
    for key in expected_keys {
        assert!(item_object.contains_key(key), "feed entry has `{key}`");
    }
    let text = serde_json::to_string(&page)
        .expect("feed string")
        .to_lowercase();
    for forbidden in [
        "balance", "wallet", "password", "secret", "email", "private",
    ] {
        assert!(!text.contains(forbidden), "feed leaks `{forbidden}`");
    }
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after feed reads"),
        before_reads
    );

    // Reads do not require an attached games artifact.
    world.games_catalog = Arc::new(GamesCatalog::empty());
    let no_artifact = world.game_feed(None).expect("feed without artifact");
    assert_eq!(no_artifact, page);

    // Upgrader/battle wins stay in the feed regardless of the case-drop floor.
    world.games.feed.clear();
    let mut upgrade = sample_feed(900);
    upgrade.id = "feed_upgrade".to_string();
    upgrade.kind = "upgrader_win".to_string();
    upgrade.case_id = None;
    upgrade.case_rarity = None;
    upgrade.pool_type = None;
    upgrade.value_cents = GAME_FEED_MIN_VALUE_CENTS - 1;
    let mut battle = sample_feed(901);
    battle.id = "feed_battle".to_string();
    battle.kind = "battle_win".to_string();
    battle.mode = Some(BattleMode::Underdog);
    battle.value_cents = 0;
    world.games.push_feed(upgrade);
    world.games.push_feed(battle);
    let retained = world.game_feed(None).expect("retained feed");
    assert_eq!(retained.items.len(), 2);
    assert_eq!(retained.items[0].id, "feed_battle");
    assert_eq!(retained.items[0].mode, Some(BattleMode::Underdog));
    assert_eq!(retained.items[1].id, "feed_upgrade");
}

#[test]
fn preferences_defaults_roundtrip_bounds_and_validation() {
    let (mut world, profile) = full_world_at(T0);
    let defaults = world
        .game_preferences(&profile)
        .expect("default preferences");
    assert_eq!(defaults, GamesPreferences::default());
    assert!(defaults.favorite_case_ids.is_empty());
    assert!(defaults.favorite_target_skus.is_empty());
    assert!(!defaults.instant_resolve);
    assert_eq!(defaults.default_battle_mode, BattleMode::Highest);
    assert_eq!(defaults.auto_sell_threshold_cents, None);
    assert_eq!(world.games.next_serial, 1);

    let target = eligible_target(&world);
    let valid = GamePreferencesPatch {
        favorite_case_ids: Some(vec!["gcase_0001".to_string(), "gcase_0002".to_string()]),
        favorite_target_skus: Some(vec![target.clone()]),
        instant_resolve: Some(true),
        default_battle_mode: Some(BattleMode::Underdog),
        auto_sell_threshold_cents: Some(Some(800)),
    };
    let revision_before = world.revision;
    let updated = world
        .update_game_preferences(&profile, &valid)
        .expect("valid preferences patch");
    assert_eq!(updated.favorite_case_ids, vec!["gcase_0001", "gcase_0002"]);
    assert_eq!(updated.favorite_target_skus, vec![target.clone()]);
    assert!(updated.instant_resolve);
    assert_eq!(updated.default_battle_mode, BattleMode::Underdog);
    assert_eq!(updated.auto_sell_threshold_cents, Some(800));
    assert_eq!(world.revision, revision_before + 1);
    assert_eq!(world.games.next_serial, 1, "preferences never bump serial");
    assert_eq!(
        world.game_preferences(&profile).expect("stored prefs"),
        updated
    );

    // Absent fields remain unchanged.
    let instant_only = GamePreferencesPatch {
        instant_resolve: Some(false),
        ..GamePreferencesPatch::default()
    };
    let partial = world
        .update_game_preferences(&profile, &instant_only)
        .expect("partial patch");
    assert!(!partial.instant_resolve);
    assert_eq!(partial.favorite_case_ids, updated.favorite_case_ids);
    assert_eq!(partial.favorite_target_skus, updated.favorite_target_skus);
    assert_eq!(partial.default_battle_mode, BattleMode::Underdog);
    assert_eq!(partial.auto_sell_threshold_cents, Some(800));
    assert_eq!(world.revision, revision_before + 2);

    // Explicit null clears only the threshold; equal-value update still bumps revision.
    let clear = GamePreferencesPatch {
        auto_sell_threshold_cents: Some(None),
        ..GamePreferencesPatch::default()
    };
    let cleared = world
        .update_game_preferences(&profile, &clear)
        .expect("explicit null clears");
    assert_eq!(cleared.auto_sell_threshold_cents, None);
    assert_eq!(cleared.favorite_case_ids, updated.favorite_case_ids);
    assert_eq!(world.revision, revision_before + 3);
    let same_value = world
        .update_game_preferences(&profile, &instant_only)
        .expect("equal-value patch succeeds");
    assert_eq!(same_value, cleared);
    assert_eq!(world.revision, revision_before + 4);
    assert_eq!(world.games.next_serial, 1);

    // Unknown fields are rejected by serde.
    assert!(serde_json::from_str::<GamePreferencesPatch>(r#"{"stop_on_win":true}"#).is_err());
    assert!(serde_json::from_str::<GamePreferencesPatch>(r#"{"unknown":1}"#).is_err());

    // Prepare a valid-catalog SKU that lacks a usable PriceBook reference.
    let no_price_target = world
        .catalog
        .skus
        .keys()
        .filter(|sku| **sku != target)
        .find(|sku| is_games_eligible_sku(&world, sku))
        .cloned()
        .expect("second eligible target SKU");
    world.market.pricebook_references.remove(&no_price_target);
    let vanilla = vanilla_unique_sku(&world);
    assert!(!is_games_eligible_sku(&world, &vanilla));

    let snapshot_before_invalid = serde_json::to_value(&world).expect("snapshot");
    let revision_before_invalid = world.revision;

    let mut invalid_patches = Vec::new();
    invalid_patches.push(GamePreferencesPatch {
        favorite_case_ids: Some(
            (1..=GAME_PREFERENCES_MAX_FAVORITES + 1)
                .map(|index| format!("gcase_{index:04}"))
                .collect(),
        ),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_case_ids: Some(vec!["gcase_0001".into(), "gcase_0001".into()]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_case_ids: Some(vec![String::new()]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_case_ids: Some(vec!["a".repeat(65)]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_case_ids: Some(vec!["gcase_9999".into()]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_target_skus: Some(
            (0..=GAME_PREFERENCES_MAX_FAVORITES)
                .map(|_| target.clone())
                .collect(),
        ),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_target_skus: Some(vec![target.clone(), target.clone()]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_target_skus: Some(vec![String::new()]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_target_skus: Some(vec!["a".repeat(65)]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_target_skus: Some(vec!["missing_sku".into()]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_target_skus: Some(vec![vanilla]),
        ..GamePreferencesPatch::default()
    });
    invalid_patches.push(GamePreferencesPatch {
        favorite_target_skus: Some(vec![no_price_target]),
        ..GamePreferencesPatch::default()
    });
    for threshold in [0_i64, -1, MAX_PRICE_CENTS + 1] {
        invalid_patches.push(GamePreferencesPatch {
            auto_sell_threshold_cents: Some(Some(threshold)),
            ..GamePreferencesPatch::default()
        });
    }
    for patch in &invalid_patches {
        let err = world
            .update_game_preferences(&profile, patch)
            .expect_err("invalid patch rejected");
        assert!(
            matches!(err, WorldError::InvalidGamePreferences(_)),
            "unexpected error {err:?} for patch {patch:?}"
        );
        assert_eq!(
            serde_json::to_value(&world).expect("snapshot after invalid patch"),
            snapshot_before_invalid,
            "invalid patch must not mutate world"
        );
        assert_eq!(world.revision, revision_before_invalid);
    }

    // Updates require an attached games artifact.
    let saved_catalog = world.games_catalog.clone();
    world.games_catalog = Arc::new(GamesCatalog::empty());
    let before_unavailable = serde_json::to_value(&world).expect("snapshot");
    let err = world
        .update_game_preferences(&profile, &instant_only)
        .expect_err("missing games artifact rejected");
    assert_eq!(err, WorldError::GamesUnavailable);
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after unavailable"),
        before_unavailable
    );
    // Reads remain available without the artifact.
    assert_eq!(
        world
            .game_preferences(&profile)
            .expect("read without artifact"),
        cleared
    );
    world.games_catalog = saved_catalog;
}

#[test]
fn retired_profile_preferences_update_rejected_and_read_behaviour() {
    let (mut world, profile) = full_world_at(T0);
    let patch = GamePreferencesPatch {
        auto_sell_threshold_cents: Some(Some(500)),
        ..GamePreferencesPatch::default()
    };
    world
        .update_game_preferences(&profile, &patch)
        .expect("prefs set");
    world
        .retire_profile(&profile, T0 + 1_000)
        .expect("profile retires");

    let after_retire = serde_json::to_value(&world).expect("snapshot after retire");
    let err = world
        .game_preferences(&profile)
        .expect_err("retired prefs read rejected");
    assert_eq!(err, WorldError::ProfileRetired);
    let err = world
        .update_game_preferences(&profile, &patch)
        .expect_err("retired prefs update rejected");
    assert_eq!(err, WorldError::ProfileRetired);
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after rejected calls"),
        after_retire,
        "rejected retired reads/updates must not mutate"
    );

    // Simulate Task 23 retirement cleanup removing games state/history/prefs.
    world.games.cleanup_profile(&profile);
    assert!(world.games.profile(&profile).is_none());
    assert_eq!(
        world
            .game_preferences(&profile)
            .expect_err("retired read rejected without state"),
        WorldError::ProfileRetired
    );
    assert_eq!(
        world
            .update_game_preferences(&profile, &patch)
            .expect_err("retired update rejected without state"),
        WorldError::ProfileRetired
    );

    // A purged profile has no record or readable games state.
    assert!(world.purge_retired_profile(&profile));
    assert_eq!(
        world
            .game_preferences(&profile)
            .expect_err("purged profile not found"),
        WorldError::ProfileNotFound
    );
    assert_eq!(
        world
            .update_game_preferences(&profile, &patch)
            .expect_err("purged profile update not found"),
        WorldError::ProfileNotFound
    );
}

#[test]
fn compact_record_byte_check_applies_on_insert() {
    let (mut world, profile) = full_world_at(T0);
    let oversized = sample_record("game_000001", 1, &"a".repeat(GAME_HISTORY_RECORD_MAX_BYTES));
    assert!(oversized.serialized_len() > GAME_HISTORY_RECORD_MAX_BYTES);
    assert!(!world.games.push_history(&profile, oversized.clone()));
    assert!(
        world
            .games
            .profile(&profile)
            .is_none_or(|games| games.history.is_empty()),
        "oversized record must not be inserted"
    );
    let compact = sample_record("game_000002", 2, "unknown_compact_sku");
    assert!(compact.serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    assert!(world.games.push_history(&profile, compact.clone()));
    let stored = world.games.profile(&profile).expect("games profile");
    assert_eq!(stored.history, vec![compact]);
    assert_eq!(
        world
            .game_history(&profile, None, None)
            .expect("history page")
            .items,
        vec![sample_record("game_000002", 2, "unknown_compact_sku")]
    );
}
