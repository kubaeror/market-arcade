//! Engine Arcade Pass, season missions, lifetime achievements, game-owned
//! titles and progression claim tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{
    BattleMode, GAME_SEASON_DAYS, GameTitleKind, GamesArtifact, MissionCounter,
    parse_games_artifact,
};
use domain::pricebook::{PriceBook, parse_pricebook};
use domain::rng::StreamRng;
use engine::WorldError;
use engine::games::{
    ClaimGameProgressionRequest, ClaimGameProgressionResult, OpenGameCasesRequest,
    ProgressionClaimTarget, SeasonProgress, UpgradeRequest, UpgradeStackInput, UpgradeStepRequest,
};
use engine::progression::time::{DAY_MS, day_index};
use engine::sim::bots::BotFirm;
use engine::venues::ActorVenueAccount;
use engine::world::World;

const T0: i64 = 10 * DAY_MS;
const CHEAP_CASE: &str = "gcase_0072";
const NON_KNIFE_CASE: &str = "gcase_0015";
const KNIFE_ONLY_CASE: &str = "gcase_0001";
const STAKE_STACK: &str = "sticker-34_stack";
const TARGET_STACK_A: &str = "keychain-5_stack";
const TARGET_STACK_B: &str = "agent-4619_stack";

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
        .create_profile("Progression Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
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

fn open_cases(world: &mut World, profile: &str, case_id: &str, qty: u32) -> Result<(), WorldError> {
    world
        .open_game_cases(
            profile,
            case_id,
            &OpenGameCasesRequest { qty: Some(qty) },
            T0 + 1_000,
        )
        .map(|_| ())
}

fn set_price(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
}

fn mint_stake_stack(world: &mut World, profile: &str, qty: u64, basis: i64) {
    world
        .mint_stack(profile, STAKE_STACK, qty, basis, "market", None, None)
        .expect("mint stake stack");
}

fn single_request(target_sku: &str) -> UpgradeRequest {
    UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: Some(target_sku.to_string()),
        steps: None,
    }
}

fn plan_request(target_a: &str, target_b: &str) -> UpgradeRequest {
    UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(vec![
            UpgradeStepRequest {
                target_sku: target_a.to_string(),
            },
            UpgradeStepRequest {
                target_sku: target_b.to_string(),
            },
        ]),
    }
}

fn find_seed_for_pattern(serial: u64, chances: &[i64], wins: &[bool]) -> u64 {
    assert!(wins.len() <= chances.len());
    for seed in 0..=2_000_000_u64 {
        let mut rng = StreamRng::derive(seed, "games_upgrade", serial);
        let mut matched = true;
        for (chance, want_win) in chances.iter().zip(wins) {
            let roll = i64::try_from(rng.below(10_000)).expect("roll fits i64");
            if (roll < *chance) != *want_win {
                matched = false;
                break;
            }
        }
        if matched {
            return seed;
        }
    }
    panic!("no seed found for roll pattern");
}

fn execute_single_upgrade(world: &mut World, profile: &str, won: bool) {
    set_price(world, STAKE_STACK, 10_000);
    set_price(world, TARGET_STACK_A, 20_000);
    mint_stake_stack(world, profile, 1, 1_000);
    let seed = find_seed_for_pattern(world.games.next_serial, &[4_750], &[won]);
    world.seed = seed;
    let result = world
        .execute_upgrade(profile, &single_request(TARGET_STACK_A), T0 + 2_000)
        .expect("single upgrade executes");
    assert_eq!(result.won, won);
}

fn execute_plan_upgrade(world: &mut World, profile: &str, won: bool) {
    set_price(world, STAKE_STACK, 10_000);
    set_price(world, TARGET_STACK_A, 20_000);
    set_price(world, TARGET_STACK_B, 40_000);
    mint_stake_stack(world, profile, 1, 1_000);
    let (chances, wins): (&[i64], &[bool]) = if won {
        (&[4_750, 4_750], &[true, true])
    } else {
        (&[4_750], &[false])
    };
    let seed = find_seed_for_pattern(world.games.next_serial, chances, wins);
    world.seed = seed;
    let result = world
        .execute_upgrade(
            profile,
            &plan_request(TARGET_STACK_A, TARGET_STACK_B),
            T0 + 3_000,
        )
        .expect("plan upgrade executes");
    assert_eq!(result.won, won);
}

fn ensure_single_battle_bot(world: &mut World) {
    world.ensure_bots_initialized(world.world_time_ms);
    world.bots.bots.clear();
    let current_week = engine::progression::time::week_index(world.world_time_ms);
    world.bots.bots.insert(
        "firm_prog".to_string(),
        BotFirm {
            id: "firm_prog".to_string(),
            actor_id: "bot_prog".to_string(),
            name: "Progression Bot".to_string(),
            archetype: "flipper".to_string(),
            initials: "PB".to_string(),
            avatar_color: "#123456".to_string(),
            status: "active".to_string(),
            weekly_budget_cents: 10_000_000,
            weekly_budget_overridden: true,
            weekly_spent_cents: 0,
            week_index: current_week,
            is_analyst: false,
            ..BotFirm::default()
        },
    );
    world.venue_accounts.accounts.insert(
        "bot_prog".to_string(),
        ActorVenueAccount {
            market_cents: 0,
            vault_cents: 10_000_000,
        },
    );
}

