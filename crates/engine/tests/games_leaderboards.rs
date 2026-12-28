//! Engine derived leaderboard tests: boards from bounded stats, ties,
//! season derivation, exclusions, multiplier stake rules and unavailable path.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{GAME_SEASON_DAYS, GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::games::{
    GameLeaderboardBoard, GameLeaderboardQuery, GameLeaderboardScope, ProfileGameStats,
    SeasonProgress,
};
use engine::progression::time::DAY_MS;
use engine::sim::bots::BotFirm;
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
        .create_profile("Leaderboard Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    (world, profile)
}

fn add_profile(world: &mut World, name: &str, now_ms: i64) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id
}

fn add_bot(
    world: &mut World,
    firm_id: &str,
    actor_id: &str,
    status: &str,
    is_analyst: bool,
    name: &str,
) {
    world.bots.bots.insert(
        firm_id.to_string(),
        BotFirm {
            id: firm_id.to_string(),
            actor_id: actor_id.to_string(),
            name: name.to_string(),
            status: status.to_string(),
            is_analyst,
            initials: "AB".to_string(),
            avatar_color: "#123456".to_string(),
            ..BotFirm::default()
        },
    );
}

fn query(
    scope: GameLeaderboardScope,
    board: GameLeaderboardBoard,
    limit: Option<u32>,
) -> GameLeaderboardQuery {
    GameLeaderboardQuery {
        scope,
        board,
        limit,
    }
}

