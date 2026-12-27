//! Engine games state, preferences, compact records and error/ledger contract.
#![allow(
    clippy::field_reassign_with_default,
    clippy::too_many_lines,
    clippy::assert_is_empty
)]

use std::collections::BTreeMap;

use domain::games::{
    BattleMode, GAME_FEED_LIMIT, GAME_HISTORY_LIMIT, GAME_HISTORY_RECORD_MAX_BYTES,
    GAME_PREFERENCES_MAX_FAVORITES, GameCaseFamily, GameCaseRarity, PoolType,
};
use domain::pricebook::MAX_PRICE_CENTS;
use engine::WorldError;
use engine::games::{
    BattleOutcomeRecord, BattleSeatRecord, BattleTieBreakRecord, BotGameStats, CompactOutcome,
    GAME_NPC_ACTORS_MAX, GAME_NPC_HISTORY_LIMIT, GameFeedEntry, GameOutcomeWire,
    GamePreferencesPatch, GameRecord, GamesPreferences, GamesState, NpcGameActorState, OutcomeKind,
    ProfileGameStats, ProfileGamesState, SeasonProgress, UpgradeInputRecord, UpgradeStepRecord,
    validate_preferences_shape,
};
use engine::ledger::LedgerKind;
use engine::sim::bots::{BotFirm, BotsState};
use serde_json::json;

const T0: i64 = 1_700_006_400_000;

fn sample_outcome(kind: OutcomeKind) -> CompactOutcome {
    match kind {
        OutcomeKind::Instance => CompactOutcome {
            kind,
            item_id: "inst_000001".to_string(),
            sku: "skin-24736fc09703_fn_normal".to_string(),
            estimated_value_cents: 1_250,
            roll_bps: 4_321,
            float_micro: Some(123_456),
            pattern_tier: Some("ruby".to_string()),
            pattern_seed: Some(42),
        },
        OutcomeKind::Stack => CompactOutcome {
            kind,
            item_id: "stack_000001".to_string(),
            sku: "sticker-34_stack".to_string(),
            estimated_value_cents: 500,
            roll_bps: 999,
            float_micro: None,
            pattern_tier: None,
            pattern_seed: None,
        },
    }
}

fn sample_case_record(id: &str, serial: u64) -> GameRecord {
    GameRecord::CaseOpen {
        id: id.to_string(),
        serial,
        at_ms: T0 + 1,
        world_time_ms: T0,
        case_id: "gcase_0001".to_string(),
        family: GameCaseFamily::Standard,
        rarity: GameCaseRarity::Common,
        pool_type: PoolType::Mixed,
        qty: 1,
        price_per_open_cents: 100,
        total_cost_cents: 100,
        outcomes: vec![sample_outcome(OutcomeKind::Stack)],
        total_estimated_value_cents: 500,
        best_value_cents: 500,
        big_pull_count: 1,
    }
}

fn sample_upgrade_record(id: &str, serial: u64) -> GameRecord {
    GameRecord::Upgrade {
        id: id.to_string(),
        serial,
        at_ms: T0 + 2,
        world_time_ms: T0,
        input_summaries: vec![UpgradeInputRecord {
            kind: OutcomeKind::Instance,
            item_id: Some("inst_input".to_string()),
            stack_id: None,
            sku: "skin-24736fc09703_fn_normal".to_string(),
            qty: 1,
            total_intrinsic_value_cents: 1_000,
            cost_basis_cents: 500,
        }],
        stake_value_cents: 1_000,
        consumed_basis_cents: 500,
        steps: vec![UpgradeStepRecord {
            step: 1,
            target_sku: "skin_target".to_string(),
            stake_value_cents: 1_000,
            target_expected_value_cents: 2_000,
            raw_chance_bps: 4_750,
            chance_bps: 4_750,
            roll_bps: Some(100),
            won: Some(true),
        }],
        won: true,
        terminal_step: Some(1),
        delivered: Some(sample_outcome(OutcomeKind::Instance)),
        delivered_expected_value_cents: Some(2_000),
        delivered_actual_value_cents: Some(1_250),
    }
}

fn sample_battle_record(id: &str, serial: u64) -> GameRecord {
    let seat =
        |seat_index: u8, actor_id: &str, actor_kind: &str, value_cents: i64| BattleSeatRecord {
            seat_index,
            actor_id: actor_id.to_string(),
            actor_kind: actor_kind.to_string(),
            actor_name: actor_id.to_string(),
            outcome_value_cents: value_cents,
            outcomes: vec![BattleOutcomeRecord {
                case_index: 0,
                roll_bps: 500,
                outcome: sample_outcome(OutcomeKind::Stack),
            }],
        };
    GameRecord::Battle {
        id: id.to_string(),
        serial,
        at_ms: T0 + 3,
        world_time_ms: T0,
        mode: BattleMode::Highest,
        case_ids: vec!["gcase_0001".to_string()],
        entry_fee_cents: 100,
        seats: vec![
            seat(0, "p_0001", "profile", 300),
            seat(1, "bot_1", "bot", 100),
        ],
        winner_seat: 0,
        tie_break: Some(BattleTieBreakRecord {
            tied_seats: vec![0, 1],
            roll_bps: 0,
            winner_seat: 0,
        }),
        player_net_cents: 200,
        player_outcome_value_cents: 300,
    }
}