fn execute_battle_with_player_outcome(
    world: &mut World,
    profile: &str,
    mode: BattleMode,
    want_player_win: bool,
) {
    let request = engine::games::BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode,
    };
    for seed in 0..2_000_u64 {
        let mut trial = world.clone();
        trial.seed = seed;
        let result = trial
            .execute_case_battle(profile, &request, T0 + 4_000)
            .expect("battle executes");
        if (result.winner_seat == 0) == want_player_win {
            *world = trial;
            return;
        }
    }
    panic!("no seed found for battle outcome (want player win = {want_player_win})");
}

fn entitlement_json_keys(value: &serde_json::Value) -> Vec<String> {
    let mut keys: Vec<String> = value.as_object().expect("object").keys().cloned().collect();
    keys.sort();
    keys
}

#[test]
fn progression_claim_json_shape_exact_and_unknown_fields_rejected() {
    let pass_json = r#"{"season_index":3,"target":{"kind":"pass_tier","tier":2}}"#;
    let request: ClaimGameProgressionRequest =
        serde_json::from_str(pass_json).expect("pass tier request parses");
    assert_eq!(request.season_index, 3);
    assert_eq!(request.target, ProgressionClaimTarget::PassTier { tier: 2 });
    assert_eq!(
        serde_json::to_string(&request).expect("serialize"),
        pass_json
    );

    let mission_json = r#"{"season_index":3,"target":{"kind":"mission","mission_id":"game_mission_spring_cases_opened"}}"#;
    let mission: ClaimGameProgressionRequest =
        serde_json::from_str(mission_json).expect("mission request parses");
    assert_eq!(mission.season_index, 3);
    assert_eq!(
        mission.target,
        ProgressionClaimTarget::Mission {
            mission_id: "game_mission_spring_cases_opened".to_string()
        }
    );
    assert_eq!(
        serde_json::to_string(&mission).expect("serialize"),
        mission_json
    );

    for invalid in [
        r#"{"season_index":3,"target":{"kind":"pass_tier","tier":2},"extra":true}"#,
        r#"{"season_index":3,"target":{"kind":"pass_tier","tier":2,"mission_id":"x"}}"#,
        r#"{"season_index":3,"target":{"kind":"mission","mission_id":"x","tier":2}}"#,
        r#"{"season_index":3,"target":{"kind":"mission","mission_id":"x","extra":1}}"#,
        r#"{"season_index":3,"target":{"kind":"unknown"}}"#,
        r#"{"season_index":3}"#,
        r#"{"target":{"kind":"pass_tier","tier":2}}"#,
        r#"{"season_index":3,"target":{"kind":"pass_tier"}}"#,
        r#"{"season_index":3,"target":{"kind":"pass_tier","tier":"2"}}"#,
        r#"{"season_index":3,"target":{"kind":"mission"}}"#,
        r#"{"season_index":3,"target":{"kind":"mission","mission_id":2}}"#,
        r#"{"season_index":-1,"target":{"kind":"pass_tier","tier":2}}"#,
    ] {
        assert!(
            serde_json::from_str::<ClaimGameProgressionRequest>(invalid).is_err(),
            "invalid request must reject: {invalid}"
        );
    }

    let result = ClaimGameProgressionResult {
        claimed: true,
        target: ProgressionClaimTarget::PassTier { tier: 2 },
        season_index: 3,
        title_id: Some("game_tier_2".to_string()),
        xp_awarded: 0,
        xp_total: 250,
    };
    let value = serde_json::to_value(&result).expect("result serializes");
    assert_eq!(
        entitlement_json_keys(&value),
        vec![
            "claimed",
            "season_index",
            "target",
            "title_id",
            "xp_awarded",
            "xp_total"
        ]
    );
    assert_eq!(value["target"]["kind"], "pass_tier");
    assert_eq!(value["target"]["tier"], 2);
}