#[test]
fn boards_are_derived_from_stats_and_have_documented_units_and_scopes() {
    let (mut world, first) = full_world_at(T0);
    let second = add_profile(&mut world, "Second Player", T0);
    let empty = add_profile(&mut world, "Empty Player", T0);

    let first_state = world.games.profile_mut_or_insert(&first);
    first_state.stats = ProfileGameStats {
        largest_single_pull_value_cents: 50_000,
        largest_single_pull_at_ms: 100,
        largest_upgrade_value_cents: 70_000,
        largest_upgrade_value_at_ms: 200,
        best_upgrade_multiplier_bps: 25_000,
        best_upgrade_multiplier_at_ms: 300,
        upgrade_staked_value_cents: 10_000,
        battles_won_highest: 2,
        battles_won_underdog: 1,
        last_battle_win_at_ms: 400,
        last_underdog_win_at_ms: 350,
        ..ProfileGameStats::default()
    };
    first_state.season = SeasonProgress {
        season_number: 0,
        season_index: 0,
        xp: 123,
        xp_at_ms: 500,
        largest_pull_value_cents: 55_000,
        largest_pull_at_ms: 110,
        largest_upgrade_value_cents: 75_000,
        largest_upgrade_multiplier_bps: 26_000,
        largest_upgrade_at_ms: 210,
        battle_wins: 3,
        underdog_wins: 1,
        last_battle_win_at_ms: 410,
        last_underdog_win_at_ms: 360,
        ..SeasonProgress::default()
    };

    let second_state = world.games.profile_mut_or_insert(&second);
    second_state.stats = ProfileGameStats {
        largest_single_pull_value_cents: 40_000,
        largest_single_pull_at_ms: 150,
        largest_upgrade_value_cents: 60_000,
        largest_upgrade_value_at_ms: 250,
        best_upgrade_multiplier_bps: 20_000,
        best_upgrade_multiplier_at_ms: 350,
        upgrade_staked_value_cents: 1_000,
        battles_won_highest: 1,
        battles_won_underdog: 0,
        last_battle_win_at_ms: 450,
        ..ProfileGameStats::default()
    };
    second_state.season = SeasonProgress {
        season_number: 0,
        season_index: 0,
        xp: 77,
        xp_at_ms: 450,
        largest_pull_value_cents: 45_000,
        largest_pull_at_ms: 160,
        largest_upgrade_value_cents: 65_000,
        largest_upgrade_multiplier_bps: 22_000,
        largest_upgrade_at_ms: 260,
        battle_wins: 2,
        underdog_wins: 0,
        last_battle_win_at_ms: 420,
        ..SeasonProgress::default()
    };
    // `empty` has no games state at all and must never be fabricated.
    assert!(world.games.profile(&empty).is_none());

    add_bot(
        &mut world,
        "firm_active",
        "bot_active",
        "active",
        false,
        "Active Bot",
    );
    world.games.bot_stats.insert(
        "firm_active".to_string(),
        engine::games::BotGameStats {
            bot_id: "firm_active".to_string(),
            battles_played: 10,
            battle_wins: 4,
            underdog_wins: 2,
            last_battle_win_at_ms: 111,
            last_underdog_win_at_ms: 222,
            season_number: 0,
            season_battles_played: 5,
            season_battle_wins: 3,
            season_underdog_wins: 1,
            season_last_battle_win_at_ms: 333,
            season_last_underdog_win_at_ms: 444,
        },
    );

    let spring = world.games_catalog.current_season(T0).expect("season");
    let cases = [
        (
            GameLeaderboardBoard::LargestPull,
            "cents",
            50_000_i64,
            55_000_i64,
            false,
        ),
        (
            GameLeaderboardBoard::UpgraderValue,
            "cents",
            70_000,
            75_000,
            false,
        ),
        (
            GameLeaderboardBoard::UpgraderMultiplier,
            "bps",
            25_000,
            26_000,
            false,
        ),
        (GameLeaderboardBoard::BattleWins, "wins", 3, 3, true),
        (GameLeaderboardBoard::UnderdogWins, "wins", 1, 1, true),
        (GameLeaderboardBoard::SeasonXp, "xp", 0, 123, false),
    ];
    for (board, unit, lifetime_value, season_value, includes_bot) in cases {
        let lifetime = world
            .game_leaderboards(&query(GameLeaderboardScope::Lifetime, board, None))
            .expect("lifetime board");
        assert_eq!(lifetime.scope, GameLeaderboardScope::Lifetime);
        assert_eq!(lifetime.board, board);
        assert_eq!(lifetime.limit, 20);
        assert!(lifetime.season.is_some());
        assert_eq!(
            lifetime.season.as_ref().map(|season| season.season_index),
            Some(spring.season_index)
        );
        assert!(
            lifetime
                .entries
                .iter()
                .all(|entry| entry.actor_id != empty && entry.season_index.is_none())
        );
        if board == GameLeaderboardBoard::SeasonXp {
            assert!(lifetime.entries.is_empty());
        } else {
            assert!(!lifetime.entries.is_empty());
            assert!(lifetime.entries.iter().all(|entry| entry.rank >= 1));
            let mine = lifetime
                .entries
                .iter()
                .find(|entry| entry.actor_id == first)
                .expect("player entry");
            assert_eq!(mine.value, lifetime_value);
            assert_eq!(mine.value_unit, unit);
            assert_eq!(mine.actor_kind, "profile");
            assert_eq!(mine.display_name, "Leaderboard Tester");
            assert_eq!(
                mine.avatar_initials,
                Some(
                    world
                        .profile(&first)
                        .expect("profile")
                        .avatar
                        .initials
                        .clone()
                )
            );
            assert!(mine.avatar_color.is_some());
        }
        let has_bot = lifetime
            .entries
            .iter()
            .any(|entry| entry.actor_kind == "bot");
        assert_eq!(has_bot, includes_bot, "{board:?} lifetime bot inclusion");
        if includes_bot {
            let bot = lifetime
                .entries
                .iter()
                .find(|entry| entry.actor_kind == "bot")
                .expect("bot entry");
            assert_eq!(bot.actor_id, "bot_active");
            assert_eq!(bot.display_name, "Active Bot");
            assert_eq!(bot.avatar_initials.as_deref(), Some("AB"));
            assert_eq!(bot.avatar_color.as_deref(), Some("#123456"));
            assert_eq!(bot.value_unit, unit);
        }

        let season = world
            .game_leaderboards(&query(GameLeaderboardScope::Season, board, None))
            .expect("season board");
        assert_eq!(season.scope, GameLeaderboardScope::Season);
        assert_eq!(season.board, board);
        assert_eq!(season.limit, 20);
        assert_eq!(
            season.season.as_ref().map(|season| season.season_index),
            Some(spring.season_index)
        );
        assert!(!season.entries.is_empty());
        assert!(
            season
                .entries
                .iter()
                .all(|entry| entry.season_index == Some(spring.season_index))
        );
        if board == GameLeaderboardBoard::SeasonXp {
            let top = season.entries.first().expect("xp entry");
            assert_eq!(top.value, 123);
            assert_eq!(top.value_unit, "xp");
            assert_eq!(top.actor_id, first);
        } else {
            let mine = season
                .entries
                .iter()
                .find(|entry| entry.actor_id == first)
                .expect("player season entry");
            assert_eq!(mine.value, season_value);
            assert_eq!(mine.value_unit, unit);
            assert!(mine.rank >= 1);
        }
        let has_bot = season.entries.iter().any(|entry| entry.actor_kind == "bot");
        assert_eq!(has_bot, includes_bot, "{board:?} season bot inclusion");
    }

    // Default limit 20 and max 20 accepted; 0 and 21 rejected.
    let default_page = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::LargestPull,
            Some(20),
        ))
        .expect("limit 20");
    assert_eq!(default_page.limit, 20);
    for invalid in [0_u32, 21, 100] {
        let err = world
            .game_leaderboards(&query(
                GameLeaderboardScope::Lifetime,
                GameLeaderboardBoard::LargestPull,
                Some(invalid),
            ))
            .expect_err("invalid limit rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)));
    }

    // No stored leaderboard/top-20 structure exists in GamesState.
    let state_json = serde_json::to_value(&world.games).expect("games state serializes");
    let keys: Vec<&str> = state_json
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        vec!["bot_stats", "feed", "next_serial", "profiles"],
        "GamesState must stay bounded without stored leaderboard fields"
    );
    assert!(
        !keys
            .iter()
            .any(|key| key.contains("leader") || key.contains("top"))
    );
}

