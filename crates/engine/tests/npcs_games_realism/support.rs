//! Shared fixtures and helpers for NPC game-realism integration tests.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::economy::{ExternalFundingKind, fund_external_contribution, open_venue_account};
use engine::games::{
    BotGameStats, GameFeedEntry, GameLeaderboardBoard, GameLeaderboardQuery, GameLeaderboardScope,
    ProfileGamesState, UpgraderTargetRequest,
};
use engine::progression::time::{DAY_MS, week_index};
use engine::sim::bots::BotFirm;
use engine::vault::IntakeState;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 10 * DAY_MS;
pub(super) const CHEAP_CASE: &str = "gcase_0072";

pub(super) type FullData = (Catalog, ContentBundle, PriceBook, GamesArtifact);

pub(super) fn full_data() -> &'static FullData {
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

pub(super) fn full_world_at(now_ms: i64) -> (World, String) {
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

pub(super) fn add_agent(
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

pub(super) fn seed_craft_inventory(world: &mut World, actor: &str) {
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

pub(super) fn cheap_available_case(world: &World) -> String {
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

pub(super) fn stack_upgrade_pair(world: &World) -> (String, String) {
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

pub(super) fn prepare_case_buyback(world: &mut World, case_id: &str) {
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

pub(super) fn configure_enabled_demand(world: &mut World) {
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

pub(super) fn run_sim_ticks(world: &mut World, ticks: u64) {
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

pub(super) fn leaderboard_snapshot(world: &World) -> String {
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

pub(super) fn assert_player_untouched(
    world: &World,
    profile: &str,
    before_profile: &engine::profile::Profile,
    before_games_profile: &Option<ProfileGamesState>,
    before_feed: &[GameFeedEntry],
    before_bot_stats: &BTreeMap<String, BotGameStats>,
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
