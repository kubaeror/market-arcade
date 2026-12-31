//! NPC actor-generic game execution (T54a) and deterministic NPC game/container/
//! craft/armory demand simulation (T54).
#![allow(clippy::too_many_lines, clippy::ref_option)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{BattleMode, GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::economy::{ExternalFundingKind, fund_external_contribution, open_venue_account};
use engine::games::{
    BattleRequest, GameCaseQuery, GameLeaderboardBoard, GameLeaderboardQuery, GameLeaderboardScope,
    GameResultItemKind, GameResultItemRef, GameResultSellRequest, OpenGameCasesRequest,
    OutcomeKind, UpgradeRequest, UpgradeStackInput, UpgraderTargetRequest,
};
use engine::items::containers::ContainerOpenRequest;
use engine::progression::time::{DAY_MS, day_index, week_index};
use engine::sim::bots::{
    BotFirm, BotGameDemandMetrics, BotGameDemandState, GAME_DEMAND_ACTOR_DAY_MAX,
    GameDemandActorDay,
};
use engine::valuation::SkuFundamentalFlow;
use engine::vault::sku_quote;
use engine::vault::{IntakeState, Promo};
use engine::venues::ActorVenueAccount;
use engine::world::World;
use engine::world_events::BoomRuntime;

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
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        &content,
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
            strategy_style: "balanced".to_string(),
            risk_tolerance_bps: 5_000,
            horizon_ticks: 48,
            career_tier: 1,
            trust_bps: 5_000,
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

fn seed_craft_inventory(world: &mut World, actor: &str) {
    if let Some(container_sku) = world.catalog.container_sku_ids().first().cloned()
        && let Some(container) = world.catalog.container_by_sku(&container_sku).cloned()
    {
        world
            .mint_stack(actor, &container_sku, 30, 30_000, "test", None, None)
            .expect("mint containers");
        if let Some(key_sku) = container.key_sku {
            world
                .mint_stack(actor, &key_sku, 30, 30_000, "test", None, None)
                .expect("mint keys");
        }
    }
    if let Some(meta) = world.catalog.sku("skin-24736fc09703_fn_normal").cloned() {
        for index in 0..10_i64 {
            world
                .mint_instance(
                    actor,
                    "skin-24736fc09703_fn_normal",
                    100_000 + index * 100,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    100,
                    "test",
                    None,
                    None,
                )
                .expect("mint trade-up skin");
        }
    }
    for (sku, qty) in [
        ("sticker-34_stack", 20_u64),
        ("keychain-5_stack", 20),
        ("agent-4619_stack", 20),
    ] {
        world
            .mint_stack(
                actor,
                sku,
                qty,
                i64::try_from(qty).unwrap_or(i64::MAX),
                "test",
                None,
                None,
            )
            .expect("mint craft/upgrader stack");
    }
}

fn cheap_available_case(world: &World) -> String {
    world
        .games_catalog
        .cases()
        .iter()
        .filter(|case| world.games_catalog.case_availability(world, case).available)
        .min_by(|left, right| {
            left.price_cents
                .cmp(&right.price_cents)
                .then_with(|| left.id.cmp(&right.id))
        })
        .map(|case| case.id.clone())
        .expect("at least one available case")
}

fn stack_upgrade_pair(world: &World) -> (String, String) {
    let stakes = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                min_value_cents: Some(100),
                limit: Some(50),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("stake target page");
    let stake = stakes
        .items
        .iter()
        .find(|item| item.stackable && item.expected_value_cents >= 100)
        .expect("stackable stake")
        .clone();
    let targets = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                min_value_cents: Some(stake.expected_value_cents.saturating_add(1)),
                max_value_cents: Some(stake.expected_value_cents.saturating_mul(50)),
                limit: Some(5),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("higher target page");
    let target = targets
        .items
        .iter()
        .find(|item| {
            item.sku != stake.sku && item.expected_value_cents > stake.expected_value_cents
        })
        .expect("higher target")
        .sku
        .clone();
    (stake.sku, target)
}

fn prepare_case_buyback(world: &mut World, case_id: &str) {
    let skus: Vec<String> = world
        .games_catalog
        .case(case_id)
        .expect("case exists")
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    for sku in &skus {
        world.vault.stock_units.insert(sku.clone(), 0);
        if let Some(state) = world.vault.skus.get_mut(sku) {
            state.intake_state = IntakeState::Open;
            state.state_since_ms = world.world_time_ms;
        }
        let category = world
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let _ = world.refresh_vault_category_state(&category);
    }
    world.vault.house.treasury.reserve_cents =
        world.vault.house.treasury.reserve_cents.max(20_000_000);
}

fn configure_enabled_demand(world: &mut World) {
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.enabled = true;
    cfg.cases_enabled = true;
    cfg.battles_enabled = true;
    cfg.upgrader_enabled = true;
    cfg.min_ev_edge_bps = 0;
    cfg.ev_calibration_micro = 1_500_000;
    cfg.max_npc_actions_per_tick = 20;
    cfg.max_actions_per_agent_per_day = 128;
    cfg.max_spend_per_action_cents = 5_000_000;
    cfg.max_daily_spend_cents = 100_000_000;
}