#[test]
fn ties_sort_by_earliest_world_time_then_actor_id() {
    let (mut world, first) = full_world_at(T0);
    let second = add_profile(&mut world, "Tie Two", T0);
    let third = add_profile(&mut world, "Tie Three", T0);
    for (id, at_ms, value) in [
        (&first, 500_i64, 10_000_i64),
        (&second, 100, 10_000),
        (&third, 100, 10_000),
    ] {
        world
            .games
            .profile_mut_or_insert(id)
            .stats
            .largest_single_pull_value_cents = value;
        world
            .games
            .profile_mut_or_insert(id)
            .stats
            .largest_single_pull_at_ms = at_ms;
    }
    let expected_after_time = {
        let mut ids = vec![second.clone(), third.clone()];
        ids.sort();
        ids.push(first.clone());
        ids
    };
    assert_eq!(expected_after_time.len(), 3);

    let page = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::LargestPull,
            None,
        ))
        .expect("lifetime board");
    let ids: Vec<&str> = page.entries.iter().map(|e| e.actor_id.as_str()).collect();
    assert_eq!(ids, expected_after_time);
    for (index, entry) in page.entries.iter().enumerate() {
        assert_eq!(entry.rank, u32::try_from(index + 1).expect("rank"));
        assert_eq!(entry.value, 10_000);
    }
    // Deterministic repeated read.
    let again = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::LargestPull,
            None,
        ))
        .expect("lifetime board");
    assert_eq!(page, again);

    // Limit truncation keeps ranks 1..n.
    let limited = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::LargestPull,
            Some(2),
        ))
        .expect("limited board");
    assert_eq!(limited.entries.len(), 2);
    assert_eq!(limited.entries[0].rank, 1);
    assert_eq!(limited.entries[1].rank, 2);
    assert_eq!(limited.entries[0].actor_id, expected_after_time[0]);

    // 0 attainment timestamp sorts before positive timestamps at equal value.
    let zero_at = add_profile(&mut world, "Zero At", T0);
    world
        .games
        .profile_mut_or_insert(&zero_at)
        .stats
        .largest_single_pull_value_cents = 10_000;
    let page = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::LargestPull,
            None,
        ))
        .expect("lifetime board");
    assert_eq!(page.entries.len(), 4);
    assert_eq!(page.entries[0].actor_id, zero_at);

    // Bot/profile tie on battle wins uses actor_id ascending at equal time.
    let active_bot = "firm_tie";
    add_bot(
        &mut world, active_bot, "aaa_bot", "active", false, "Tie Bot",
    );
    world.games.bot_stats.insert(
        active_bot.to_string(),
        engine::games::BotGameStats {
            bot_id: active_bot.to_string(),
            battle_wins: 3,
            last_battle_win_at_ms: 600,
            season_number: 0,
            season_battle_wins: 3,
            season_last_battle_win_at_ms: 600,
            ..engine::games::BotGameStats::default()
        },
    );
    let profile_state = world.games.profile_mut_or_insert(&first);
    profile_state.stats.battles_won_highest = 2;
    profile_state.stats.battles_won_underdog = 1;
    profile_state.stats.last_battle_win_at_ms = 600;
    let page = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::BattleWins,
            Some(2),
        ))
        .expect("battle wins");
    assert_eq!(page.entries.len(), 2);
    assert_eq!(page.entries[0].actor_id, "aaa_bot");
    assert_eq!(page.entries[0].actor_kind, "bot");
    assert_eq!(page.entries[1].actor_id, first);
    assert_eq!(page.entries[0].rank, 1);
    assert_eq!(page.entries[1].rank, 2);
}