fn sample_stats() -> ProfileGameStats {
    ProfileGameStats {
        cases_opened: 10,
        case_open_requests: 3,
        case_spend_cents: 1_000,
        case_prize_value_cents: 900,
        upgrade_attempts: 2,
        upgrade_wins: 1,
        upgrade_plan_wins: 0,
        upgrade_staked_value_cents: 2_000,
        upgrade_target_expected_value_cents: 4_000,
        upgrade_delivered_value_cents: 1_250,
        battles_played_highest: 2,
        battles_played_underdog: 1,
        battles_won_highest: 1,
        battles_won_underdog: 1,
        battle_entry_spend_cents: 300,
        battle_prize_value_cents: 600,
        largest_single_pull_value_cents: 1_250,
        largest_single_pull_at_ms: T0,
        largest_upgrade_value_cents: 1_250,
        largest_upgrade_value_at_ms: T0,
        best_upgrade_multiplier_bps: 12_500,
        best_upgrade_multiplier_at_ms: T0,
        last_battle_win_at_ms: T0,
        last_underdog_win_at_ms: T0,
        knife_only_cases_opened: 2,
        family_counts: [1, 2, 3, 4, 5, 6, 7],
        pool_type_counts: [7, 6, 5, 4, 3, 2, 1],
    }
}

fn sample_preferences() -> GamesPreferences {
    GamesPreferences {
        favorite_case_ids: vec!["gcase_0001".to_string()],
        favorite_target_skus: vec!["skin-24736fc09703_fn_normal".to_string()],
        instant_resolve: true,
        default_battle_mode: BattleMode::Underdog,
        auto_sell_threshold_cents: Some(500),
    }
}

fn sample_season() -> SeasonProgress {
    SeasonProgress {
        season_number: 3,
        season_index: 3,
        xp: 100,
        cases_opened: 10,
        knife_only_cases_opened: 2,
        upgrade_wins: 1,
        battle_wins: 1,
        underdog_wins: 0,
        largest_pull_value_cents: 1_250,
        largest_pull_at_ms: T0,
        largest_upgrade_value_cents: 1_250,
        largest_upgrade_multiplier_bps: 12_500,
        largest_upgrade_at_ms: T0,
        claimed_tiers_mask: 0b11,
        claimed_missions_mask: 0b1,
        xp_at_ms: T0,
        last_battle_win_at_ms: T0,
        last_underdog_win_at_ms: 0,
        last_upgrade_win_at_ms: T0,
    }
}

fn sample_feed(id: &str) -> GameFeedEntry {
    GameFeedEntry {
        id: id.to_string(),
        at_ms: T0,
        world_time_ms: T0,
        kind: "case_open".to_string(),
        actor_id: "p_0001".to_string(),
        actor_kind: "profile".to_string(),
        actor_name: "Alice".to_string(),
        case_id: Some("gcase_0001".to_string()),
        case_rarity: Some(GameCaseRarity::Common),
        pool_type: Some(PoolType::Mixed),
        sku: Some("sticker-34_stack".to_string()),
        value_cents: 500,
        mode: None,
        big_pull: false,
    }
}

fn sample_bot_stats(bot_id: &str) -> BotGameStats {
    BotGameStats {
        bot_id: bot_id.to_string(),
        battles_played: 4,
        battle_wins: 2,
        underdog_wins: 1,
        last_battle_win_at_ms: T0,
        last_underdog_win_at_ms: T0,
        season_number: 3,
        season_battles_played: 2,
        season_battle_wins: 1,
        season_underdog_wins: 1,
        season_last_battle_win_at_ms: T0,
        season_last_underdog_win_at_ms: T0,
    }
}

fn valid_state() -> GamesState {
    let mut profiles = BTreeMap::new();
    profiles.insert(
        "p_0001".to_string(),
        ProfileGamesState {
            history: vec![
                sample_case_record("game_000001", 1),
                sample_upgrade_record("game_000002", 2),
                sample_battle_record("game_000003", 3),
            ],
            stats: sample_stats(),
            preferences: sample_preferences(),
            season: sample_season(),
            achievements: BTreeMap::from([("games_first_case".to_string(), T0)]),
            titles: BTreeMap::from([("game_tier_1".to_string(), T0)]),
        },
    );
    GamesState {
        next_serial: 4,
        profiles,
        feed: vec![sample_feed("feed_1")],
        bot_stats: BTreeMap::from([("bot_1".to_string(), sample_bot_stats("bot_1"))]),
        npc_actors: BTreeMap::new(),
    }
}

fn validation_error(state: &GamesState) -> String {
    state
        .validate_invariants()
        .expect_err("games state should fail validation")
        .to_string()
}

#[test]
fn games_state_default_is_empty_and_serial_one() {
    let state = GamesState::default();
    assert_eq!(state.next_serial, 1);
    assert!(state.profiles.is_empty());
    assert!(state.feed.is_empty());
    assert!(state.bot_stats.is_empty());
    assert!(state.is_empty());

    let decoded: GamesState = serde_json::from_str("{}").expect("empty object decodes");
    assert_eq!(decoded, GamesState::default());
    assert!(decoded.is_empty());

    let mut serial_only = GamesState::default();
    serial_only.next_serial = 2;
    assert!(!serial_only.is_empty());

    constructors_are_empty();
}