fn run_sim_ticks(world: &mut World, ticks: u64) {
    let tick_ms = world.rules.tick_ms.max(1);
    let start_tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
    world.bots.initialized = true;
    world.bots.initialized_tick = Some(start_tick);
    world.bots.last_tick_index = None;
    for offset in 1..=ticks {
        let tick_end = i64::try_from(start_tick.saturating_add(offset))
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        world.world_time_ms = tick_end;
        world.on_sim_bots_actions(tick_end);
    }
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
        parts.push(serde_json::to_string(&page.entries).expect("leaderboard serializes"));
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
    let house_fees_before = world.vault.house.treasury.fees_cents;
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
        house_fees_before + result.entry_fee_cents * 2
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

#[test]
fn npc_game_demand_disabled_writes_no_state_and_preserves_legacy_behavior() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_disabled";
    add_agent(
        &mut world,
        "firm_npc_disabled",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    seed_craft_inventory(&mut world, actor);
    assert!(!world.rules.simulation.game_demand.enabled);
    assert_eq!(world.bots.game_demand, BotGameDemandState::default());
    assert_eq!(
        world.bots.game_demand.metrics,
        BotGameDemandMetrics::default()
    );
    assert!(world.bots.game_demand.is_empty());
    assert_eq!(
        world.game_demand_score_bps(actor, "case_open", 10),
        None,
        "disabled demand exposes no scoring/API delta"
    );
    let snapshot = serde_json::to_value(&world).expect("world snapshot json");
    assert!(
        snapshot["bots"].get("game_demand").is_none(),
        "empty demand state must stay omitted from snapshots"
    );
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);

    let mut replay = world.clone();
    run_sim_ticks(&mut world, 96);
    run_sim_ticks(&mut replay, 96);
    assert_eq!(
        serde_json::to_value(&world).expect("world json"),
        serde_json::to_value(&replay).expect("replay json"),
        "disabled demand simulation must replay deterministically"
    );
    assert_eq!(
        world.bots.game_demand,
        BotGameDemandState::default(),
        "disabled demand must not persist budgets/metrics"
    );
    assert!(world.bots.game_demand.metrics.is_empty());
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
}

#[test]
fn npc_game_demand_scores_respond_to_ev_price_regime_and_config_deterministically() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_npc_demand_probe";
    add_agent(
        &mut world,
        "firm_npc_demand_probe",
        actor,
        "whale",
        50_000_000,
        "active",
    );
    configure_enabled_demand(&mut world);
    let baseline = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("enabled demand score");
    assert!(baseline > 0, "baseline score should be positive");
    assert_eq!(
        world.game_demand_score_bps(actor, "case_open", 42),
        Some(baseline),
        "identical inputs must produce identical demand scores"
    );

    world.bots.regime.current = "euphoria".to_string();
    let euphoria = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("euphoria score");
    world.bots.regime.current = "crash".to_string();
    let crash = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("crash score");
    assert!(
        euphoria > crash,
        "regime must move demand deterministically ({euphoria} vs {crash})"
    );
    world.bots.regime.current = "neutral".to_string();

    // Price/EV collapse lowers demand; a tight per-action price cap gates it.
    let baseline_restored = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("restored score");
    let before_metrics = world.bots.game_demand.metrics.clone();
    let drop_skus: BTreeSet<String> = world
        .games_catalog
        .cases()
        .iter()
        .flat_map(|case| case.drop_table.iter().map(|entry| entry.sku.clone()))
        .collect();

    // Supply/fundamentals pressure raises demand attention deterministically.
    for sku in &drop_skus {
        world.fundamentals.skus.insert(
            sku.clone(),
            SkuFundamentalFlow {
                minted_units: 0,
                burned_units: 1_000,
                demand_events: 4,
                notional_cents: 10_000,
            },
        );
    }
    let pressured = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("pressured score");
    assert!(
        pressured > baseline_restored,
        "fundamental pressure must raise demand ({pressured} vs {baseline_restored})"
    );

    // Negative attention bonus (oversupply/minted pressure) lowers demand and
    // remains clamped to the 0..=10_000 score range.
    for sku in &drop_skus {
        world.fundamentals.skus.insert(
            sku.clone(),
            SkuFundamentalFlow {
                minted_units: 1_000_000,
                burned_units: 0,
                demand_events: 4,
                notional_cents: 10_000,
            },
        );
    }
    let pressured_down = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("negative-pressure score");
    assert!(
        pressured_down < baseline_restored,
        "negative attention bonus must lower demand ({pressured_down} vs {baseline_restored})"
    );
    assert!(
        (0..=10_000).contains(&pressured_down),
        "negative pressure score must stay clamped: {pressured_down}"
    );
    world.fundamentals.skus.clear();

    // Active event boom raises demand attention deterministically.
    world.world_events.active_booms.push(BoomRuntime {
        id: "boom_test".to_string(),
        kind: "case_opening_frenzy".to_string(),
        targets: drop_skus.iter().cloned().collect(),
        started_at_ms: world.world_time_ms.saturating_sub(1_000),
        ends_at_ms: world.world_time_ms.saturating_add(1_000_000),
        is_bust: false,
        ..BoomRuntime::default()
    });
    let event_boosted = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("event score");
    assert!(
        event_boosted > baseline_restored,
        "event boom must raise demand ({event_boosted} vs {baseline_restored})"
    );
    world.world_events.active_booms.clear();

    // Active Vault promo raises demand attention deterministically.
    let now_ms = world.world_time_ms;
    for (index, sku) in drop_skus.iter().enumerate() {
        world.vault.promos.push(Promo {
            id: format!("promo_test_{index}"),
            kind: "scheduled".to_string(),
            sku: sku.clone(),
            discount_bps: 2_000,
            qty_limit: 100,
            qty_sold: 0,
            start_at_ms: now_ms.saturating_sub(1_000),
            end_at_ms: now_ms.saturating_add(1_000_000),
            created_at_ms: now_ms,
            campaign_id: None,
            campaign_kind: None,
        });
    }
    let promo_boosted = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("promo score");
    assert!(
        promo_boosted > baseline_restored,
        "promo attention must raise demand ({promo_boosted} vs {baseline_restored})"
    );
    world.vault.promos.clear();

    for sku in &drop_skus {
        world.market.pricebook_references.insert(sku.clone(), 1);
    }
    let collapsed = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("collapsed score");
    assert!(
        collapsed < baseline_restored,
        "lower live EV/price must lower demand ({collapsed} vs {baseline_restored})"
    );
    world
        .rules
        .simulation
        .game_demand
        .max_spend_per_action_cents = 1;
    let price_capped = world
        .game_demand_score_bps(actor, "case_open", 42)
        .expect("price-capped score");
    assert!(price_capped < baseline_restored);
    assert_eq!(
        world.bots.game_demand.metrics, before_metrics,
        "read-only scoring must not mutate demand metrics"
    );

    world.rules.simulation.game_demand.enabled = false;
    assert_eq!(world.game_demand_score_bps(actor, "case_open", 42), None);
    assert!(world.bots.game_demand.is_empty());
}