#[test]
fn xp_rules_cases_bulk_qty_upgrade_terminal_win_and_battle_win_only() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);

    open_cases(&mut world, &profile, NON_KNIFE_CASE, 7).expect("bulk cases open");
    let games_profile = world.games.profile(&profile).expect("profile games state");
    assert_eq!(games_profile.season.cases_opened, 7);
    assert_eq!(games_profile.stats.cases_opened, 7);
    assert_eq!(games_profile.season.xp, 7);
    assert_eq!(games_profile.season.xp_at_ms, T0);

    // Single Upgrader terminal win = +5 XP, loss = +0 XP; xp_at_ms moves only
    // on XP changes.
    let t_upgrade = T0 + 3_600_000;
    world.world_time_ms = t_upgrade;
    execute_single_upgrade(&mut world, &profile, true);
    let games_profile = world.games.profile(&profile).expect("profile games state");
    assert_eq!(games_profile.season.xp, 12);
    assert_eq!(games_profile.season.xp_at_ms, t_upgrade);

    let t_loss = T0 + 7_200_000;
    world.world_time_ms = t_loss;
    execute_single_upgrade(&mut world, &profile, false);
    let games_profile = world.games.profile(&profile).expect("profile games state");
    assert_eq!(games_profile.season.xp, 12);
    assert_eq!(games_profile.season.xp_at_ms, t_upgrade);
    assert_eq!(games_profile.season.upgrade_wins, 1);

    // Multi-step plan terminal win = +5 XP once (not per step), loss = +0.
    let t_plan = T0 + 10_800_000;
    world.world_time_ms = t_plan;
    execute_plan_upgrade(&mut world, &profile, true);
    let games_profile = world.games.profile(&profile).expect("profile games state");
    assert_eq!(games_profile.season.xp, 17);
    assert_eq!(games_profile.season.xp_at_ms, t_plan);
    assert_eq!(games_profile.season.upgrade_wins, 2);
    assert_eq!(games_profile.stats.upgrade_plan_wins, 1);

    let t_plan_loss = T0 + 14_400_000;
    world.world_time_ms = t_plan_loss;
    execute_plan_upgrade(&mut world, &profile, false);
    let games_profile = world.games.profile(&profile).expect("profile games state");
    assert_eq!(games_profile.season.xp, 17);
    assert_eq!(games_profile.season.xp_at_ms, t_plan);

    // Battle win = +10 XP, battle loss = +0 XP.
    ensure_single_battle_bot(&mut world);
    let t_battle_win = T0 + 18_000_000;
    world.world_time_ms = t_battle_win;
    execute_battle_with_player_outcome(&mut world, &profile, BattleMode::Highest, true);
    let games_profile = world.games.profile(&profile).expect("profile games state");
    assert_eq!(games_profile.season.xp, 27);
    assert_eq!(games_profile.season.xp_at_ms, t_battle_win);
    assert_eq!(games_profile.season.battle_wins, 1);

    let t_battle_loss = T0 + 21_600_000;
    world.world_time_ms = t_battle_loss;
    execute_battle_with_player_outcome(&mut world, &profile, BattleMode::Highest, false);
    let games_profile = world.games.profile(&profile).expect("profile games state");
    assert_eq!(games_profile.season.xp, 27);
    assert_eq!(games_profile.season.xp_at_ms, t_battle_win);
    assert_eq!(games_profile.season.battle_wins, 1);

    // Read-only progression and stats reads never change XP or timestamps.
    let revision_before = world.revision;
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let view = world.game_progression(&profile).expect("progression view");
    assert_eq!(view.xp, 27);
    assert_eq!(view.missions.len(), 5);
    let stats = world.game_stats(&profile).expect("stats view");
    assert_eq!(stats.season.xp, 27);
    assert_eq!(stats.season.xp_at_ms, t_battle_win);
    assert_eq!(world.revision, revision_before);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
}