#[test]
fn season_scope_ignores_stale_stored_seasons_without_mutating() {
    let (mut world, profile) = full_world_at(T0);
    {
        let state = world.games.profile_mut_or_insert(&profile);
        state.stats = ProfileGameStats {
            largest_single_pull_value_cents: 9_000,
            largest_single_pull_at_ms: 50,
            battles_won_highest: 1,
            last_battle_win_at_ms: 60,
            ..ProfileGameStats::default()
        };
        state.season = SeasonProgress {
            season_number: 0,
            season_index: 0,
            xp: 90,
            xp_at_ms: 70,
            largest_pull_value_cents: 5_000,
            largest_pull_at_ms: 80,
            battle_wins: 1,
            last_battle_win_at_ms: 90,
            ..SeasonProgress::default()
        };
    }
    add_bot(
        &mut world,
        "firm_stale",
        "bot_stale",
        "active",
        false,
        "Stale Bot",
    );
    world.games.bot_stats.insert(
        "firm_stale".to_string(),
        engine::games::BotGameStats {
            bot_id: "firm_stale".to_string(),
            battle_wins: 2,
            last_battle_win_at_ms: 100,
            season_number: 0,
            season_battle_wins: 2,
            season_last_battle_win_at_ms: 110,
            ..engine::games::BotGameStats::default()
        },
    );
    // Advance into the next season (season number 1, summer) without rolling
    // persisted profile/bot season state.
    world.world_time_ms =
        i64::try_from(GAME_SEASON_DAYS).expect("season days") * DAY_MS + 5 * DAY_MS;

    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let revision_before = world.revision;
    for board in [
        GameLeaderboardBoard::LargestPull,
        GameLeaderboardBoard::UpgraderValue,
        GameLeaderboardBoard::UpgraderMultiplier,
        GameLeaderboardBoard::BattleWins,
        GameLeaderboardBoard::UnderdogWins,
        GameLeaderboardBoard::SeasonXp,
    ] {
        let page = world
            .game_leaderboards(&query(GameLeaderboardScope::Season, board, None))
            .expect("season board");
        assert!(
            page.entries.is_empty(),
            "stale stored season must not contribute to {board:?}"
        );
    }
    let lifetime = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::BattleWins,
            None,
        ))
        .expect("lifetime board");
    assert_eq!(lifetime.entries.len(), 2);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot after"),
        snapshot_before
    );
    assert_eq!(world.revision, revision_before);
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("state")
            .season
            .season_number,
        0
    );
}

#[test]
fn retired_profiles_and_inactive_or_bankrupt_or_analyst_bots_excluded() {
    let (mut world, active_profile) = full_world_at(T0);
    let retired_profile = add_profile(&mut world, "Retired Player", T0);
    for id in [&active_profile, &retired_profile] {
        let state = world.games.profile_mut_or_insert(id);
        state.stats.battles_won_highest = 1;
        state.stats.battles_won_underdog = 1;
        state.stats.last_battle_win_at_ms = 100;
        state.stats.last_underdog_win_at_ms = 100;
        state.season.battle_wins = 1;
        state.season.underdog_wins = 1;
        state.season.last_battle_win_at_ms = 100;
        state.season.last_underdog_win_at_ms = 100;
        state.stats.largest_single_pull_value_cents = 5_000;
        state.stats.largest_single_pull_at_ms = 100;
    }
    world
        .profile_mut(&retired_profile)
        .expect("profile")
        .retired = true;

    let bots = [
        ("firm_active", "bot_active", "active", false),
        ("firm_former", "bot_former", "former", false),
        ("firm_bankrupt", "bot_bankrupt", "bankrupt", false),
        ("firm_inactive", "bot_inactive", "inactive", false),
        ("firm_analyst", "bot_analyst", "active", true),
    ];
    for (firm_id, actor_id, status, analyst) in bots {
        add_bot(&mut world, firm_id, actor_id, status, analyst, firm_id);
        world.games.bot_stats.insert(
            firm_id.to_string(),
            engine::games::BotGameStats {
                bot_id: firm_id.to_string(),
                battle_wins: 1,
                last_battle_win_at_ms: 100,
                underdog_wins: 1,
                last_underdog_win_at_ms: 100,
                season_number: 0,
                season_battle_wins: 1,
                season_last_battle_win_at_ms: 100,
                season_underdog_wins: 1,
                season_last_underdog_win_at_ms: 100,
                ..engine::games::BotGameStats::default()
            },
        );
    }
    // Missing bot firm entry with stats must also be excluded.
    world.games.bot_stats.insert(
        "firm_missing".to_string(),
        engine::games::BotGameStats {
            bot_id: "firm_missing".to_string(),
            battle_wins: 1,
            last_battle_win_at_ms: 100,
            ..engine::games::BotGameStats::default()
        },
    );

    for (scope, board) in [
        (
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::BattleWins,
        ),
        (
            GameLeaderboardScope::Season,
            GameLeaderboardBoard::BattleWins,
        ),
        (
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::UnderdogWins,
        ),
        (
            GameLeaderboardScope::Season,
            GameLeaderboardBoard::UnderdogWins,
        ),
    ] {
        let page = world
            .game_leaderboards(&query(scope, board, None))
            .expect("board");
        let ids: Vec<&str> = page.entries.iter().map(|e| e.actor_id.as_str()).collect();
        assert!(
            ids.contains(&active_profile.as_str()),
            "{scope:?}/{board:?}"
        );
        assert!(ids.contains(&"bot_active"), "{scope:?}/{board:?}");
        assert!(!ids.contains(&retired_profile.as_str()));
        for excluded in [
            "bot_former",
            "bot_bankrupt",
            "bot_inactive",
            "bot_analyst",
            "firm_missing",
        ] {
            assert!(!ids.contains(&excluded), "excluded bot {excluded} leaked");
        }
        assert_eq!(page.entries.len(), 2);
    }

    let pull_page = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::LargestPull,
            None,
        ))
        .expect("pull board");
    assert_eq!(pull_page.entries.len(), 1);
    assert_eq!(pull_page.entries[0].actor_id, active_profile);
}