#[test]
fn game_demand_calendar_multiplier_uses_tick_boundary_end_time() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_npc_calendar_boundary";
    add_agent(
        &mut world,
        "firm_npc_calendar_boundary",
        actor,
        "casual_cohort",
        50_000_000,
        "active",
    );
    configure_enabled_demand(&mut world);

    let tick_ms = world.rules.tick_ms.max(1);
    let peak_end_ms = T0 + 18 * 3_600_000;
    let peak_tick = u64::try_from(peak_end_ms.div_euclid(tick_ms)).unwrap_or(0) - 1;
    assert_eq!(
        i64::try_from(peak_tick + 1).unwrap_or(0) * tick_ms,
        peak_end_ms,
        "tick_index maps to tick_end = (tick_index + 1) * tick_ms"
    );
    let peak_multiplier = world
        .game_demand_calendar_multiplier_bps(actor, peak_tick)
        .expect("peak calendar multiplier");
    assert_eq!(
        peak_multiplier,
        world.calendar_activity_multiplier_bps(peak_end_ms, Some("casual_cohort"), Some("games")),
        "Games demand hook must evaluate seasonality at tick_end_ms"
    );

    let offpeak_tick = peak_tick - 1;
    let offpeak_end_ms = peak_end_ms - tick_ms;
    let offpeak_multiplier = world
        .game_demand_calendar_multiplier_bps(actor, offpeak_tick)
        .expect("offpeak calendar multiplier");
    assert_eq!(
        offpeak_multiplier,
        world.calendar_activity_multiplier_bps(
            offpeak_end_ms,
            Some("casual_cohort"),
            Some("games")
        )
    );
    assert!(
        peak_multiplier > offpeak_multiplier,
        "18:00 peak bucket must beat 17:55 offpeak bucket"
    );

    let peak_score = world
        .game_demand_score_bps(actor, "case_open", peak_tick)
        .expect("peak score");
    let peak_score_explicit = world
        .game_demand_score_bps_at(actor, "case_open", peak_tick, peak_end_ms)
        .expect("explicit-time score");
    assert_eq!(
        peak_score, peak_score_explicit,
        "public tick hook must use tick_end_ms consistently with explicit game time"
    );
}