#[test]
fn pass_has_ten_tiers_fixed_thresholds_and_cosmetic_titles_only() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    let thresholds = [
        100_u64, 250, 450, 700, 1_000, 1_400, 1_900, 2_500, 3_200, 4_000,
    ];

    let view = world.game_progression(&profile).expect("progression view");
    assert_eq!(view.tiers.len(), 10);
    assert_eq!(view.current_tier, 0);
    for (index, tier) in view.tiers.iter().enumerate() {
        assert_eq!(u64::from(tier.tier), u64::try_from(index + 1).unwrap());
        assert_eq!(tier.xp_required, thresholds[index]);
        assert_eq!(tier.title_id, format!("game_tier_{}", index + 1));
        assert_eq!(tier.title_name, format!("Arcade Tier {}", index + 1));
        assert!(!tier.unlocked && !tier.claimed);
    }
    let tier_value = serde_json::to_value(&view.tiers[0]).expect("tier value");
    assert_eq!(
        entitlement_json_keys(&tier_value),
        vec![
            "claimed",
            "tier",
            "title_id",
            "title_name",
            "unlocked",
            "xp_required"
        ]
    );
    let view_value = serde_json::to_value(&view).expect("view value");
    assert_eq!(
        entitlement_json_keys(&view_value),
        vec![
            "achievements",
            "current_tier",
            "forfeit_warning",
            "forfeiting_unclaimed_missions",
            "forfeiting_unclaimed_tiers",
            "missions",
            "season",
            "tiers",
            "titles",
            "xp"
        ]
    );

    // Unlock flags follow the fixed cumulative thresholds exactly.
    for (index, threshold) in thresholds.iter().enumerate() {
        let season = &mut world.games.profile_mut_or_insert(&profile).season;
        season.season_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;
        season.season_index = SeasonProgress::season_index_for(season.season_number);
        season.xp = *threshold;
        world.games.profile_mut_or_insert(&profile).season = season.clone();
        let view = world.game_progression(&profile).expect("progression view");
        assert_eq!(view.current_tier, u8::try_from(index + 1).unwrap());
        for (tier_index, tier) in view.tiers.iter().enumerate() {
            assert_eq!(tier.unlocked, tier_index <= index);
            assert!(!tier.claimed);
        }
        assert_eq!(
            view.forfeiting_unclaimed_tiers,
            u32::try_from(index + 1).unwrap()
        );
        assert_ne!(view.forfeit_warning, "");
        assert!(view.forfeit_warning.contains("forfeit"));
    }
    // Below the first threshold: nothing unlocked.
    world.games.profile_mut_or_insert(&profile).season.xp = 99;
    let view = world.game_progression(&profile).expect("progression view");
    assert_eq!(view.current_tier, 0);
    assert!(view.tiers.iter().all(|tier| !tier.unlocked));

    // Claim tier 2 at XP 250: cosmetic title in games state only.
    let season = &mut world.games.profile_mut_or_insert(&profile).season;
    season.xp = 250;
    let vault_before = world.venue_balance(&profile, Wallet::Vault);
    let instances_before = world.inventory.instances.len();
    let stacks_before = world.inventory.stacks.len();
    let profile_titles_before = world.profile(&profile).expect("profile").titles.clone();
    let profile_achievements_before = world
        .profile(&profile)
        .expect("profile")
        .achievements
        .clone();
    let revision_before = world.revision;
    let serial_before = world.games.next_serial;
    let rng_before = world.rng;
    let world_time = world.world_time_ms;

    let result = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::PassTier { tier: 2 },
            },
            T0 + 99,
        )
        .expect("tier claim succeeds");
    assert!(result.claimed);
    assert_eq!(result.target, ProgressionClaimTarget::PassTier { tier: 2 });
    assert_eq!(result.season_index, 0);
    assert_eq!(result.title_id.as_deref(), Some("game_tier_2"));
    assert_eq!(result.xp_awarded, 0);
    assert_eq!(result.xp_total, 250);
    assert_eq!(world.revision, revision_before + 1);
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.rng, rng_before);
    assert_eq!(world.venue_balance(&profile, Wallet::Vault), vault_before);
    assert_eq!(world.inventory.instances.len(), instances_before);
    assert_eq!(world.inventory.stacks.len(), stacks_before);
    let profile = world.profile(&profile).expect("profile");
    assert_eq!(profile.titles, profile_titles_before);
    assert_eq!(profile.achievements, profile_achievements_before);
    let profile_id = profile.id.clone();
    let games_profile = world.games.profile(&profile_id).expect("games profile");
    assert_eq!(games_profile.season.xp, 250);
    assert_eq!(games_profile.season.claimed_tiers_mask, 1 << 1);
    assert_eq!(
        games_profile.titles.get("game_tier_2").copied(),
        Some(world_time)
    );
    let view = world
        .game_progression(&profile_id)
        .expect("progression view");
    assert!(view.tiers[1].claimed);
    assert_eq!(
        view.titles
            .iter()
            .find(|title| title.id == "game_tier_2")
            .map(|title| title.kind),
        Some(GameTitleKind::Title)
    );

    // Fresh-key repeat claim rejects without mutation.
    let snapshot = serde_json::to_vec(&world).expect("snapshot");
    let revision = world.revision;
    let err = world
        .claim_game_progression(
            &profile_id,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::PassTier { tier: 2 },
            },
            T0 + 100,
        )
        .expect_err("already claimed");
    assert!(matches!(
        err,
        WorldError::InvalidGameRequest(ref message) if message == "already claimed"
    ));
    assert_eq!(world.revision, revision);
    assert_eq!(serde_json::to_vec(&world).expect("snapshot"), snapshot);
}