fn constructors_are_empty() {
    let profile_state = ProfileGamesState::default();
    assert!(profile_state.history.is_empty());
    assert_eq!(profile_state.stats, ProfileGameStats::default());
    assert_eq!(profile_state.preferences, GamesPreferences::default());
    assert_eq!(profile_state.season, SeasonProgress::default());
    assert!(profile_state.achievements.is_empty());
    assert!(profile_state.titles.is_empty());

    let prefs = GamesPreferences::default();
    assert!(prefs.favorite_case_ids.is_empty());
    assert!(prefs.favorite_target_skus.is_empty());
    assert!(!prefs.instant_resolve);
    assert_eq!(prefs.default_battle_mode, BattleMode::Highest);
    assert_eq!(prefs.auto_sell_threshold_cents, None);
}

#[test]
fn games_state_roundtrip_keeps_history_preferences_stats_feed_bot_stats() {
    let state = valid_state();
    state.validate_invariants().expect("sample state valid");
    let encoded = serde_json::to_vec(&state).expect("state serializes");
    let decoded: GamesState = serde_json::from_slice(&encoded).expect("state decodes");
    assert_eq!(decoded, state);
    assert_eq!(decoded.next_serial, 4);
    let profile = decoded.profile("p_0001").expect("profile present");
    assert_eq!(profile.history.len(), 3);
    assert_eq!(profile.stats.cases_opened, 10);
    assert_eq!(profile.preferences, sample_preferences());
    assert_eq!(profile.season, sample_season());
    assert_eq!(profile.achievements.get("games_first_case"), Some(&T0));
    assert_eq!(profile.titles.get("game_tier_1"), Some(&T0));
    assert_eq!(decoded.feed.len(), 1);
    assert_eq!(
        decoded.bot_stats.get("bot_1"),
        Some(&sample_bot_stats("bot_1"))
    );

    let mut mutable = GamesState::default();
    let inserted = mutable.profile_mut_or_insert("p_0009");
    inserted.history.push(sample_case_record("game_000001", 1));
    assert_eq!(mutable.profile("p_0009").map(|p| p.history.len()), Some(1));

    let mut pushes = GamesState::default();
    pushes.next_serial = 100;
    for index in 0..=GAME_HISTORY_LIMIT {
        let serial = u64::try_from(index + 1).expect("serial");
        pushes.push_history(
            "p_0001",
            sample_case_record(&format!("game_{serial:06}"), serial),
        );
    }
    let profile = pushes.profile("p_0001").expect("profile");
    assert_eq!(profile.history.len(), GAME_HISTORY_LIMIT);
    assert_eq!(
        profile.history[0].id(),
        format!("game_{:06}", GAME_HISTORY_LIMIT + 1)
    );
    assert_eq!(
        profile
            .history
            .last()
            .map(GameRecord::id)
            .map(str::to_string),
        Some("game_000002".to_string())
    );

    let mut feeds = GamesState::default();
    for index in 0..=GAME_FEED_LIMIT {
        feeds.push_feed(sample_feed(&format!("feed_{index}")));
    }
    assert_eq!(feeds.feed.len(), GAME_FEED_LIMIT);
    assert_eq!(feeds.feed[0].id, format!("feed_{GAME_FEED_LIMIT}"));
}

#[test]
fn games_state_validation_rejects_bounds_and_oversized_records() {
    valid_state().validate_invariants().expect("baseline valid");

    let mut history_51 = valid_state();
    let records: Vec<GameRecord> = (1..=51_u64)
        .map(|serial| sample_case_record(&format!("game_{serial:06}"), serial))
        .collect();
    let serial = 52;
    history_51.next_serial = serial;
    history_51
        .profiles
        .get_mut("p_0001")
        .expect("profile")
        .history = records;
    assert!(validation_error(&history_51).contains("history"));

    let mut history_50 = valid_state();
    let records: Vec<GameRecord> = (1..=50_u64)
        .map(|serial| sample_case_record(&format!("game_{serial:06}"), serial))
        .collect();
    history_50.next_serial = 51;
    history_50
        .profiles
        .get_mut("p_0001")
        .expect("profile")
        .history = records;
    history_50
        .validate_invariants()
        .expect("50 history records allowed");

    let mut feed_51 = valid_state();
    feed_51.feed = (0..=50)
        .map(|index| sample_feed(&format!("feed_{index}")))
        .collect();
    assert!(validation_error(&feed_51).contains("feed"));

    let mut feed_50 = valid_state();
    feed_50.feed = (0..50)
        .map(|index| sample_feed(&format!("feed_{index}")))
        .collect();
    feed_50
        .validate_invariants()
        .expect("50 feed entries allowed");

    let mut favorite_51 = valid_state();
    favorite_51
        .profiles
        .get_mut("p_0001")
        .expect("profile")
        .preferences
        .favorite_case_ids = (0..=GAME_PREFERENCES_MAX_FAVORITES)
        .map(|index| format!("gcase_{index:04}"))
        .collect();
    assert!(validation_error(&favorite_51).contains("favorite_case_ids"));

    let mut oversized = valid_state();
    oversized.next_serial = 2;
    let profile = oversized.profiles.get_mut("p_0001").expect("profile");
    let mut record = sample_case_record("game_000001", 1);
    if let GameRecord::CaseOpen { outcomes, .. } = &mut record {
        outcomes[0].sku = "a".repeat(GAME_HISTORY_RECORD_MAX_BYTES + 1);
    }
    assert!(record.serialized_len() > GAME_HISTORY_RECORD_MAX_BYTES);
    profile.history = vec![record];
    assert!(validation_error(&oversized).contains("record"));

    let mut bad_tiers = valid_state();
    bad_tiers
        .profiles
        .get_mut("p_0001")
        .expect("profile")
        .season
        .claimed_tiers_mask = 1 << 10;
    assert!(validation_error(&bad_tiers).contains("claimed_tiers_mask"));

    let mut bad_missions = valid_state();
    bad_missions
        .profiles
        .get_mut("p_0001")
        .expect("profile")
        .season
        .claimed_missions_mask = 1 << 5;
    assert!(validation_error(&bad_missions).contains("claimed_missions_mask"));

    let mut serial_too_low = valid_state();
    serial_too_low.next_serial = 2;
    assert!(validation_error(&serial_too_low).contains("serial"));

    let mut serial_exact = valid_state();
    serial_exact.next_serial = 3;
    assert!(validation_error(&serial_exact).contains("serial"));

    let mut duplicate_feed = valid_state();
    duplicate_feed.feed.push(sample_feed("feed_1"));
    assert!(validation_error(&duplicate_feed).contains("duplicate"));

    let mut duplicate_record_ids = valid_state();
    duplicate_record_ids
        .profiles
        .get_mut("p_0001")
        .expect("profile")
        .history[1] = sample_upgrade_record("game_000001", 2);
    duplicate_record_ids.next_serial = 4;
    assert!(validation_error(&duplicate_record_ids).contains("duplicate"));

    let mut bad_bot_key = valid_state();
    bad_bot_key
        .bot_stats
        .insert("bot_other".to_string(), sample_bot_stats("bot_1"));
    assert!(validation_error(&bad_bot_key).contains("bot"));

    let mut bad_prefs = valid_state();
    bad_prefs
        .profiles
        .get_mut("p_0001")
        .expect("profile")
        .preferences
        .auto_sell_threshold_cents = Some(0);
    assert!(validation_error(&bad_prefs).contains("threshold"));
}