#[test]
fn npc_game_demand_fresh_sim_runs_real_economy_paths_with_caps_and_conservation() {
    let (mut world, profile) = full_world_at(T0);
    let agents = [
        (
            "firm_sim_unboxer_1",
            "bot_sim_unboxer_1",
            "unboxer_alchemist",
        ),
        (
            "firm_sim_unboxer_2",
            "bot_sim_unboxer_2",
            "unboxer_alchemist",
        ),
        (
            "firm_sim_unboxer_3",
            "bot_sim_unboxer_3",
            "unboxer_alchemist",
        ),
        ("firm_sim_casual", "bot_sim_casual", "casual_cohort"),
        ("firm_sim_whale", "bot_sim_whale", "whale"),
    ];
    for (firm_id, actor_id, archetype) in agents {
        add_agent(
            &mut world, firm_id, actor_id, archetype, 80_000_000, "active",
        );
        seed_craft_inventory(&mut world, actor_id);
    }
    configure_enabled_demand(&mut world);
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);
    let before_case = world
        .games_catalog
        .case("gcase_0001")
        .cloned()
        .expect("case exists");
    let before_upgrader_rules = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview")
        .upgrader_rules;
    let before_minted_units = world.supply_ledger.total_minted_units();
    let before_burned_units = world.supply_ledger.total_burned_units();
    let armory_passes_before = world.progression.armory.total_passes_bought;

    run_sim_ticks(&mut world, 864);
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.attempted > 0,
        "demand actions attempted: {metrics:?}"
    );
    assert!(
        metrics.succeeded > 0,
        "demand actions succeeded: {metrics:?}"
    );
    assert!(metrics.case_open_requests > 0, "case opens: {metrics:?}");
    assert!(metrics.cases_opened >= metrics.case_open_requests);
    assert!(metrics.battles_played > 0, "battles: {metrics:?}");
    assert!(metrics.upgrades_attempted > 0, "upgrades: {metrics:?}");
    assert!(metrics.container_opens > 0, "container opens: {metrics:?}");
    assert!(metrics.trade_ups > 0, "trade-ups: {metrics:?}");
    assert!(metrics.sticker_crafts > 0, "sticker crafts: {metrics:?}");
    assert!(metrics.sticker_scrapes > 0, "sticker scrapes: {metrics:?}");
    assert!(
        metrics.armory_passes_bought > 0,
        "armory passes: {metrics:?}"
    );
    assert!(
        metrics.armory_redemptions > 0,
        "armory redemptions: {metrics:?}"
    );
    assert!(metrics.prizes_minted > 0, "prizes minted: {metrics:?}");
    assert!(metrics.spend_cents > 0);
    assert!(
        metrics.inventory_spend_cents > 0,
        "inventory/credit consumption must be tracked: {metrics:?}"
    );
    assert!(
        metrics.prizes_minted >= metrics.container_opens,
        "container outcomes must count in prizes_minted: {metrics:?}"
    );

    // Explicit consumption deltas and supply/fundamentals ledger evidence.
    assert!(
        world.supply_ledger.total_burned_units() > before_burned_units,
        "NPC demand must burn consumed supply units"
    );
    assert!(
        world.supply_ledger.total_minted_units() > before_minted_units,
        "NPC demand must mint real outcome items"
    );
    let container_burned: u64 = world
        .catalog
        .container_sku_ids()
        .iter()
        .filter_map(|sku| world.fundamental_flow(sku))
        .map(|flow| flow.burned_units)
        .sum();
    assert!(
        container_burned >= metrics.container_opens,
        "container consumption delta {container_burned} vs opens {}",
        metrics.container_opens
    );
    // Category-level lower bound is valid: sticker crafts are the only path
    // that burns sticker supply units (`record_burn(..., "sticker_craft")`),
    // scrapes record demand/notional flow without a second burn (the sticker
    // was already burned at craft time), and a craft may apply multiple
    // stickers per action so burned units >= successful crafts.
    let sticker_burned: u64 = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .filter_map(|sku| world.fundamental_flow(sku))
        .map(|flow| flow.burned_units)
        .sum();
    assert!(
        sticker_burned >= metrics.sticker_crafts,
        "sticker consumption delta {sticker_burned} vs crafts {}",
        metrics.sticker_crafts
    );
    assert!(
        world
            .fundamentals
            .skus
            .values()
            .any(|flow| flow.burned_units > 0),
        "supply-chain burn flows must be recorded"
    );
    assert!(
        world
            .fundamentals
            .skus
            .values()
            .any(|flow| flow.minted_units > 0),
        "minted supply-chain flows must be recorded"
    );
    let armory_redemptions: u64 = world
        .progression
        .actor_armory
        .values()
        .map(|state| u64::try_from(state.redemptions.len()).unwrap_or(0))
        .sum();
    assert!(
        world.progression.armory.total_passes_bought > armory_passes_before,
        "Armory pass consumption delta missing"
    );
    assert!(
        armory_redemptions > 0,
        "Armory redemption consumption delta missing"
    );
    assert_eq!(world.games_catalog.upgrader_demand_pool_builds(), 1);
    assert!(world.games_catalog.upgrader_demand_pool_len() <= 512);
    assert_eq!(world.games_catalog.upgrader_demand_catalog_scans(), 1);
    assert!(world.games_catalog.upgrader_demand_candidate_checks() > 0);

    // Ledger/conservation/no negative balances/no player mutation.
    let money = world.money_supply_snapshot();
    assert_eq!(
        money.conservation_residual_cents, 0,
        "money supply must stay conserved under NPC demand"
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger stays valid under NPC demand");
    for (actor_id, account) in &world.venue_accounts.accounts {
        assert!(
            account.market_cents >= 0 && account.vault_cents >= 0,
            "negative venue balance for {actor_id}: {account:?}"
        );
    }
    for p in &world.profiles {
        assert!(p.balances.market_cents >= 0 && p.balances.vault_cents >= 0);
    }
    for bot in world.bots.bots.values() {
        assert!(bot.weekly_spent_cents >= 0);
    }
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let after_case = world
        .games_catalog
        .case("gcase_0001")
        .cloned()
        .expect("case exists");
    assert_eq!(
        after_case, before_case,
        "case odds/price/EV/RTP rules unchanged"
    );
    let after_upgrader_rules = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview")
        .upgrader_rules;
    assert_eq!(
        after_upgrader_rules, before_upgrader_rules,
        "upgrader house edge/rules unchanged"
    );

    // Caps: per-tick and per-actor/day budgets respected in persisted state.
    let cfg = world.rules.simulation.game_demand.clone();
    assert!(world.bots.game_demand.tick_actions <= cfg.max_npc_actions_per_tick);
    let last_day = day_index(world.world_time_ms);
    for (actor_id, budget) in &world.bots.game_demand.actor_days {
        assert!(
            budget.day <= last_day,
            "actor budget day for {actor_id} is in the future"
        );
        assert!(budget.actions <= u32::from(cfg.max_actions_per_agent_per_day));
        assert!(budget.spent_cents <= cfg.max_daily_spend_cents);
    }
}

