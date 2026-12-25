//! Engine games cleanup hooks for retire/purge and bounded bot stats.
#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;

use domain::enums::Difficulty;
use domain::games::{BattleMode, GameCaseFamily, GameCaseRarity, PoolType};
use engine::games::{
    CompactOutcome, GameFeedEntry, GameRecord, GamesPreferences, OutcomeKind, ProfileGameStats,
    ProfileGamesState, SeasonProgress,
};
use engine::sim::bots::{BotFirm, BotsState};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn setup() -> (World, String, String) {
    let (mut world, _) = common::market_world(T0);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("alice")
        .id;
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    (world, alice, bob)
}

fn sample_state() -> ProfileGamesState {
    let outcome = CompactOutcome {
        kind: OutcomeKind::Stack,
        item_id: "stack_000001".to_string(),
        sku: "sticker-34_stack".to_string(),
        estimated_value_cents: 500,
        roll_bps: 999,
        float_micro: None,
        pattern_tier: None,
        pattern_seed: None,
    };
    ProfileGamesState {
        history: vec![GameRecord::CaseOpen {
            id: "game_000001".to_string(),
            serial: 1,
            at_ms: T0,
            world_time_ms: T0,
            case_id: "gcase_0001".to_string(),
            family: GameCaseFamily::Standard,
            rarity: GameCaseRarity::Common,
            pool_type: PoolType::Mixed,
            qty: 1,
            price_per_open_cents: 100,
            total_cost_cents: 100,
            outcomes: vec![outcome],
            total_estimated_value_cents: 500,
            best_value_cents: 500,
            big_pull_count: 1,
        }],
        stats: ProfileGameStats {
            cases_opened: 1,
            case_open_requests: 1,
            case_spend_cents: 100,
            largest_single_pull_value_cents: 500,
            largest_single_pull_at_ms: T0,
            ..ProfileGameStats::default()
        },
        preferences: GamesPreferences {
            favorite_case_ids: vec!["gcase_0001".to_string()],
            favorite_target_skus: vec!["sticker-34_stack".to_string()],
            instant_resolve: true,
            default_battle_mode: BattleMode::Underdog,
            auto_sell_threshold_cents: Some(500),
        },
        season: SeasonProgress {
            season_number: 0,
            season_index: 0,
            xp: 1,
            xp_at_ms: T0,
            ..SeasonProgress::default()
        },
        achievements: BTreeMap::from([("games_first_case".to_string(), T0)]),
        titles: BTreeMap::from([("game_tier_1".to_string(), T0)]),
    }
}

fn sample_feed(id: &str, actor_id: &str, actor_kind: &str) -> GameFeedEntry {
    GameFeedEntry {
        id: id.to_string(),
        at_ms: T0,
        world_time_ms: T0,
        kind: "case_open".to_string(),
        actor_id: actor_id.to_string(),
        actor_kind: actor_kind.to_string(),
        actor_name: actor_id.to_string(),
        case_id: Some("gcase_0001".to_string()),
        case_rarity: Some(GameCaseRarity::Common),
        pool_type: Some(PoolType::Mixed),
        sku: Some("sticker-34_stack".to_string()),
        value_cents: 500,
        mode: None,
        big_pull: false,
    }
}

fn sample_bot_stats(bot_id: &str) -> engine::games::BotGameStats {
    engine::games::BotGameStats {
        bot_id: bot_id.to_string(),
        battles_played: 1,
        battle_wins: 1,
        last_battle_win_at_ms: T0,
        season_number: 0,
        season_battles_played: 1,
        season_battle_wins: 1,
        season_last_battle_win_at_ms: T0,
        ..engine::games::BotGameStats::default()
    }
}

fn add_bot(world: &mut World, firm_id: &str, status: &str, is_analyst: bool) {
    world.bots.bots.insert(
        firm_id.to_string(),
        BotFirm {
            id: firm_id.to_string(),
            actor_id: format!("actor_{firm_id}"),
            name: firm_id.to_string(),
            status: status.to_string(),
            is_analyst,
            ..BotFirm::default()
        },
    );
}

fn populate_games(world: &mut World, alice: &str, bob: &str) {
    world
        .games
        .profiles
        .insert(alice.to_string(), sample_state());
    world.games.profiles.insert(bob.to_string(), sample_state());
    world
        .games
        .feed
        .push(sample_feed("feed_alice_profile", alice, "profile"));
    world
        .games
        .feed
        .push(sample_feed("feed_alice_bot", alice, "bot"));
    world
        .games
        .feed
        .push(sample_feed("feed_bob_profile", bob, "profile"));
    world
        .games
        .bot_stats
        .insert("bot_active".to_string(), sample_bot_stats("bot_active"));
    world
        .games
        .bot_stats
        .insert("bot_former".to_string(), sample_bot_stats("bot_former"));
    world
        .games
        .bot_stats
        .insert("bot_bankrupt".to_string(), sample_bot_stats("bot_bankrupt"));
    world
        .games
        .bot_stats
        .insert("bot_analyst".to_string(), sample_bot_stats("bot_analyst"));
    add_bot(world, "bot_active", "active", false);
    add_bot(world, "bot_former", "former", false);
    add_bot(world, "bot_bankrupt", "bankrupt", false);
    add_bot(world, "bot_analyst", "active", true);
}

