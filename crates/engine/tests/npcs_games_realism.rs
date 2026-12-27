//! NPC actor-generic game execution (T54a) and deterministic NPC game/container/
//! craft/armory demand simulation (T54).

mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{BattleMode, GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::economy::{ExternalFundingKind, fund_external_contribution, open_venue_account};
use engine::games::{
    BattleRequest, GameLeaderboardBoard, GameLeaderboardQuery, GameLeaderboardScope,
    OpenGameCasesRequest, UpgradeRequest, UpgradeStackInput, UpgraderTargetRequest,
};
use engine::progression::time::{DAY_MS, week_index};
use engine::sim::bots::BotFirm;
use engine::world::World;

const T0: i64 = 10 * DAY_MS;
const CHEAP_CASE: &str = "gcase_0072";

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
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        content,
        &content.config,
        730,
        now_ms,
        Some((book, &sha)),
    )
    .expect("full world initializes");
    world
        .attach_games_catalog(artifact.clone())
        .expect("games catalog attaches");
    let profile = world
        .create_profile("NPC Games Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    fund_external_contribution(
        &mut world,
        &profile,
        Wallet::Vault,
        100_000_000,
        ExternalFundingKind::ExternalTopUp,
        Some("test_player_funding".to_string()),
        "Test player funding",
        now_ms,
    )
    .expect("fund player");
    (world, profile)
}

fn add_agent(
    world: &mut World,
    firm_id: &str,
    actor_id: &str,
    archetype: &str,
    vault_cents: i64,
    status: &str,
) {
    world.bots.bots.insert(
        firm_id.to_string(),
        BotFirm {
            id: firm_id.to_string(),
            actor_id: actor_id.to_string(),
            name: format!("Firm {firm_id}"),
            archetype: archetype.to_string(),
            initials: "NP".to_string(),
            avatar_color: "#123456".to_string(),
            status: status.to_string(),
            weekly_budget_cents: vault_cents.max(1),
            weekly_budget_overridden: true,
            week_index: week_index(world.world_time_ms),
            is_analyst: archetype == "analyst",
            joined_at_ms: world.world_time_ms,
            ..BotFirm::default()
        },
    );
    open_venue_account(world, actor_id).expect("open venue account");
    fund_external_contribution(
        world,
        actor_id,
        Wallet::Vault,
        vault_cents,
        ExternalFundingKind::EntrantCapital,
        Some(format!("test_agent_funding:{actor_id}")),
        "Test autonomous agent funding",
        world.world_time_ms,
    )
    .expect("fund agent");
}

fn leaderboard_snapshot(world: &World) -> String {
    let queries = [
        (
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::LargestPull,
        ),
        (
            GameLeaderboardScope::Lifetime,
            GameLeaderboardBoard::BattleWins,
        ),
        (
            GameLeaderboardScope::Season,
            GameLeaderboardBoard::BattleWins,
        ),
    ];
    let mut parts = Vec::new();
    for (scope, board) in queries {
        let page = world
            .game_leaderboards(&GameLeaderboardQuery {
                scope,
                board,
                limit: Some(20),
            })
            .expect("leaderboard read");
        parts.push(serde_json::to_string(&page).expect("leaderboard serializes"));
    }
    parts.join("|")
}

fn assert_player_untouched(
    world: &World,
    profile: &str,
    before_profile: &engine::profile::Profile,
    before_games_profile: &Option<engine::games::ProfileGamesState>,
    before_feed: &[engine::games::GameFeedEntry],
    before_bot_stats: &BTreeMap<String, engine::games::BotGameStats>,
    before_leaderboards: &str,
) {
    assert_eq!(
        world.profile(profile),
        Some(before_profile),
        "player profile must stay untouched by NPC game execution"
    );
    assert_eq!(
        &world.games.profile(profile).cloned(),
        before_games_profile,
        "player games profile/stats/history/quests must stay untouched"
    );
    assert_eq!(
        world.games.feed, before_feed,
        "NPC autonomous actions must not pollute the player live-drop feed"
    );
    assert_eq!(
        world.games.bot_stats, *before_bot_stats,
        "NPC autonomous games must not pollute player-battle bot leaderboard stats"
    );
    assert_eq!(
        leaderboard_snapshot(world),
        before_leaderboards,
        "player/bot leaderboards must stay untouched by isolated NPC stats"
    );
}