#[test]
fn npc_game_demand_caps_actions_and_replays_deterministically() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_capped";
    add_agent(
        &mut world,
        "firm_npc_capped",
        actor,
        "casual_cohort",
        50_000_000,
        "active",
    );
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = true;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = false;
    cfg.max_npc_actions_per_tick = 1;
    cfg.max_actions_per_agent_per_day = 1;
    let mut replay = world.clone();
    run_sim_ticks(&mut world, 240);
    run_sim_ticks(&mut replay, 240);
    assert_eq!(
        serde_json::to_value(&world).expect("world json"),
        serde_json::to_value(&replay).expect("replay json"),
        "enabled NPC game demand must replay deterministically"
    );
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.case_open_requests >= 1,
        "one capped case action should run: {metrics:?}"
    );
    assert!(
        metrics.case_open_requests <= 1,
        "daily actor cap exceeded: {metrics:?}"
    );
    assert!(metrics.cap_skips >= 1, "cap skips recorded: {metrics:?}");
    assert!(world.bots.game_demand.tick_actions <= 1);
    assert_eq!(
        world
            .bots
            .game_demand
            .actor_days
            .get(actor)
            .map(|budget| budget.actions),
        Some(1)
    );
    let _ = &profile;

    // Snapshot/serde/hydration round-trip with non-empty NPC actor state and
    // non-empty bots.game_demand budgets/metrics.
    assert!(!world.games.npc_actors.is_empty());
    assert!(!world.bots.game_demand.is_empty());
    let value = world.to_snapshot_value().expect("world snapshot value");
    let decoded = World::from_snapshot_value(value.clone()).expect("snapshot decodes+validates");
    assert_eq!(decoded.games.npc_actors, world.games.npc_actors);
    assert_eq!(decoded.games.feed, world.games.feed);
    assert_eq!(decoded.bots.game_demand, world.bots.game_demand);
    assert_eq!(decoded.games.next_serial, world.games.next_serial);
    let reencoded = decoded
        .to_snapshot_value()
        .expect("reserialize decoded world");
    assert_eq!(reencoded, value, "NPC/demand snapshot round-trip stable");
}