#[test]
fn five_missions_per_season_track_counters_and_claim_once() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);

    let view = world.game_progression(&profile).expect("progression view");
    assert_eq!(view.missions.len(), 5);
    let expected = [
        (
            "game_mission_spring_cases_opened",
            MissionCounter::CasesOpened,
            25_u64,
            200_u64,
        ),
        (
            "game_mission_spring_knife_only_cases_opened",
            MissionCounter::KnifeOnlyCasesOpened,
            3,
            300,
        ),
        (
            "game_mission_spring_upgrade_wins",
            MissionCounter::UpgradeWins,
            3,
            300,
        ),
        (
            "game_mission_spring_battle_wins",
            MissionCounter::BattleWins,
            3,
            400,
        ),
        (
            "game_mission_spring_underdog_wins",
            MissionCounter::UnderdogWins,
            1,
            500,
        ),
    ];
    for (mission, (id, counter, target, xp_reward)) in view.missions.iter().zip(expected) {
        assert_eq!(mission.id, id);
        assert_eq!(mission.season_id, "spring");
        assert_eq!(mission.counter, counter);
        assert_eq!(mission.target, target);
        assert_eq!(mission.xp_reward, xp_reward);
        assert_eq!(mission.progress, 0);
        assert!(!mission.complete && !mission.claimed);
        assert_eq!(
            mission.title_id,
            format!("game_mission_title_spring_{}", counter.as_str())
        );
    }

    // Knife-only cases count toward both knife-only and cases-opened counters.
    open_cases(&mut world, &profile, KNIFE_ONLY_CASE, 3).expect("knife cases");
    let view = world.game_progression(&profile).expect("progression view");
    let knife = view
        .missions
        .iter()
        .find(|m| m.counter == MissionCounter::KnifeOnlyCasesOpened)
        .expect("knife mission");
    assert_eq!(knife.progress, 3);
    assert!(knife.complete);
    let cases = view
        .missions
        .iter()
        .find(|m| m.counter == MissionCounter::CasesOpened)
        .expect("cases mission");
    assert_eq!(cases.progress, 3);
    assert!(!cases.complete);

    // Upgrade wins mission.
    for _ in 0..3 {
        execute_single_upgrade(&mut world, &profile, true);
    }
    // Battle wins + underdog wins missions (2 Highest + 1 Underdog win).
    ensure_single_battle_bot(&mut world);
    execute_battle_with_player_outcome(&mut world, &profile, BattleMode::Highest, true);
    execute_battle_with_player_outcome(&mut world, &profile, BattleMode::Highest, true);
    execute_battle_with_player_outcome(&mut world, &profile, BattleMode::Underdog, true);
    // Complete season cases-opened mission (3 + 22 = 25).
    open_cases(&mut world, &profile, NON_KNIFE_CASE, 22).expect("bulk fill cases");

    let view = world.game_progression(&profile).expect("progression view");
    for mission in &view.missions {
        assert!(mission.complete, "mission {} complete", mission.id);
        assert_eq!(mission.progress, mission.target, "mission {}", mission.id);
        assert!(!mission.claimed);
    }
    assert_eq!(view.forfeiting_unclaimed_missions, 5);

    let before_xp = world
        .games
        .profile(&profile)
        .expect("games profile")
        .season
        .xp;
    let vault_before = world.venue_balance(&profile, Wallet::Vault);
    let instances_before = world.inventory.instances.len();
    let stacks_before = world.inventory.stacks.len();
    let world_time = world.world_time_ms;
    let mission_id = "game_mission_spring_knife_only_cases_opened";
    let result = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::Mission {
                    mission_id: mission_id.to_string(),
                },
            },
            T0 + 555,
        )
        .expect("mission claim succeeds");
    assert!(result.claimed);
    assert_eq!(result.season_index, 0);
    assert_eq!(
        result.title_id.as_deref(),
        Some("game_mission_title_spring_knife_only_cases_opened")
    );
    assert_eq!(result.xp_awarded, 300);
    assert_eq!(result.xp_total, before_xp + 300);
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.season.xp, before_xp + 300);
    assert_eq!(games_profile.season.xp_at_ms, world_time);
    assert_eq!(games_profile.season.claimed_missions_mask, 1 << 1);
    assert_eq!(
        games_profile
            .titles
            .get("game_mission_title_spring_knife_only_cases_opened")
            .copied(),
        Some(world_time)
    );
    assert_eq!(world.venue_balance(&profile, Wallet::Vault), vault_before);
    assert_eq!(world.inventory.instances.len(), instances_before);
    assert_eq!(world.inventory.stacks.len(), stacks_before);
    let view = world.game_progression(&profile).expect("progression view");
    assert!(view.missions[1].claimed);
    assert_eq!(view.forfeiting_unclaimed_missions, 4);

    let snapshot = serde_json::to_vec(&world).expect("snapshot");
    let revision = world.revision;
    let err = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::Mission {
                    mission_id: mission_id.to_string(),
                },
            },
            T0 + 556,
        )
        .expect_err("second mission claim rejects");
    assert!(matches!(err, WorldError::InvalidGameRequest(_)));
    assert_eq!(world.revision, revision);
    assert_eq!(serde_json::to_vec(&world).expect("snapshot"), snapshot);
}

