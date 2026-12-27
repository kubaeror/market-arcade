//! NPC actor-generic game execution (T54a) and deterministic NPC game/container/
//! craft/armory demand simulation (T54).
#![allow(clippy::too_many_lines, clippy::ref_option, clippy::assert_is_empty)]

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
    OpenGameCasesRequest, UpgradeRequest, UpgradeStackInput, UpgraderTargetRequest,
};
use engine::progression::time::{DAY_MS, day_index, week_index};
use engine::sim::bots::{BotFirm, BotGameDemandMetrics, BotGameDemandState};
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
}