#[test]
fn games_state_cleanup_removes_profile_and_inactive_bot_stats() {
    let mut state = valid_state();
    state
        .profiles
        .insert("p_0002".to_string(), ProfileGamesState::default());
    let mut profile_feed = sample_feed("feed_profile_removed");
    profile_feed.actor_id = "p_0001".to_string();
    profile_feed.actor_kind = "profile".to_string();
    let mut bot_feed = sample_feed("feed_bot_kept");
    bot_feed.actor_id = "p_0001".to_string();
    bot_feed.actor_kind = "bot".to_string();
    let mut other_profile_feed = sample_feed("feed_other_kept");
    other_profile_feed.actor_id = "p_0002".to_string();
    other_profile_feed.actor_kind = "profile".to_string();
    state.feed = vec![profile_feed, bot_feed, other_profile_feed.clone()];

    state
        .bot_stats
        .insert("bot_inactive".to_string(), sample_bot_stats("bot_inactive"));
    state
        .bot_stats
        .insert("bot_analyst".to_string(), sample_bot_stats("bot_analyst"));
    state
        .bot_stats
        .insert("bot_missing".to_string(), sample_bot_stats("bot_missing"));

    let mut bots = BotsState::default();
    let active = BotFirm {
        id: "bot_1".to_string(),
        status: "active".to_string(),
        ..BotFirm::default()
    };
    let inactive = BotFirm {
        id: "bot_inactive".to_string(),
        status: "former".to_string(),
        ..BotFirm::default()
    };
    let analyst = BotFirm {
        id: "bot_analyst".to_string(),
        status: "active".to_string(),
        is_analyst: true,
        ..BotFirm::default()
    };
    bots.bots.insert("bot_1".to_string(), active);
    bots.bots.insert("bot_inactive".to_string(), inactive);
    bots.bots.insert("bot_analyst".to_string(), analyst);

    state.cleanup_profile("p_0001");
    assert!(state.profile("p_0001").is_none());
    assert!(state.profile("p_0002").is_some());
    assert_eq!(
        state
            .feed
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        vec!["feed_bot_kept", "feed_other_kept"]
    );
    assert!(state.feed.contains(&other_profile_feed));
    state.cleanup_profile("p_0001");
    assert_eq!(state.feed.len(), 2);

    state.prune_inactive_bot_stats(&bots);
    assert_eq!(
        state
            .bot_stats
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["bot_1"]
    );
    let bot_before = state.bot_stats.get("bot_1").cloned();
    state.prune_inactive_bot_stats(&bots);
    assert_eq!(state.bot_stats.get("bot_1").cloned(), bot_before);
}