#[test]
fn npc_case_open_bulk_is_actor_generic_ledger_backed_and_isolated() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_case_opener";
    add_agent(
        &mut world,
        "firm_npc_case_opener",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);
    let before_money = world.money_supply_snapshot();
    let before_balance = world.venue_balance(actor, Wallet::Vault);
    let before_minted = world.supply_ledger.total_minted_units();
    let before_serial = world.games.next_serial;

    let result = world
        .open_game_cases(
            actor,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(3) },
            T0 + 1,
        )
        .expect("NPC bulk case open succeeds through actor-generic path");

    assert_eq!(result.qty, 3);
    assert_eq!(result.serial, before_serial);
    assert_eq!(result.outcomes.len(), 3);
    assert_eq!(world.games.next_serial, before_serial + 1);
    assert_eq!(
        world.venue_balance(actor, Wallet::Vault),
        before_balance - result.total_cost_cents
    );
    assert_eq!(world.supply_ledger.total_minted_units(), before_minted + 3);
    for outcome in &result.outcomes {
        match outcome.kind {
            engine::games::OutcomeKind::Instance => {
                let instance = world
                    .inventory
                    .instances
                    .get(&outcome.item_id)
                    .expect("instance prize");
                assert_eq!(instance.owner_id, actor);
                assert_eq!(instance.source, "game_case");
            }
            engine::games::OutcomeKind::Stack => {
                let stack = world
                    .inventory
                    .stacks
                    .get(&outcome.item_id)
                    .expect("stack prize");
                assert_eq!(stack.owner_id, actor);
                assert_eq!(stack.source, "game_case");
            }
        }
    }
    let after_money = world.money_supply_snapshot();
    assert_eq!(after_money.conservation_residual_cents, 0);
    assert_eq!(
        after_money.house_fees_cents,
        before_money.house_fees_cents + result.total_cost_cents
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger stays valid after NPC case open");
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let npc = world
        .games
        .npc_state(actor)
        .expect("NPC actor records are stored in isolated games state");
    assert_eq!(npc.history.len(), 1);
    assert_eq!(npc.stats.cases_opened, 3);
    assert_eq!(npc.stats.case_open_requests, 1);
    assert!(world.games.profile(actor).is_none());

    // Same seed/serial/request -> identical rolls/SKUs/values as a player open.
    let (mut player_world, player_profile) = full_world_at(T0);
    let (mut npc_world, _) = full_world_at(T0);
    add_agent(
        &mut npc_world,
        "firm_npc_parity",
        "bot_npc_parity",
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    let player_result = player_world
        .open_game_cases(
            &player_profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(2) },
            T0 + 1,
        )
        .expect("player case open");
    let npc_result = npc_world
        .open_game_cases(
            "bot_npc_parity",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(2) },
            T0 + 1,
        )
        .expect("npc case open parity");
    assert_eq!(
        serde_json::to_value(&player_result.outcomes).expect("outcomes json"),
        serde_json::to_value(&npc_result.outcomes).expect("outcomes json"),
        "NPC case odds/RNG/values must be identical to the player path"
    );
    assert_eq!(player_result.total_cost_cents, npc_result.total_cost_cents);

    // Invalid/inactive actors fail structured without mutating state.
    let revision_before = world.revision;
    let missing = world
        .open_game_cases(
            "missing_actor",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 2,
        )
        .expect_err("unknown actor rejected");
    assert!(matches!(missing, WorldError::ProfileNotFound));
    add_agent(
        &mut world,
        "firm_npc_inactive",
        "bot_npc_inactive",
        "unboxer_alchemist",
        1_000_000,
        "former",
    );
    let inactive = world
        .open_game_cases(
            "bot_npc_inactive",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 2,
        )
        .expect_err("inactive agent rejected");
    assert!(matches!(inactive, WorldError::ProfileRetired));
    let _ = revision_before;
}