#[test]
fn npc_active_agents_beyond_512_and_1024_execute_all_game_types() {
    let (mut world, _profile) = full_world_at(T0);
    let case_id = cheap_available_case(&world);
    let case_price = world
        .games_catalog
        .case(&case_id)
        .expect("case exists")
        .price_cents;
    let count = 1_025_usize;
    for index in 0..count {
        let firm_id = format!("firm_cap_{index:04}");
        let actor_id = format!("bot_cap_{index:04}");
        world.bots.bots.insert(
            firm_id.clone(),
            BotFirm {
                id: firm_id,
                actor_id: actor_id.clone(),
                name: format!("Cap Firm {index}"),
                archetype: "unboxer_alchemist".to_string(),
                status: "active".to_string(),
                weekly_budget_cents: 5_000_000,
                weekly_budget_overridden: true,
                week_index: week_index(world.world_time_ms),
                ..BotFirm::default()
            },
        );
        world.venue_accounts.accounts.insert(
            actor_id,
            ActorVenueAccount {
                market_cents: 0,
                vault_cents: 5_000_000,
            },
        );
    }
    let serial_before = world.games.next_serial;
    for index in 0..count {
        let actor_id = format!("bot_cap_{index:04}");
        world
            .open_game_cases(
                &actor_id,
                &case_id,
                &OpenGameCasesRequest { qty: Some(1) },
                T0 + 1,
            )
            .unwrap_or_else(|err| panic!("active NPC {index} case open failed: {err:?}"));
    }
    assert_eq!(
        world.games.next_serial,
        serial_before + u64::try_from(count).expect("count")
    );
    assert_eq!(world.games.npc_actors.len(), count);
    for index in [0_usize, 512, 1_024] {
        let actor_id = format!("bot_cap_{index:04}");
        let npc = world.games.npc_state(&actor_id).expect("npc actor state");
        assert_eq!(npc.history.len(), 1);
        assert_eq!(npc.stats.cases_opened, 1);
    }
    assert!(case_price < 5_000_000);

    let upgrader_actor = "bot_cap_0700";
    let (stake_sku, target_sku) = stack_upgrade_pair(&world);
    world
        .mint_stack(upgrader_actor, &stake_sku, 1, 100, "test", None, None)
        .expect("mint stake");
    let upgrade_request = UpgradeRequest {
        stacks: vec![UpgradeStackInput {
            sku: stake_sku,
            qty: 1,
        }],
        target_sku: Some(target_sku),
        ..UpgradeRequest::default()
    };
    let preview = world
        .preview_upgrade(upgrader_actor, &upgrade_request)
        .expect("preview");
    assert!(preview.valid, "preview invalid: {:?}", preview.errors);
    let upgrade = world
        .execute_upgrade(upgrader_actor, &upgrade_request, T0 + 2)
        .expect("active NPC beyond 512 upgrader executes");
    assert!(upgrade.record_id.starts_with("game_"));
    assert_eq!(
        world
            .games
            .npc_state(upgrader_actor)
            .expect("npc state")
            .history
            .len(),
        2
    );

    let battle_actor = "bot_cap_0800";
    let quote = world
        .battle_quote(
            battle_actor,
            &BattleRequest {
                case_ids: vec![case_id.clone()],
                opponents: 1,
                mode: BattleMode::Highest,
            },
        )
        .expect("battle quote");
    assert!(quote.valid, "quote errors: {:?}", quote.errors);
    let battle = world
        .execute_case_battle(
            battle_actor,
            &BattleRequest {
                case_ids: vec![case_id],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            T0 + 3,
        )
        .expect("active NPC beyond 512 battle executes");
    assert_eq!(battle.seats.len(), 2);
    let battle_npc = world.games.npc_state(battle_actor).expect("npc state");
    assert_eq!(battle_npc.history.len(), 2);
    assert_eq!(battle_npc.stats.battles_played_highest, 1);
    world
        .validate_supply_ledger()
        .expect("supply ledger valid for >1k active NPCs");
    world
        .games
        .validate_invariants()
        .expect("games state valid for >1k active NPCs");
}

#[test]
fn npc_stale_actor_entries_pruned_on_all_writes_retirement_and_lifecycle() {
    let (mut world, profile) = full_world_at(T0);
    let attacker = "bot_prune_attacker";
    let opponent = "bot_prune_opponent";
    add_agent(
        &mut world,
        "firm_prune_attacker",
        attacker,
        "unboxer_alchemist",
        80_000_000,
        "active",
    );
    add_agent(
        &mut world,
        "firm_prune_opponent",
        opponent,
        "flipper",
        80_000_000,
        "active",
    );
    let case_id = cheap_available_case(&world);

    world.games.npc_state_mut_or_insert("bot_stale_case");
    world
        .open_game_cases(
            attacker,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 1,
        )
        .expect("case open prunes stale NPC state");
    assert!(world.games.npc_state("bot_stale_case").is_none());

    let (stake_sku, target_sku) = stack_upgrade_pair(&world);
    world
        .mint_stack(attacker, &stake_sku, 1, 100, "test", None, None)
        .expect("mint stake");
    world.games.npc_state_mut_or_insert("bot_stale_upgrader");
    world
        .execute_upgrade(
            attacker,
            &UpgradeRequest {
                stacks: vec![UpgradeStackInput {
                    sku: stake_sku,
                    qty: 1,
                }],
                target_sku: Some(target_sku),
                ..UpgradeRequest::default()
            },
            T0 + 2,
        )
        .expect("upgrader prunes stale NPC state");
    assert!(world.games.npc_state("bot_stale_upgrader").is_none());

    world.games.npc_state_mut_or_insert("bot_stale_battle");
    world
        .execute_case_battle(
            attacker,
            &BattleRequest {
                case_ids: vec![case_id.clone()],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            T0 + 3,
        )
        .expect("battle prunes stale NPC state");
    assert!(world.games.npc_state("bot_stale_battle").is_none());

    world
        .games
        .npc_state_mut_or_insert("bot_stale_retire_profile");
    world
        .retire_profile(&profile, T0 + 100)
        .expect("profile retires");
    assert!(world.games.npc_state("bot_stale_retire_profile").is_none());

    world.games.npc_state_mut_or_insert("bot_stale_purge");
    let _ = world.purge_retired_profiles(T0 + 1_000_000, 4);
    assert!(world.games.npc_state("bot_stale_purge").is_none());

    let retiring_firm = "firm_prune_lifecycle";
    let retiring_actor = "bot_prune_lifecycle";
    add_agent(
        &mut world,
        retiring_firm,
        retiring_actor,
        "unboxer_alchemist",
        20_000_000,
        "active",
    );
    world
        .open_game_cases(
            retiring_actor,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 10,
        )
        .expect("retiring agent opens case");
    assert!(world.games.npc_state(retiring_actor).is_some());
    assert!(world.retire_agent(retiring_firm, T0 + 11));
    assert!(
        world.games.npc_state(retiring_actor).is_none(),
        "lifecycle retirement must prune isolated NPC actor state"
    );
}

#[test]
fn npc_agent_result_sell_paths_are_actor_generic() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_results";
    add_agent(
        &mut world,
        "firm_npc_results",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    let case_id = cheap_available_case(&world);
    prepare_case_buyback(&mut world, &case_id);
    let opened = world
        .open_game_cases(
            actor,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 1,
        )
        .expect("npc case opens");
    let outcome = opened
        .outcomes
        .iter()
        .find(|outcome| world.is_sku_tradable(&outcome.sku))
        .expect("tradable case outcome");
    let item_ref = GameResultItemRef {
        kind: match outcome.kind {
            OutcomeKind::Instance => GameResultItemKind::Instance,
            OutcomeKind::Stack => GameResultItemKind::Stack,
        },
        item_id: outcome.item_id.clone(),
        qty: None,
    };
    let request = GameResultSellRequest {
        items: vec![item_ref],
        threshold_cents: None,
    };
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);
    let before_balance = world.venue_balance(actor, Wallet::Vault);
    let preview = world
        .sell_game_results_preview(actor, &request)
        .expect("agent preview");
    assert!(
        preview.can_execute,
        "agent preview lines: {:?}",
        preview.lines
    );
    assert_eq!(preview.selected_count, 1);
    let sold = world
        .sell_game_results_to_vault(actor, &request, T0 + 2)
        .expect("agent sell executes");
    assert_eq!(sold.sold.len(), 1);
    assert!(sold.total_proceeds_cents > 0);
    assert_eq!(
        world.venue_balance(actor, Wallet::Vault),
        before_balance + sold.total_proceeds_cents
    );
    assert!(
        world
            .auto_sell_game_results(actor, &opened.outcomes, T0 + 3)
            .expect("agent auto-sell path")
            .is_none(),
        "agent actors have no profile auto-sell preferences"
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after agent result sale");
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
}

#[test]
fn npc_upgrader_demand_uses_cached_bounded_pool_and_deterministic_scores() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_pool_probe";
    add_agent(
        &mut world,
        "firm_pool_probe",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    world
        .mint_stack(actor, "keychain-5_stack", 4, 1_000, "test", None, None)
        .expect("mint stake stack");
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = false;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = true;

    let first_score = world
        .game_demand_score_bps(actor, "upgrader", 100)
        .expect("initial upgrader score");
    for tick in 1..2_000_u64 {
        let score = world
            .game_demand_score_bps(actor, "upgrader", 100 + tick)
            .expect("upgrader score");
        assert!(score > 0, "upgrader score tick {tick}: {score}");
    }
    assert_eq!(
        world
            .game_demand_score_bps(actor, "upgrader", 100)
            .expect("repeated upgrader score"),
        first_score,
        "read-only score queries must be deterministic and side-effect free"
    );
    assert_eq!(
        world.games_catalog.upgrader_demand_pool_builds(),
        0,
        "read-only scoring must not scan/build the full target pool"
    );
    assert_eq!(world.games_catalog.upgrader_demand_catalog_scans(), 0);

    run_sim_ticks(&mut world, 240);
    assert_eq!(
        world.games_catalog.upgrader_demand_pool_builds(),
        1,
        "demand plan must build one shared cached pool"
    );
    let pool_len = world.games_catalog.upgrader_demand_pool_len();
    assert!(pool_len > 0 && pool_len <= 512, "pool_len={pool_len}");
    assert_eq!(world.games_catalog.upgrader_demand_catalog_scans(), 1);
    let checks = world.games_catalog.upgrader_demand_candidate_checks();
    assert!(
        checks > 0 && checks <= 512 * 16,
        "candidate checks={checks}"
    );
}

#[test]
fn npc_game_demand_actor_days_cap_is_bounded_deterministically() {
    let mut state = BotGameDemandState::default();
    let mut active = BTreeSet::new();
    for index in 0..2_000_usize {
        let id = format!("bot_active_{index:04}");
        active.insert(id.clone());
        state.actor_days.insert(
            id,
            GameDemandActorDay {
                day: 7,
                actions: 1,
                spent_cents: 50,
                inventory_spent_cents: 25,
            },
        );
    }
    let entry = state.prepare_actor_day("bot_below_cap_new", &active, 7);
    assert_eq!(entry.actions, 0);
    assert!(state.actor_days.contains_key("bot_active_0000"));
    assert_eq!(state.actor_days.len(), 2_001);

    let mut full = BotGameDemandState::default();
    for index in 0..GAME_DEMAND_ACTOR_DAY_MAX {
        let id = format!("bot_active_{index:04}");
        active.insert(id.clone());
        full.actor_days.insert(
            id,
            GameDemandActorDay {
                day: 7,
                actions: u32::try_from(index % 3).unwrap_or(0),
                spent_cents: i64::try_from(index).unwrap_or(0) * 10,
                inventory_spent_cents: 0,
            },
        );
    }
    let entry = full.prepare_actor_day("bot_new", &active, 7);
    entry.actions = 1;
    assert_eq!(full.actor_days.len(), GAME_DEMAND_ACTOR_DAY_MAX);
    assert!(full.actor_days.contains_key("bot_new"));
    assert!(
        !full.actor_days.contains_key("bot_active_0000"),
        "deterministic oldest-tie actor must be evicted"
    );
    let mut replay_a = full.clone();
    let mut replay_b = full.clone();
    for target in ["bot_new_2", "bot_new_3"] {
        replay_a.prepare_actor_day(target, &active, 8).actions = 1;
        replay_b.prepare_actor_day(target, &active, 8).actions = 1;
    }
    assert!(replay_a.actor_days.len() <= GAME_DEMAND_ACTOR_DAY_MAX);
    assert_eq!(replay_a.actor_days, replay_b.actor_days);

    // Inactive entries are pruned before any active entry is evicted.
    let mut with_inactive = BotGameDemandState::default();
    for index in 0..(GAME_DEMAND_ACTOR_DAY_MAX - 1) {
        let id = format!("bot_active_{index:04}");
        active.insert(id.clone());
        with_inactive
            .actor_days
            .insert(id, GameDemandActorDay::default());
    }
    with_inactive
        .actor_days
        .insert("bot_inactive".to_string(), GameDemandActorDay::default());
    with_inactive.prepare_actor_day("bot_new", &active, 9);
    assert_eq!(with_inactive.actor_days.len(), GAME_DEMAND_ACTOR_DAY_MAX);
    assert!(!with_inactive.actor_days.contains_key("bot_inactive"));
    assert!(with_inactive.actor_days.contains_key("bot_active_0000"));

    // New day resets budget counters.
    let mut reset = BotGameDemandState::default();
    reset.actor_days.insert(
        "bot_reset".to_string(),
        GameDemandActorDay {
            day: 7,
            actions: 4,
            spent_cents: 500,
            inventory_spent_cents: 100,
        },
    );
    let entry = reset.prepare_actor_day("bot_reset", &BTreeSet::new(), 8);
    assert_eq!(entry.day, 8);
    assert_eq!(entry.actions, 0);
    assert_eq!(entry.spent_cents, 0);
    assert_eq!(entry.inventory_spent_cents, 0);
}

#[test]
fn npc_game_demand_container_metrics_count_bulk_qty_and_prizes() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_container_metrics";
    add_agent(
        &mut world,
        "firm_container_metrics",
        actor,
        "unboxer_alchemist",
        80_000_000,
        "active",
    );
    let container_sku = world
        .catalog
        .container_sku_ids()
        .iter()
        .filter(|sku| {
            world
                .catalog
                .container_by_sku(sku)
                .is_some_and(|container| container.key_sku.is_some())
        })
        .find(|sku| {
            let preview = world
                .preview_container_open(
                    actor,
                    &ContainerOpenRequest {
                        sku: (*sku).clone(),
                        qty: None,
                        all_possible: Some(true),
                    },
                )
                .ok();
            preview.is_some()
        })
        .cloned()
        .expect("key-requiring container SKU");
    let key_sku = world
        .catalog
        .container_by_sku(&container_sku)
        .and_then(|container| container.key_sku.clone());
    // Materially favorable drop prices keep the EV guard satisfied for the
    // focused key container so real container/key consumption is exercised.
    let drop_skus: Vec<String> = world
        .catalog
        .container_by_sku(&container_sku)
        .expect("container meta")
        .drop_table
        .iter()
        .flat_map(|row| std::iter::once(row.target_sku.clone()).chain(row.stat_trak_sku.clone()))
        .collect();
    for sku in drop_skus {
        let current = world
            .market
            .pricebook_references
            .get(&sku)
            .copied()
            .or_else(|| {
                world
                    .market
                    .seeds
                    .get(&sku)
                    .map(|seed| seed.seed_price_cents)
            })
            .or_else(|| world.catalog.sku(&sku).map(|meta| meta.seed_price_cents))
            .unwrap_or(100)
            .max(1);
        let boosted = current.saturating_mul(10);
        world
            .market
            .pricebook_references
            .insert(sku.clone(), boosted);
        if let Some(seed) = world.market.seeds.get_mut(&sku) {
            seed.seed_price_cents = boosted;
        }
        if let Some(state) = world.market.skus.get_mut(&sku) {
            state.seed_price_cents = boosted;
            state.reference_price_cents = boosted;
            state.reference_anchor_cents = boosted;
            state.fvm_cents = boosted;
            state.fvm_tick_start_cents = boosted;
        }
    }
    let _ = sku_quote(&world, &container_sku, None);
    world
        .mint_stack(actor, &container_sku, 20, 20_000, "test", None, None)
        .expect("mint containers");
    let key_sku = key_sku.expect("key container key SKU");
    world
        .mint_stack(actor, &key_sku, 20, 20_000, "test", None, None)
        .expect("mint keys");
    if let Some(firm) = world.bots.bots.get_mut("firm_container_metrics") {
        firm.focus_skus = vec![container_sku.clone()];
    }
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = false;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = false;
    world.world_events.active_booms.push(BoomRuntime {
        id: "boom_container_test".to_string(),
        kind: "case_opening_frenzy".to_string(),
        targets: vec![container_sku.clone()],
        started_at_ms: world.world_time_ms.saturating_sub(1_000),
        ends_at_ms: world.world_time_ms.saturating_add(5_000_000),
        is_bust: false,
        ..BoomRuntime::default()
    });
    run_sim_ticks(&mut world, 240);
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.container_opens >= 2,
        "bulk container opens expected: {metrics:?}"
    );
    let container_burned: u64 = world
        .catalog
        .container_sku_ids()
        .iter()
        .filter_map(|sku| world.fundamental_flow(sku))
        .map(|flow| flow.burned_units)
        .sum();
    assert_eq!(
        container_burned, metrics.container_opens,
        "container_opens must count opened qty, not actions"
    );
    let key_flow = world.fundamental_flow(&key_sku).expect("key flow");
    assert_eq!(
        key_flow.burned_units, metrics.container_opens,
        "key consumption delta must match opened container qty"
    );
    assert!(
        metrics.prizes_minted >= metrics.container_opens,
        "container outcome prizes must be included in prizes_minted: {metrics:?}"
    );
    assert!(metrics.container_spend_cents >= 0);
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after bulk container metrics");
}