#[test]
fn npc_actor_state_roundtrips_validates_bounds_and_evicts_without_abort() {
    let mut valid = valid_state();
    valid.next_serial = 5;
    valid.npc_actors.insert(
        "bot_npc_1".to_string(),
        NpcGameActorState {
            history: vec![sample_case_record("game_000004", 4)],
            stats: sample_stats(),
        },
    );
    valid.validate_invariants().expect("valid npc actor state");
    let encoded = serde_json::to_vec(&valid).expect("npc state serializes");
    let decoded: GamesState = serde_json::from_slice(&encoded).expect("npc state decodes");
    assert_eq!(decoded, valid);
    assert_eq!(
        decoded.npc_state("bot_npc_1").map(|npc| npc.history.len()),
        Some(1)
    );
    assert_eq!(
        decoded
            .npc_state("bot_npc_1")
            .map(NpcGameActorState::latest_history_serial),
        Some(4)
    );

    let mut too_many_history = valid_state();
    let history: Vec<GameRecord> = (0..=GAME_NPC_HISTORY_LIMIT)
        .map(|index| {
            let serial = u64::try_from(index + 4).expect("serial");
            sample_case_record(&format!("game_{serial:06}"), serial)
        })
        .collect();
    let last_serial = u64::try_from(GAME_NPC_HISTORY_LIMIT + 4).expect("serial");
    too_many_history.next_serial = last_serial + 1;
    too_many_history.npc_actors.insert(
        "bot_npc_1".to_string(),
        NpcGameActorState {
            history,
            stats: ProfileGameStats::default(),
        },
    );
    assert!(validation_error(&too_many_history).contains("npc actor `bot_npc_1` history"));

    let mut duplicate_id = valid_state();
    duplicate_id.npc_actors.insert(
        "bot_npc_1".to_string(),
        NpcGameActorState {
            history: vec![sample_case_record("game_000001", 1)],
            stats: ProfileGameStats::default(),
        },
    );
    assert!(validation_error(&duplicate_id).contains("duplicate game record id"));

    let mut bad_serial = valid_state();
    bad_serial.next_serial = 5;
    bad_serial.npc_actors.insert(
        "bot_npc_1".to_string(),
        NpcGameActorState {
            history: vec![sample_case_record("game_000005", 5)],
            stats: ProfileGameStats::default(),
        },
    );
    assert!(validation_error(&bad_serial).contains("serial"));

    let mut negative_stats = valid_state();
    negative_stats.npc_actors.insert(
        "bot_npc_1".to_string(),
        NpcGameActorState {
            history: Vec::new(),
            stats: ProfileGameStats {
                case_spend_cents: -1,
                ..ProfileGameStats::default()
            },
        },
    );
    assert!(validation_error(&negative_stats).contains("non-negative"));

    let mut too_many_actors = GamesState::default();
    for index in 0..=GAME_NPC_ACTORS_MAX {
        too_many_actors
            .npc_actors
            .insert(format!("bot_{index:05}"), NpcGameActorState::default());
    }
    assert!(validation_error(&too_many_actors).contains("npc_actors contains"));

    let mut pushes = GamesState::default();
    pushes.next_serial = 100;
    for serial in 1..=u64::try_from(GAME_NPC_HISTORY_LIMIT + 2).expect("limit") {
        assert!(pushes.push_npc_history(
            "bot_npc_1",
            sample_case_record(&format!("game_{serial:06}"), serial),
        ));
    }
    let npc = pushes.npc_state("bot_npc_1").expect("npc state");
    assert_eq!(npc.history.len(), GAME_NPC_HISTORY_LIMIT);
    assert_eq!(
        npc.history.first().map(|record| record.id().to_string()),
        Some(format!("game_{:06}", GAME_NPC_HISTORY_LIMIT + 2))
    );

    // Full actor map gracefully evicts the least-recently-active entry rather
    // than aborting real game execution.
    let mut full = GamesState::default();
    full.next_serial = 10;
    for index in 0..GAME_NPC_ACTORS_MAX {
        full.npc_actors
            .insert(format!("bot_{index:05}"), NpcGameActorState::default());
    }
    full.npc_state_mut_or_insert("bot_00000")
        .history
        .push(sample_case_record("game_000001", 1));
    assert!(full.push_npc_history("bot_new", sample_case_record("game_000002", 2),));
    assert_eq!(full.npc_actors.len(), GAME_NPC_ACTORS_MAX);
    assert!(full.npc_state("bot_new").is_some());
    assert!(
        full.npc_state("bot_00000").is_some(),
        "recent actor survives"
    );
    assert!(
        full.npc_state("bot_00001").is_none(),
        "stale empty actor evicted"
    );
    full.validate_invariants()
        .expect("evicted bounded state stays valid");
}