#[test]
fn progression_get_is_read_only_and_derives_current_season_after_rollover_without_mutating() {
    let (mut world, profile) = full_world_at(35 * DAY_MS);
    clear_events(&mut world);
    // Stored summer season with XP and claims.
    let summer_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;
    assert_eq!(summer_number, 1);
    {
        let games_profile = world.games.profile_mut_or_insert(&profile);
        games_profile.season = SeasonProgress {
            season_number: summer_number,
            season_index: 1,
            xp: 300,
            cases_opened: 30,
            knife_only_cases_opened: 4,
            upgrade_wins: 2,
            battle_wins: 1,
            underdog_wins: 1,
            largest_pull_value_cents: 50_000,
            largest_pull_at_ms: T0,
            xp_at_ms: T0,
            claimed_tiers_mask: 0b11,
            claimed_missions_mask: 0b1,
            ..SeasonProgress::default()
        };
        games_profile.stats.cases_opened = 30;
        games_profile
            .achievements
            .insert("games_first_case".to_string(), T0);
        games_profile.titles.insert("game_tier_1".to_string(), T0);
    }

    // Advance to autumn without any mutation.
    world.world_time_ms = 65 * DAY_MS;
    let autumn_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;
    assert_eq!(autumn_number, 2);
    let revision_before = world.revision;
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let stored_before = world
        .games
        .profile(&profile)
        .expect("games profile")
        .season
        .clone();

    let view = world.game_progression(&profile).expect("progression view");
    assert_eq!(view.season.id, "autumn");
    assert_eq!(view.season.season_number, autumn_number);
    assert_eq!(view.season.season_index, 2);
    assert_eq!(view.xp, 0);
    assert_eq!(view.current_tier, 0);
    assert!(view.tiers.iter().all(|t| !t.unlocked && !t.claimed));
    assert_eq!(view.missions.len(), 5);
    assert!(
        view.missions
            .iter()
            .all(|m| m.season_id == "autumn" && m.progress == 0 && !m.complete && !m.claimed)
    );
    assert_eq!(view.forfeiting_unclaimed_tiers, 0);
    assert_eq!(view.forfeiting_unclaimed_missions, 0);
    assert_ne!(view.forfeit_warning, "");
    assert!(view.forfeit_warning.contains("forfeit"));
    // Lifetime-earned titles/achievements remain visible across rollover.
    assert!(
        view.titles
            .iter()
            .any(|title| title.id == "game_tier_1" && title.earned_at_ms == T0)
    );
    let first_case = view
        .achievements
        .iter()
        .find(|a| a.id == "games_first_case")
        .expect("first case achievement");
    assert!(first_case.earned);
    assert_eq!(first_case.earned_at_ms, Some(T0));
    assert_eq!(first_case.progress, 30);

    assert_eq!(world.revision, revision_before);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    assert_eq!(
        world.games.profile(&profile).expect("games profile").season,
        stored_before,
        "GET must not reset persisted stored season"
    );

    let stats = world.game_stats(&profile).expect("stats view");
    assert_eq!(stats.season.season_number, autumn_number);
    assert_eq!(stats.season.season_index, 2);
    assert_eq!(stats.season.xp, 0);
    assert_eq!(stats.season.cases_opened, 0);
    assert_eq!(stats.season.knife_only_cases_opened, 0);
    assert_eq!(stats.season.claimed_tier_count, 0);
    assert_eq!(stats.season.claimed_mission_count, 0);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Next mutation resets persisted season state and clears old claims.
    let opened = world
        .open_game_cases(
            &profile,
            NON_KNIFE_CASE,
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 1_000,
        )
        .expect("autumn mutation");
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.season.season_number, autumn_number);
    assert_eq!(games_profile.season.season_index, 2);
    assert_eq!(games_profile.season.xp, 1);
    assert_eq!(games_profile.season.cases_opened, 1);
    assert_eq!(games_profile.season.knife_only_cases_opened, 0);
    assert_eq!(games_profile.season.claimed_tiers_mask, 0);
    assert_eq!(games_profile.season.claimed_missions_mask, 0);
    assert!(games_profile.season.largest_pull_value_cents < 50_000);
    assert_eq!(
        games_profile.season.largest_pull_value_cents,
        opened.best_value_cents
    );
    assert_eq!(games_profile.season.last_battle_win_at_ms, 0);
    let view = world.game_progression(&profile).expect("progression view");
    assert_eq!(view.season.id, "autumn");
    assert_eq!(view.xp, 1);
}

#[test]
fn stale_season_claim_rejected_with_fresh_key_and_mutation_reset_on_write() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    // Stored spring season with XP/counters/claims, then jump to summer.
    let spring_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;
    assert_eq!(spring_number, 0);
    {
        let games_profile = world.games.profile_mut_or_insert(&profile);
        games_profile.season = SeasonProgress {
            season_number: spring_number,
            season_index: 0,
            xp: 250,
            cases_opened: 30,
            knife_only_cases_opened: 6,
            upgrade_wins: 2,
            battle_wins: 2,
            underdog_wins: 1,
            xp_at_ms: T0,
            claimed_tiers_mask: 0b11,
            claimed_missions_mask: 0b101,
            ..SeasonProgress::default()
        };
    }
    world.world_time_ms = 35 * DAY_MS;
    let current = world
        .games_catalog
        .current_season(world.world_time_ms)
        .expect("current season");
    assert_eq!(current.season_number, 1);
    assert_eq!(current.season_index, 1);
    assert_eq!(current.id, "summer");

    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let revision_before = world.revision;
    let serial_before = world.games.next_serial;
    let stale = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::PassTier { tier: 1 },
            },
            T0 + 10,
        )
        .expect_err("stale season claim rejects even with fresh key");
    assert!(matches!(stale, WorldError::StaleSeasonClaim));
    assert_eq!(world.revision, revision_before);
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Next mutation resets persisted season and clears old counters/claims.
    open_cases(&mut world, &profile, NON_KNIFE_CASE, 100).expect("bulk open resets season");
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.season.season_number, 1);
    assert_eq!(games_profile.season.season_index, 1);
    assert_eq!(games_profile.season.xp, 100);
    assert_eq!(games_profile.season.cases_opened, 100);
    assert_eq!(games_profile.season.knife_only_cases_opened, 0);
    assert_eq!(games_profile.season.upgrade_wins, 0);
    assert_eq!(games_profile.season.battle_wins, 0);
    assert_eq!(games_profile.season.claimed_tiers_mask, 0);
    assert_eq!(games_profile.season.claimed_missions_mask, 0);

    // Expected current season now works.
    let result = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 1,
                target: ProgressionClaimTarget::PassTier { tier: 1 },
            },
            T0 + 11,
        )
        .expect("current season claim succeeds");
    assert!(result.claimed);
    assert_eq!(result.season_index, 1);
    assert_eq!(result.title_id.as_deref(), Some("game_tier_1"));
    assert_eq!(result.xp_awarded, 0);
    assert_eq!(result.xp_total, 100);
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.season.claimed_tiers_mask, 1);
    assert_eq!(
        games_profile.titles.get("game_tier_1").copied(),
        Some(world.world_time_ms)
    );
}