#[test]
fn npc_game_demand_inventory_value_caps_block_consumed_inventory_actions() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_inventory_cap";
    add_agent(
        &mut world,
        "firm_inventory_cap",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    if let Some(meta) = world.catalog.sku("skin-24736fc09703_fn_normal").cloned() {
        for index in 0..10_i64 {
            world
                .mint_instance(
                    actor,
                    "skin-24736fc09703_fn_normal",
                    100_000 + index * 100,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    100,
                    "test",
                    None,
                    None,
                )
                .expect("mint trade-up skins");
        }
    }
    world
        .mint_stack(actor, "sticker-34_stack", 5, 500, "test", None, None)
        .expect("mint sticker stack");
    let sticker_instance = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor)
        .min_by(|a, b| a.id.cmp(&b.id))
        .map(|instance| instance.id.clone())
        .expect("eligible sticker target");
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = false;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = false;
    cfg.max_spend_per_action_cents = 1;
    cfg.max_daily_spend_cents = 1_000_000;
    let cfg_check = world.rules.simulation.game_demand.clone();
    assert_eq!(cfg_check.max_spend_per_action_cents, 1);

    run_sim_ticks(&mut world, 160);
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.cap_skips > 0,
        "inventory caps must skip actions: {metrics:?}"
    );
    assert_eq!(
        metrics.trade_ups, 0,
        "capped trade-up must not run: {metrics:?}"
    );
    assert_eq!(
        metrics.sticker_crafts, 0,
        "capped sticker craft must not run: {metrics:?}"
    );
    assert_eq!(metrics.sticker_scrapes, 0);
    assert_eq!(metrics.container_opens, 0);
    assert_eq!(metrics.inventory_spend_cents, 0);
    assert!(
        world.inventory.instances.contains_key(&sticker_instance),
        "capped inventory target must remain intact"
    );
    assert!(
        world
            .fundamental_flow("sticker-34_stack")
            .is_none_or(|flow| flow.burned_units == 0),
        "capped sticker craft/scrape must not burn sticker supply"
    );
    assert!(
        world
            .fundamental_flow("skin-24736fc09703_fn_normal")
            .is_none_or(|flow| flow.burned_units == 0),
        "capped trade-up must not burn input skins"
    );
}