#[test]
fn compact_outcome_serializes_as_compact_array_and_matches_wire() {
    let unique_wire = GameOutcomeWire {
        kind: OutcomeKind::Instance,
        item_id: "inst_000001".to_string(),
        sku: "skin-24736fc09703_fn_normal".to_string(),
        display_name: None,
        estimated_value_cents: 1_250,
        roll_bps: 4_321,
        float_micro: Some(123_456),
        pattern_tier: Some("ruby".to_string()),
        pattern_seed: Some(42),
    };
    let wire_value = serde_json::to_value(&unique_wire).expect("wire serializes");
    assert_eq!(wire_value["kind"], "instance");
    assert_eq!(wire_value["float_micro"], 123_456);
    assert_eq!(wire_value["pattern_tier"], "ruby");
    assert_eq!(wire_value["pattern_seed"], 42);

    let compact = CompactOutcome::from_wire(&unique_wire);
    let raw = serde_json::to_value(&compact).expect("compact serializes");
    assert!(raw.is_array(), "compact outcome must be a JSON array");
    let array = raw.as_array().expect("array");
    assert_eq!(array.len(), 8);
    assert_eq!(
        raw,
        json!([
            "i",
            "inst_000001",
            "skin-24736fc09703_fn_normal",
            1250,
            4321,
            123_456,
            "ruby",
            42
        ])
    );
    let encoded = serde_json::to_string(&compact).expect("compact string");
    let decoded: CompactOutcome = serde_json::from_str(&encoded).expect("compact decodes");
    assert_eq!(decoded, compact);
    assert_eq!(decoded.to_wire(), unique_wire);

    let stack_wire = GameOutcomeWire {
        kind: OutcomeKind::Stack,
        item_id: "stack_000001".to_string(),
        sku: "sticker-34_stack".to_string(),
        display_name: None,
        estimated_value_cents: 500,
        roll_bps: 999,
        float_micro: None,
        pattern_tier: None,
        pattern_seed: None,
    };
    let stack_json = serde_json::to_value(&stack_wire).expect("stack wire serializes");
    let object = stack_json.as_object().expect("object");
    assert!(!object.contains_key("float_micro"));
    assert!(!object.contains_key("pattern_tier"));
    assert!(!object.contains_key("pattern_seed"));
    let stack_compact = CompactOutcome::from_wire(&stack_wire);
    assert_eq!(
        serde_json::to_value(&stack_compact).expect("compact j"),
        json!([
            "s",
            "stack_000001",
            "sticker-34_stack",
            500,
            999,
            null,
            null,
            null
        ])
    );
    assert_eq!(stack_compact.to_wire(), stack_wire);

    let manual: CompactOutcome =
        serde_json::from_str(r#"["s","stk","sku",500,999,null,null,null]"#).expect("manual decode");
    assert_eq!(
        manual,
        CompactOutcome {
            kind: OutcomeKind::Stack,
            item_id: "stk".to_string(),
            sku: "sku".to_string(),
            estimated_value_cents: 500,
            roll_bps: 999,
            float_micro: None,
            pattern_tier: None,
            pattern_seed: None,
        }
    );
    assert!(
        serde_json::from_str::<CompactOutcome>("[\"x\",\"a\",\"b\",1,2,null,null,null]").is_err()
    );
    assert!(serde_json::from_str::<CompactOutcome>("[\"i\",\"a\",\"b\",1,2]").is_err());
}

#[test]
fn game_record_variants_serialize_with_kind_tag() {
    let case = sample_case_record("game_000001", 1);
    let case_value = serde_json::to_value(&case).expect("case serializes");
    assert_eq!(case_value["kind"], "case_open");
    assert!(case_value["outcomes"][0].is_array());
    assert_eq!(case.id(), "game_000001");
    assert_eq!(case.serial(), 1);
    assert_eq!(case.kind_str(), "case_open");
    assert_eq!(
        serde_json::from_value::<GameRecord>(case_value).expect("case decodes"),
        case
    );

    let upgrade = sample_upgrade_record("game_000002", 2);
    let upgrade_value = serde_json::to_value(&upgrade).expect("upgrade serializes");
    assert_eq!(upgrade_value["kind"], "upgrade");
    assert_eq!(upgrade.id(), "game_000002");
    assert_eq!(upgrade.serial(), 2);
    assert_eq!(upgrade.kind_str(), "upgrade");
    assert!(upgrade_value["delivered"].is_array());
    assert_eq!(
        serde_json::from_value::<GameRecord>(upgrade_value).expect("upgrade decodes"),
        upgrade
    );

    let battle = sample_battle_record("game_000003", 3);
    let battle_value = serde_json::to_value(&battle).expect("battle serializes");
    assert_eq!(battle_value["kind"], "battle");
    assert_eq!(battle.id(), "game_000003");
    assert_eq!(battle.serial(), 3);
    assert_eq!(battle.kind_str(), "battle");
    assert!(battle_value["seats"][0]["outcomes"][0]["outcome"].is_array());
    assert_eq!(
        serde_json::from_value::<GameRecord>(battle_value).expect("battle decodes"),
        battle
    );

    assert!(case.serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    assert!(upgrade.serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    assert!(battle.serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
}

#[test]
fn preferences_patch_canonical_json_and_shape_validation() {
    let absent: GamePreferencesPatch = serde_json::from_str("{}").expect("empty patch");
    assert_eq!(
        serde_json::to_string(&absent).expect("empty patch json"),
        "{}"
    );

    let explicit_null: GamePreferencesPatch =
        serde_json::from_str(r#"{"auto_sell_threshold_cents":null}"#).expect("null patch");
    assert_eq!(explicit_null.auto_sell_threshold_cents, Some(None));
    assert_eq!(
        serde_json::to_string(&explicit_null).expect("null patch json"),
        r#"{"auto_sell_threshold_cents":null}"#
    );
    assert_ne!(
        serde_json::to_string(&absent).expect("absent json"),
        serde_json::to_string(&explicit_null).expect("null json")
    );

    let set: GamePreferencesPatch = serde_json::from_str(
        r#"{"favorite_case_ids":["gcase_0001"],"favorite_target_skus":["sku"],"instant_resolve":true,"default_battle_mode":"underdog","auto_sell_threshold_cents":500}"#,
    )
    .expect("full patch");
    assert_eq!(set.favorite_case_ids, Some(vec!["gcase_0001".to_string()]));
    assert_eq!(set.favorite_target_skus, Some(vec!["sku".to_string()]));
    assert_eq!(set.instant_resolve, Some(true));
    assert_eq!(set.default_battle_mode, Some(BattleMode::Underdog));
    assert_eq!(set.auto_sell_threshold_cents, Some(Some(500)));
    let roundtrip: GamePreferencesPatch =
        serde_json::from_str(&serde_json::to_string(&set).expect("set json")).expect("set decodes");
    assert_eq!(roundtrip, set);
    assert!(serde_json::from_str::<GamePreferencesPatch>(r#"{"stop_on_win":true}"#).is_err());

    validate_preferences_shape(&GamesPreferences::default()).expect("default prefs valid");
    let boundary = GamesPreferences {
        favorite_case_ids: (0..GAME_PREFERENCES_MAX_FAVORITES)
            .map(|index| format!("gcase_{index:04}"))
            .collect(),
        favorite_target_skus: (0..GAME_PREFERENCES_MAX_FAVORITES)
            .map(|index| format!("sku_{index}"))
            .collect(),
        instant_resolve: true,
        default_battle_mode: BattleMode::Underdog,
        auto_sell_threshold_cents: Some(MAX_PRICE_CENTS),
    };
    validate_preferences_shape(&boundary).expect("boundary prefs valid");

    let mut too_many = boundary.clone();
    too_many.favorite_target_skus.push("extra".to_string());
    assert!(
        validate_preferences_shape(&too_many)
            .expect_err("too many")
            .to_string()
            .contains("favorite_target_skus")
    );

    let mut duplicate_case = GamesPreferences::default();
    duplicate_case.favorite_case_ids = vec!["gcase_0001".to_string(), "gcase_0001".to_string()];
    assert!(
        validate_preferences_shape(&duplicate_case)
            .expect_err("duplicate")
            .to_string()
            .contains("favorite_case_ids")
    );

    let mut duplicate_target = GamesPreferences::default();
    duplicate_target.favorite_target_skus = vec!["sku".to_string(), "sku".to_string()];
    assert!(
        validate_preferences_shape(&duplicate_target)
            .expect_err("duplicate")
            .to_string()
            .contains("favorite_target_skus")
    );

    let mut empty_case = GamesPreferences::default();
    empty_case.favorite_case_ids = vec!["   ".to_string()];
    assert!(validate_preferences_shape(&empty_case).is_err());

    let mut long_target = GamesPreferences::default();
    long_target.favorite_target_skus = vec!["s".repeat(65)];
    assert!(validate_preferences_shape(&long_target).is_err());

    for threshold in [0, -1, MAX_PRICE_CENTS + 1] {
        let mut bad_threshold = GamesPreferences::default();
        bad_threshold.auto_sell_threshold_cents = Some(threshold);
        assert!(validate_preferences_shape(&bad_threshold).is_err());
    }
    let mut cleared = GamesPreferences::default();
    cleared.auto_sell_threshold_cents = None;
    validate_preferences_shape(&cleared).expect("none threshold valid");
}

#[test]
fn season_and_stats_helpers_update_best_fields_with_earliest_tie() {
    let mut stats = ProfileGameStats::default();
    stats.record_pull(500, 100);
    assert_eq!(stats.largest_single_pull_value_cents, 500);
    assert_eq!(stats.largest_single_pull_at_ms, 100);
    stats.record_pull(400, 200);
    assert_eq!(stats.largest_single_pull_value_cents, 500);
    assert_eq!(stats.largest_single_pull_at_ms, 100);
    stats.record_pull(500, 300);
    assert_eq!(stats.largest_single_pull_value_cents, 500);
    assert_eq!(stats.largest_single_pull_at_ms, 100);
    stats.record_pull(600, 400);
    assert_eq!(stats.largest_single_pull_value_cents, 600);
    assert_eq!(stats.largest_single_pull_at_ms, 400);

    stats.record_upgrade_win(1_000, 500, 100);
    assert_eq!(stats.largest_upgrade_value_cents, 1_000);
    assert_eq!(stats.largest_upgrade_value_at_ms, 100);
    assert_eq!(stats.best_upgrade_multiplier_bps, 20_000);
    assert_eq!(stats.best_upgrade_multiplier_at_ms, 100);
    stats.record_upgrade_win(500, 500, 200);
    assert_eq!(stats.largest_upgrade_value_cents, 1_000);
    assert_eq!(stats.largest_upgrade_value_at_ms, 100);
    assert_eq!(stats.best_upgrade_multiplier_bps, 20_000);
    assert_eq!(stats.best_upgrade_multiplier_at_ms, 100);
    stats.record_upgrade_win(1_200, 400, 300);
    assert_eq!(stats.largest_upgrade_value_cents, 1_200);
    assert_eq!(stats.largest_upgrade_value_at_ms, 300);
    assert_eq!(stats.best_upgrade_multiplier_bps, 30_000);
    assert_eq!(stats.best_upgrade_multiplier_at_ms, 300);
    stats.record_upgrade_win(2_000, 0, 400);
    assert_eq!(stats.largest_upgrade_value_cents, 2_000);
    assert_eq!(stats.best_upgrade_multiplier_bps, 30_000);

    assert_eq!(SeasonProgress::season_index_for(0), 0);
    assert_eq!(SeasonProgress::season_index_for(1), 1);
    assert_eq!(SeasonProgress::season_index_for(4), 0);
    assert_eq!(SeasonProgress::season_index_for(30), 2);
    let mut season = SeasonProgress::default();
    season.reset_for(31);
    assert_eq!(season.season_number, 31);
    assert_eq!(season.season_index, 3);
    assert_eq!(season.xp, 0);
    assert_eq!(season.claimed_tiers_mask, 0);
    assert_eq!(season.xp_at_ms, 0);

    season.record_xp(5, 100);
    assert_eq!(season.xp, 5);
    assert_eq!(season.xp_at_ms, 100);
    season.record_pull(100, 100);
    assert_eq!(season.largest_pull_value_cents, 100);
    assert_eq!(season.largest_pull_at_ms, 100);
    season.record_pull(100, 200);
    assert_eq!(season.largest_pull_at_ms, 100);
    season.record_pull(250, 300);
    assert_eq!(season.largest_pull_value_cents, 250);
    assert_eq!(season.largest_pull_at_ms, 300);
    season.record_upgrade_win(200, 3_000, 100);
    assert_eq!(season.upgrade_wins, 1);
    assert_eq!(season.largest_upgrade_value_cents, 200);
    assert_eq!(season.largest_upgrade_multiplier_bps, 3_000);
    assert_eq!(season.largest_upgrade_at_ms, 100);
    assert_eq!(season.last_upgrade_win_at_ms, 100);
    season.record_upgrade_win(100, 4_000, 200);
    assert_eq!(season.upgrade_wins, 2);
    assert_eq!(season.largest_upgrade_value_cents, 200);
    assert_eq!(season.largest_upgrade_multiplier_bps, 4_000);
    assert_eq!(season.largest_upgrade_at_ms, 200);
    assert_eq!(season.last_upgrade_win_at_ms, 200);
    season.record_battle_win(BattleMode::Highest, 100);
    assert_eq!(season.battle_wins, 1);
    assert_eq!(season.underdog_wins, 0);
    assert_eq!(season.last_battle_win_at_ms, 100);
    assert_eq!(season.last_underdog_win_at_ms, 0);
    season.record_battle_win(BattleMode::Underdog, 200);
    assert_eq!(season.battle_wins, 2);
    assert_eq!(season.underdog_wins, 1);
    assert_eq!(season.last_battle_win_at_ms, 200);
    assert_eq!(season.last_underdog_win_at_ms, 200);
}

#[test]
fn game_error_codes_and_ledger_kinds_contract() {
    let cases: Vec<(WorldError, &str)> = vec![
        (
            WorldError::InvalidGameRequest("x".into()),
            "invalid_game_request",
        ),
        (WorldError::GamesUnavailable, "games_unavailable"),
        (
            WorldError::InvalidGamePreferences("x".into()),
            "invalid_game_preferences",
        ),
        (
            WorldError::InvalidUpgradePlan("x".into()),
            "invalid_upgrade_plan",
        ),
        (
            WorldError::UpgradeTargetInvalid("x".into()),
            "upgrade_target_invalid",
        ),
        (
            WorldError::UpgradeTargetTooCheap,
            "upgrade_target_too_cheap",
        ),
        (WorldError::UpgradeChanceTooLow, "upgrade_chance_too_low"),
        (WorldError::UpgradeTooManyItems, "upgrade_too_many_items"),
        (
            WorldError::UpgradeItemUnavailable("x".into()),
            "upgrade_item_unavailable",
        ),
        (
            WorldError::GameResultActionFailed {
                item_id: "item_1".into(),
                code: "item_locked".into(),
                message: "locked".into(),
            },
            "game_result_action_failed",
        ),
        (
            WorldError::GameCaseNotFound("gcase_0001".into()),
            "game_case_not_found",
        ),
        (
            WorldError::GameCaseUnavailableSeason("gcase_0001".into()),
            "game_case_unavailable_season",
        ),
        (
            WorldError::GameCaseUnavailableEvent("gcase_0001".into()),
            "game_case_unavailable_event",
        ),
        (
            WorldError::InsufficientBattleBots {
                requested: 3,
                available: 1,
            },
            "insufficient_battle_bots",
        ),
        (WorldError::StaleSeasonClaim, "stale_season_claim"),
    ];
    for (error, expected) in cases {
        assert_eq!(error.code(), expected);
    }
    let failed = WorldError::GameResultActionFailed {
        item_id: "item_1".into(),
        code: "item_locked".into(),
        message: "locked".into(),
    };
    assert_eq!(failed.to_string(), "locked");

    assert!(!LedgerKind::GameCaseOpen.is_external_inflow());
    assert!(!LedgerKind::GameBattleEntry.is_external_inflow());
    assert_eq!(
        serde_json::to_string(&LedgerKind::GameCaseOpen).expect("ledger json"),
        "\"game_case_open\""
    );
    assert_eq!(
        serde_json::to_string(&LedgerKind::GameBattleEntry).expect("ledger json"),
        "\"game_battle_entry\""
    );
    assert_eq!(
        serde_json::from_str::<LedgerKind>("\"game_case_open\"").expect("ledger decode"),
        LedgerKind::GameCaseOpen
    );
    assert_eq!(
        serde_json::from_str::<LedgerKind>("\"game_battle_entry\"").expect("ledger decode"),
        LedgerKind::GameBattleEntry
    );
    assert_eq!(WorldError::ProfileNotFound.code(), "profile_not_found");
}