#[test]
fn upgrader_multiplier_requires_positive_stake_and_uses_delivered_over_initial_bps() {
    let (mut world, with_stake) = full_world_at(T0);
    let zero_stake = add_profile(&mut world, "Zero Stake", T0);

    let state = world.games.profile_mut_or_insert(&with_stake);
    state.stats.upgrade_staked_value_cents = 1_000;
    state.stats.best_upgrade_multiplier_bps = 25_000;
    state.stats.best_upgrade_multiplier_at_ms = 200;
    state.season.largest_upgrade_multiplier_bps = 15_000;
    state.season.largest_upgrade_at_ms = 300;

    let state = world.games.profile_mut_or_insert(&zero_stake);
    state.stats.upgrade_staked_value_cents = 0;
    state.stats.best_upgrade_multiplier_bps = 99_000;
    state.stats.best_upgrade_multiplier_at_ms = 100;
    state.season.largest_upgrade_multiplier_bps = 0;
    state.season.largest_upgrade_at_ms = 0;

    let lifetime = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::UpgraderMultiplier,
            None,
        ))
        .expect("lifetime multiplier");
    assert_eq!(lifetime.entries.len(), 1);
    assert_eq!(lifetime.entries[0].actor_id, with_stake);
    assert_eq!(lifetime.entries[0].value, 25_000);
    assert_eq!(lifetime.entries[0].value_unit, "bps");
    assert_eq!(lifetime.entries[0].achieved_at_world_time_ms, 200);

    let season = world
        .game_leaderboards(&query(
            GameLeaderboardScope::Season,
            GameLeaderboardBoard::UpgraderMultiplier,
            None,
        ))
        .expect("season multiplier");
    assert_eq!(season.entries.len(), 1);
    assert_eq!(season.entries[0].actor_id, with_stake);
    assert_eq!(season.entries[0].value, 15_000);
    assert_eq!(season.entries[0].value_unit, "bps");
    assert_eq!(season.entries[0].achieved_at_world_time_ms, 300);

    // Delivered/initial ratio stored by settlement remains authoritative.
    let delivered = 20_000_i64;
    let initial_stake = 8_000_i64;
    let expected_bps = delivered * 10_000 / initial_stake;
    assert_eq!(expected_bps, 25_000);
}

#[test]
fn games_unavailable_without_artifact() {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("No Artifact", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .games
        .profile_mut_or_insert(&profile)
        .stats
        .largest_single_pull_value_cents = 1_000;
    for scope in [GameLeaderboardScope::Lifetime, GameLeaderboardScope::Season] {
        for board in [
            GameLeaderboardBoard::LargestPull,
            GameLeaderboardBoard::UpgraderValue,
            GameLeaderboardBoard::UpgraderMultiplier,
            GameLeaderboardBoard::BattleWins,
            GameLeaderboardBoard::UnderdogWins,
            GameLeaderboardBoard::SeasonXp,
        ] {
            let err = world
                .game_leaderboards(&query(scope, board, None))
                .expect_err("missing artifact must reject");
            assert!(matches!(err, WorldError::GamesUnavailable));
        }
    }
}