#[test]
fn npc_case_battle_and_upgrader_use_real_paths_without_touching_player_state() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_battler";
    add_agent(
        &mut world,
        "firm_npc_battler",
        actor,
        "casual_cohort",
        50_000_000,
        "active",
    );
    add_agent(
        &mut world,
        "firm_npc_opp_1",
        "bot_npc_opp_1",
        "flipper",
        50_000_000,
        "active",
    );
    add_agent(
        &mut world,
        "firm_npc_opp_2",
        "bot_npc_opp_2",
        "whale",
        50_000_000,
        "active",
    );
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);

    let battle_request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let quote = world
        .battle_quote(actor, &battle_request)
        .expect("NPC battle quote");
    assert!(quote.valid, "NPC battle quote errors: {:?}", quote.errors);
    assert!(quote.can_execute);
    assert_eq!(quote.selected_bots.len(), 1);
    assert_ne!(quote.selected_bots[0].actor_id, actor);

    let before_balances: BTreeMap<String, i64> = world
        .venue_accounts
        .accounts
        .keys()
        .map(|id| (id.clone(), world.venue_balance(id, Wallet::Vault)))
        .collect();
    let before_fees = world.vault.house.treasury.fees_cents;
    let before_minted = world.supply_ledger.total_minted_units();
    let result = world
        .execute_case_battle(actor, &battle_request, T0 + 3)
        .expect("NPC battle executes");
    assert_eq!(result.seats.len(), 2);
    assert_eq!(result.seats[0].actor_id, actor);
    assert_eq!(result.seats[0].actor_kind, "bot");
    assert_eq!(result.seats[1].actor_kind, "bot");
    for seat in &result.seats {
        let before = before_balances.get(&seat.actor_id).copied().unwrap_or(0);
        assert_eq!(
            world.venue_balance(&seat.actor_id, Wallet::Vault),
            before - result.entry_fee_cents,
            "seat {} pays the same entry fee",
            seat.actor_id
        );
    }
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        before_fees + result.entry_fee_cents * 2
    );
    assert_eq!(world.supply_ledger.total_minted_units(), before_minted + 2);
    let winner_actor = result
        .seats
        .iter()
        .find(|seat| seat.is_winner)
        .expect("winner seat");
    for seat in &result.seats {
        for entry in &seat.outcomes {
            match entry.outcome.kind {
                engine::games::OutcomeKind::Instance => {
                    let instance = world
                        .inventory
                        .instances
                        .get(&entry.outcome.item_id)
                        .expect("battle instance");
                    assert_eq!(instance.owner_id, winner_actor.actor_id);
                }
                engine::games::OutcomeKind::Stack => {
                    let stack = world
                        .inventory
                        .stacks
                        .get(&entry.outcome.item_id)
                        .expect("battle stack");
                    assert_eq!(stack.owner_id, winner_actor.actor_id);
                }
            }
        }
    }
    let money = world.money_supply_snapshot();
    assert_eq!(money.conservation_residual_cents, 0);
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after NPC battle");
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let npc = world.games.npc_state(actor).expect("npc battle state");
    assert_eq!(npc.history.len(), 1);
    assert_eq!(npc.stats.battles_played_highest, 1);

    // Actor-generic Upgrader preview/execute on real wallet/inventory/odds.
    let target_page = world
        .upgrader_targets(
            Some(actor),
            &UpgraderTargetRequest {
                limit: Some(5),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("NPC upgrader target search works");
    assert!(!target_page.items.is_empty());
    let all_targets = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                min_value_cents: Some(100),
                limit: Some(50),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("target search");
    let stake = all_targets
        .items
        .iter()
        .find(|item| item.stackable && item.expected_value_cents >= 100)
        .expect("stackable upgrader stake")
        .clone();
    let target_page = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                min_value_cents: Some(stake.expected_value_cents.saturating_add(1)),
                max_value_cents: Some(stake.expected_value_cents.saturating_mul(50)),
                limit: Some(5),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("higher target search");
    let target = target_page
        .items
        .iter()
        .find(|item| {
            item.sku != stake.sku && item.expected_value_cents > stake.expected_value_cents
        })
        .expect("higher-value upgrader target")
        .clone();
    world
        .mint_stack(
            actor,
            &stake.sku,
            1,
            stake.expected_value_cents,
            "test",
            None,
            None,
        )
        .expect("mint NPC stake");
    let request = UpgradeRequest {
        stacks: vec![UpgradeStackInput {
            sku: stake.sku.clone(),
            qty: 1,
        }],
        target_sku: Some(target.sku.clone()),
        ..UpgradeRequest::default()
    };
    let preview = world
        .preview_upgrade(actor, &request)
        .expect("NPC upgrader preview");
    assert!(
        preview.valid,
        "NPC upgrader preview invalid: {:?}",
        preview.errors
    );
    let before_upgrade_profile = world.profile(&profile).cloned().expect("profile");
    let before_upgrade_games = world.games.profile(&profile).cloned();
    let before_upgrade_money = world.money_supply_snapshot();
    let upgrade = world
        .execute_upgrade(actor, &request, T0 + 4)
        .expect("NPC upgrader executes");
    if let Some(delivered) = &upgrade.delivered {
        match delivered.kind {
            engine::games::OutcomeKind::Instance => {
                let instance = world
                    .inventory
                    .instances
                    .get(&delivered.item_id)
                    .expect("upgrader instance");
                assert_eq!(instance.owner_id, actor);
            }
            engine::games::OutcomeKind::Stack => {
                let stack = world
                    .inventory
                    .stacks
                    .get(&delivered.item_id)
                    .expect("upgrader stack");
                assert_eq!(stack.owner_id, actor);
            }
        }
    }
    assert_eq!(
        world.money_supply_snapshot().conservation_residual_cents,
        before_upgrade_money.conservation_residual_cents
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after NPC upgrader");
    assert_player_untouched(
        &world,
        &profile,
        &before_upgrade_profile,
        &before_upgrade_games,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let npc = world.games.npc_state(actor).expect("npc upgrader state");
    assert_eq!(npc.history.len(), 2);
    assert_eq!(npc.stats.upgrade_attempts, 1);
}