fn assert_alice_games_cleaned(world: &World, alice: &str, bob: &str) {
    assert!(world.games.profile(alice).is_none());
    assert!(world.games.profile(bob).is_some());
    assert!(
        world
            .games
            .feed
            .iter()
            .all(|entry| !(entry.actor_id == alice && entry.actor_kind == "profile"))
    );
    assert!(
        world
            .games
            .feed
            .iter()
            .any(|entry| entry.id == "feed_alice_bot")
    );
    assert!(
        world
            .games
            .feed
            .iter()
            .any(|entry| entry.id == "feed_bob_profile")
    );
    assert_eq!(
        world
            .games
            .bot_stats
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["bot_active"]
    );
}

#[test]
fn retire_and_purge_remove_games_state_history_prefs_progression_and_feed() {
    let (mut world, alice, bob) = setup();
    // No games artifact is attached: cleanup must work without one.
    assert!(!world.games_catalog.is_available());
    populate_games(&mut world, &alice, &bob);
    let bob_state_before = world.games.profile(&bob).cloned().expect("bob state");

    let retired = world
        .retire_profile(&alice, T0 + 1_000)
        .expect("retire alice");
    assert!(retired.retired);
    assert_alice_games_cleaned(&world, &alice, &bob);
    assert_eq!(world.games.profile(&bob), Some(&bob_state_before));

    // purge_retired_profile is idempotent through the cleanup hook and keeps
    // other profiles untouched.
    assert!(world.purge_retired_profile(&alice));
    assert_alice_games_cleaned(&world, &alice, &bob);
    assert!(world.profile(&alice).is_none());
    assert_eq!(world.games.profile(&bob), Some(&bob_state_before));
    assert!(!world.purge_retired_profile(&alice));
    assert_eq!(world.games.profile(&bob), Some(&bob_state_before));
}

#[test]
fn cleanup_idempotent_and_preserves_other_profiles() {
    let (mut world, alice, bob) = setup();
    populate_games(&mut world, &alice, &bob);
    let bob_state_before = world.games.profile(&bob).cloned().expect("bob state");

    // Direct state cleanup is idempotent and preserves other profile state.
    let mut state = world.games.clone();
    state.cleanup_profile(&alice);
    state.cleanup_profile(&alice);
    assert!(state.profile(&alice).is_none());
    assert_eq!(state.profile(&bob), Some(&bob_state_before));
    assert_eq!(state.feed.len(), 2);
    assert!(
        state
            .feed
            .iter()
            .all(|entry| entry.id != "feed_alice_profile")
    );

    // Purging via the batch purge path removes games state even when a
    // profile was marked retired outside retire_profile's cleanup path.
    {
        let profile = world.profile_mut(&alice).expect("alice");
        profile.retired = true;
        profile.retired_at_ms = Some(T0);
    }
    let purged = world.purge_retired_profiles(T0 + 1, 10);
    assert_eq!(purged, vec![alice.clone()]);
    // Second purge is a no-op.
    assert!(world.purge_retired_profiles(T0 + 1, 10).is_empty());
    assert_eq!(world.games.profile(&bob), Some(&bob_state_before));
    assert_alice_games_cleaned(&world, &alice, &bob);
}

#[test]
fn bot_stats_cleanup_removes_former_bankrupt_analyst_and_keeps_active() {
    let (mut world, alice, bob) = setup();
    populate_games(&mut world, &alice, &bob);
    world
        .games
        .bot_stats
        .insert("bot_missing".to_string(), sample_bot_stats("bot_missing"));

    let mut bots = BotsState::default();
    for (id, status, analyst) in [
        ("bot_active", "active", false),
        ("bot_former", "former", false),
        ("bot_bankrupt", "bankrupt", false),
        ("bot_inactive", "inactive", false),
        ("bot_analyst", "active", true),
    ] {
        bots.bots.insert(
            id.to_string(),
            BotFirm {
                id: id.to_string(),
                status: status.to_string(),
                is_analyst: analyst,
                ..BotFirm::default()
            },
        );
    }
    let mut state = world.games.clone();
    state.prune_inactive_bot_stats(&bots);
    assert_eq!(
        state
            .bot_stats
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["bot_active"]
    );
    let before = state.bot_stats.get("bot_active").cloned();
    state.prune_inactive_bot_stats(&bots);
    assert_eq!(state.bot_stats.get("bot_active").cloned(), before);

    // Retirement cleanup invokes the same prune hook globally.
    assert!(
        !world.games.bot_stats.is_empty(),
        "populated bot stats start present"
    );
    world.retire_profile(&alice, T0 + 1_000).expect("retire");
    assert_eq!(
        world
            .games
            .bot_stats
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["bot_active"]
    );
    let snapshot = serde_json::to_value(&world.games).expect("state json");
    assert!(snapshot.get("leaderboards").is_none());
    assert!(snapshot.get("top20").is_none());
    assert_eq!(
        world
            .games
            .feed
            .iter()
            .filter(|e| e.id == "feed_alice_profile")
            .count(),
        0
    );
}

#[test]
fn delete_profile_cleans_games_state_and_preserves_other_profiles() {
    let (mut world, alice, bob) = setup();
    populate_games(&mut world, &alice, &bob);
    let bob_state_before = world.games.profile(&bob).cloned().expect("bob state");

    let removed = world
        .delete_profile(&alice, T0 + 1_000)
        .expect("delete alice");
    assert_eq!(removed.id, alice);
    assert!(world.profile(&alice).is_none());
    assert_alice_games_cleaned(&world, &alice, &bob);
    assert_eq!(world.games.profile(&bob), Some(&bob_state_before));
}