#[test]
fn achievements_grant_once_from_lifetime_stats_and_never_currency() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);

    // Natural trigger: first case + knife-only pull.
    open_cases(&mut world, &profile, KNIFE_ONLY_CASE, 1).expect("first case");
    let first_time = world.world_time_ms;
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(
        games_profile.achievements.get("games_first_case").copied(),
        Some(first_time)
    );
    assert_eq!(
        games_profile.achievements.get("games_knife_pull").copied(),
        Some(first_time)
    );
    assert_eq!(
        games_profile
            .titles
            .get("game_ach_title_first_case")
            .copied(),
        Some(first_time)
    );
    assert_eq!(
        games_profile
            .titles
            .get("game_ach_title_knife_pull")
            .copied(),
        Some(first_time)
    );
    assert!(games_profile.achievements.len() < 12);
    let profile_obj = world.profile(&profile).expect("profile");
    assert!(profile_obj.titles.is_empty());
    assert!(profile_obj.achievements.is_empty());

    // Repeated actions never duplicate/overwrite earned timestamps.
    world.world_time_ms = T0 + DAY_MS;
    open_cases(&mut world, &profile, NON_KNIFE_CASE, 1).expect("second case");
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(
        games_profile.achievements.get("games_first_case").copied(),
        Some(first_time)
    );
    assert_eq!(
        games_profile
            .titles
            .get("game_ach_title_first_case")
            .copied(),
        Some(first_time)
    );
    assert_eq!(
        games_profile
            .achievements
            .keys()
            .filter(|id| *id == "games_first_case")
            .count(),
        1
    );
    let view = world.game_progression(&profile).expect("progression view");
    let first = view
        .achievements
        .iter()
        .find(|a| a.id == "games_first_case")
        .expect("first case view");
    assert!(first.earned);
    assert_eq!(first.earned_at_ms, Some(first_time));
    assert_eq!(first.progress, 2);

    // All 12 conditions evaluated from lifetime stats. Seeded stats meet every
    // threshold; a tier claim (no XP reward, no wallet/inventory change) syncs
    // all missing achievements/titles idempotently.
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    {
        let games_profile = world.games.profile_mut_or_insert(&profile);
        games_profile.season.season_number = 0;
        games_profile.season.season_index = 0;
        games_profile.season.xp = 100;
        games_profile.season.xp_at_ms = T0;
        games_profile.stats.cases_opened = 1_000;
        games_profile.stats.knife_only_cases_opened = 1;
        games_profile.stats.upgrade_wins = 10;
        games_profile.stats.upgrade_plan_wins = 1;
        games_profile.stats.battles_won_highest = 24;
        games_profile.stats.battles_won_underdog = 1;
        games_profile.stats.largest_single_pull_value_cents = 100_000;
    }
    let vault_before = world.venue_balance(&profile, Wallet::Vault);
    let instances_before = world.inventory.instances.len();
    let stacks_before = world.inventory.stacks.len();
    let world_time = world.world_time_ms;
    let result = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::PassTier { tier: 1 },
            },
            T0 + 5,
        )
        .expect("tier claim syncs achievements");
    assert!(result.claimed);
    assert_eq!(world.venue_balance(&profile, Wallet::Vault), vault_before);
    assert_eq!(world.inventory.instances.len(), instances_before);
    assert_eq!(world.inventory.stacks.len(), stacks_before);
    let games_profile = world.games.profile(&profile).expect("games profile");
    let expected_achievements = [
        "games_first_case",
        "games_cases_100",
        "games_cases_1000",
        "games_knife_pull",
        "games_upgrade_first_win",
        "games_upgrade_10_wins",
        "games_plan_win",
        "games_battle_first_win",
        "games_battle_10_wins",
        "games_battle_25_wins",
        "games_underdog_first_win",
        "games_high_value_pull",
    ];
    assert_eq!(games_profile.achievements.len(), 12);
    for id in expected_achievements {
        assert_eq!(
            games_profile.achievements.get(id).copied(),
            Some(world_time),
            "achievement {id}"
        );
    }
    for title in [
        "game_ach_title_first_case",
        "game_ach_title_cases_100",
        "game_ach_title_cases_1000",
        "game_ach_title_knife_pull",
        "game_ach_title_upgrade_first_win",
        "game_ach_title_upgrade_10_wins",
        "game_ach_title_plan_win",
        "game_ach_title_battle_first_win",
        "game_ach_title_battle_10_wins",
        "game_ach_title_battle_25_wins",
        "game_ach_title_underdog_first_win",
        "game_ach_title_high_value_pull",
    ] {
        assert_eq!(
            games_profile.titles.get(title).copied(),
            Some(world_time),
            "title {title}"
        );
    }
    let profile_obj = world.profile(&profile).expect("profile");
    assert!(profile_obj.titles.is_empty());
    assert!(profile_obj.achievements.is_empty());

    let view = world.game_progression(&profile).expect("progression view");
    assert_eq!(view.achievements.len(), 12);
    for achievement in &view.achievements {
        assert!(achievement.earned, "{} earned", achievement.id);
        assert_eq!(achievement.earned_at_ms, Some(world_time));
    }
    let battle_10 = view
        .achievements
        .iter()
        .find(|a| a.id == "games_battle_10_wins")
        .expect("battle 10");
    assert_eq!(battle_10.progress, 25);
    assert_eq!(battle_10.threshold, 10);
    let high = view
        .achievements
        .iter()
        .find(|a| a.id == "games_high_value_pull")
        .expect("high pull");
    assert_eq!(high.progress, 100_000);
    assert_eq!(high.threshold, 100_000);

    // Re-claiming a different valid target never overwrites earned times.
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    open_cases(&mut world, &profile, KNIFE_ONLY_CASE, 1).expect("case");
    let first_earned = world
        .games
        .profile(&profile)
        .expect("games profile")
        .achievements
        .get("games_first_case")
        .copied();
    world.world_time_ms = T0 + 2 * DAY_MS;
    open_cases(&mut world, &profile, KNIFE_ONLY_CASE, 1).expect("second case");
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("games profile")
            .achievements
            .get("games_first_case")
            .copied(),
        first_earned
    );
}

#[test]
fn claim_unknown_tier_mission_already_claimed_and_xp_shortfall_errors_atomic() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    {
        let games_profile = world.games.profile_mut_or_insert(&profile);
        games_profile.season.season_number = 0;
        games_profile.season.season_index = 0;
        games_profile.season.xp = 100;
        games_profile.season.xp_at_ms = T0;
        games_profile.season.knife_only_cases_opened = 3;
    }
    let snapshot = serde_json::to_vec(&world).expect("snapshot");
    let revision = world.revision;
    let serial = world.games.next_serial;
    let rng = world.rng;

    let invalid_targets = [
        ProgressionClaimTarget::PassTier { tier: 0 },
        ProgressionClaimTarget::PassTier { tier: 11 },
        ProgressionClaimTarget::PassTier { tier: 5 },
        ProgressionClaimTarget::Mission {
            mission_id: "game_mission_missing".to_string(),
        },
        ProgressionClaimTarget::Mission {
            mission_id: "game_mission_spring_cases_opened".to_string(),
        },
    ];
    for target in invalid_targets {
        let err = world
            .claim_game_progression(
                &profile,
                &ClaimGameProgressionRequest {
                    season_index: 0,
                    target: target.clone(),
                },
                T0 + 7,
            )
            .expect_err("invalid claim rejects");
        assert!(
            matches!(err, WorldError::InvalidGameRequest(_)),
            "expected invalid game request for {target:?}, got {err:?}"
        );
        assert_eq!(world.revision, revision);
        assert_eq!(world.games.next_serial, serial);
        assert_eq!(world.rng, rng);
        assert_eq!(serde_json::to_vec(&world).expect("snapshot"), snapshot);
    }

    // Valid tier 1 claim, then fresh-key repeat rejects exactly "already claimed".
    world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::PassTier { tier: 1 },
            },
            T0 + 8,
        )
        .expect("tier 1 claim");
    let after_tier = serde_json::to_vec(&world).expect("snapshot");
    let revision_after = world.revision;
    let err = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::PassTier { tier: 1 },
            },
            T0 + 9,
        )
        .expect_err("already claimed tier rejects");
    assert!(matches!(
        err,
        WorldError::InvalidGameRequest(ref message) if message == "already claimed"
    ));
    assert_eq!(world.revision, revision_after);
    assert_eq!(serde_json::to_vec(&world).expect("snapshot"), after_tier);

    // Complete a mission, claim once, then fresh-key repeat rejects atomically.
    let mission_id = "game_mission_spring_knife_only_cases_opened";
    world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::Mission {
                    mission_id: mission_id.to_string(),
                },
            },
            T0 + 10,
        )
        .expect("mission claim");
    let after_mission = serde_json::to_vec(&world).expect("snapshot");
    let revision_after = world.revision;
    let err = world
        .claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::Mission {
                    mission_id: mission_id.to_string(),
                },
            },
            T0 + 11,
        )
        .expect_err("already claimed mission rejects");
    assert!(matches!(
        err,
        WorldError::InvalidGameRequest(ref message) if message == "already claimed or incomplete"
    ));
    assert_eq!(world.revision, revision_after);
    assert_eq!(serde_json::to_vec(&world).expect("snapshot"), after_mission);
}

#[test]
fn game_progression_unavailable_without_artifact() {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("No Artifact", Difficulty::Standard, None, T0)
        .expect("profile creates")
        .id;
    let snapshot = serde_json::to_vec(&world).expect("snapshot");
    let revision = world.revision;
    assert!(matches!(
        world.game_progression(&profile),
        Err(WorldError::GamesUnavailable)
    ));
    assert!(matches!(
        world.claim_game_progression(
            &profile,
            &ClaimGameProgressionRequest {
                season_index: 0,
                target: ProgressionClaimTarget::PassTier { tier: 1 },
            },
            T0 + 1,
        ),
        Err(WorldError::GamesUnavailable)
    ));
    assert_eq!(world.revision, revision);
    assert_eq!(serde_json::to_vec(&world).expect("snapshot"), snapshot);
    // Missing profile with an attached artifact reports ProfileNotFound.
    let (world, _) = full_world_at(T0);
    assert!(matches!(
        world.game_progression("missing-profile"),
        Err(WorldError::ProfileNotFound)
    ));
}
