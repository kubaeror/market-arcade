//! Task T29: bounded conserved agent lifecycle, archives/tombstones,
//! replenishment, alias indexes and inactive-actor guards.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use domain::content::config::GameConfig;
use domain::enums::{Difficulty, Venue};
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use engine::economy::money_supply;
use engine::exchange::{ExchangeOfferRequest, OtcQuoteRequest, ShopTradeRequest};
use engine::games::{BattleMode, BattleRequest, OpenGameCasesRequest, UpgradeRequest};
use engine::items::TradeUpRequest;
use engine::lots::{
    CreateAuctionRequest, CreateBundleRequest, CreateLiquidationRequest, LotBidStatus, LotStatus,
};
use engine::market::IcebergStatus;
use engine::market::requests::{BasketRequest, LadderRequest, OrderRequest};
use engine::predictions::PredictionTradeRequest;
use engine::quiet::{QuietDealRequest, QuietDealStatus, QuietIndicationRequest};
use engine::sim::bots::{AgentDirectoryQuery, AgentPublicProfileView, AgentStatus, BotFirm};
use engine::tape::TapePrintInput;
use engine::vault::{BuybackRequest, CheckoutLineRequest, CheckoutRequest};
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn configured_world(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

fn small_enabled_config(_config: &mut GameConfig) {}

fn enabled_world(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    configured_world(seed, |config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = [
            "market_maker",
            "flipper",
            "sniper",
            "collector_fund",
            "whale",
            "casual_cohort",
            "unboxer_alchemist",
            "analyst",
        ]
        .into_iter()
        .map(|archetype| (archetype.to_string(), 1_u32))
        .collect();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 60;
        config.simulation.population.max_archived = 64;
        config.simulation.population.birth_cadence_ticks = 1;
        config.simulation.population.retire_cadence_ticks = 2;
        config.simulation.population.replenish_delay_ticks = 2;
        config.simulation.population.max_births_per_tick = 2;
        config.simulation.population.max_retirements_per_tick = 1;
        configure(config);
    })
}

fn assert_conserved(world: &mut World, label: &str) {
    let supply = money_supply(world);
    assert_eq!(
        supply.conservation_residual_cents, 0,
        "{label}: cash conservation residual"
    );
    assert_eq!(
        supply.total_cents, supply.external_net_inflow_cents,
        "{label}: total cash equals tracked external inflow"
    );
    world
        .validate_supply_ledger()
        .unwrap_or_else(|err| panic!("{label}: supply ledger invalid: {err:?}"));
}

fn first_active_generated(world: &World, prefix: &str) -> engine::sim::bots::BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id.starts_with(prefix)
                && world.bot_balances_cents(&bot.actor_id).0.gt(&0)
                && world.bot_balances_cents(&bot.actor_id).1.gt(&0)
        })
        .or_else(|| {
            world.bots.bots.values().find(|bot| {
                bot.is_active()
                    && bot.id.starts_with(prefix)
                    && world.bot_balances_cents(&bot.actor_id).0 > 0
            })
        })
        .or_else(|| world.bots.bots.values().find(|bot| bot.is_active()))
        .unwrap_or_else(|| panic!("no active bot with prefix {prefix}"))
        .clone()
}

fn tape_print(buyer: &str, seller: &str, price: i64) -> TapePrintInput {
    TapePrintInput {
        sku: "crate-4090_stack".to_string(),
        qty: 1,
        unit_price_cents: price,
        gross_cents: price,
        venue: Venue::Market,
        buyer_id: buyer.to_string(),
        seller_id: seller.to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    }
}

#[test]
fn scheduled_lifecycle_births_retires_replenishes_deterministically_and_conserves() {
    let (mut first, _catalog, _content) = enabled_world(730, small_enabled_config);
    let (mut second, _catalog2, _content2) = enabled_world(730, small_enabled_config);
    let tick_ms = first.rules.tick_ms.max(1);
    let initial_active = first.active_agent_count();
    let initial_serial = first.bots.next_agent_serial;
    assert!(initial_active >= 34, "founders + generated seeded");
    assert_eq!(first.former_agent_count(), 0);

    for tick in 1..=40_u64 {
        let tick_end_ms = i64::try_from(tick).unwrap_or(0).saturating_mul(tick_ms);
        first.on_sim_bots_maintenance(tick_end_ms);
        second.on_sim_bots_maintenance(tick_end_ms);
    }

    assert!(
        first.former_agent_count() > 0,
        "scheduled retirement must archive former agents"
    );
    assert!(
        first.bots.next_agent_serial > initial_serial,
        "replenishment must birth replacement agents"
    );
    let active = first.active_agent_count();
    assert!(active > 0, "population remains active");
    assert!(
        active <= usize::try_from(first.rules.simulation.population.max_active).unwrap_or(0),
        "active count respects max_active"
    );
    assert!(
        first.former_agent_count()
            <= usize::try_from(first.rules.simulation.population.max_archived).unwrap_or(0),
        "archive respects max_archived"
    );
    // Replenishment keeps every configured archetype represented.
    let bands = first.active_agent_band_counts();
    for archetype in [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ] {
        assert!(
            bands.get(archetype).copied().unwrap_or(0) > 0,
            "archetype {archetype} must stay populated"
        );
    }

    let active_ids: Vec<String> = first.bots.bots.keys().cloned().collect();
    assert_eq!(
        active_ids,
        second.bots.bots.keys().cloned().collect::<Vec<_>>(),
        "lifecycle determinism: active ids identical"
    );
    let former_ids: Vec<String> = first.bots.former_agents.keys().cloned().collect();
    assert_eq!(
        former_ids,
        second
            .bots
            .former_agents
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        "lifecycle determinism: archive ids identical"
    );
    for (firm_id, bot) in &first.bots.bots {
        let other = second.bots.bots.get(firm_id).expect("same active bot");
        assert_eq!(bot.actor_id, other.actor_id);
        assert_eq!(bot.status, other.status);
    }
    assert_eq!(
        first.bots.former_agents, second.bots.former_agents,
        "lifecycle determinism: archive records identical"
    );

    let mut seen_actors = BTreeSet::new();
    for bot in first.bots.bots.values() {
        assert!(seen_actors.insert(bot.actor_id.clone()));
        assert!(first.venue_accounts.accounts.contains_key(&bot.actor_id));
    }
    for former in first.bots.former_agents.values() {
        assert!(first.venue_accounts.accounts.contains_key(&former.actor_id));
        assert!(!former.actor_id.trim().is_empty());
    }
    assert_conserved(&mut first, "scheduled lifecycle");
}

#[test]
fn retired_rival_is_replaced_and_old_refs_resolve_via_archive() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let before = world.ensure_rivals_for_profile(&alice, T0);
    assert!(!before.is_empty());
    let old = before[0].firm_id.clone();
    let old_bot = world
        .bots
        .bots
        .get(&old)
        .cloned()
        .unwrap_or_else(|| panic!("assigned rival {old} is an active registered agent"));
    let old_actor = old_bot.actor_id.clone();
    let old_name = old_bot.name.clone();
    // A public print referencing the soon-to-be-retired rival.
    let _ = world.record_tape_print(tape_print(&old_actor, "vault_retail", 9_000));

    assert!(world.retire_agent(&old, T0 + 5_000));
    assert!(!world.bots.bots.contains_key(&old));
    assert_eq!(
        world.former_agent(&old).map(|former| former.status),
        Some(AgentStatus::Retired)
    );
    assert_eq!(
        world.agent_account(&old).map(|account| account.status),
        Some(AgentStatus::Retired)
    );
    assert!(world.firm_actor_is_inactive(&old_actor));
    assert!(
        world.firm_actor_is_inactive(&format!("firm_{old}")),
        "alias-insensitive inactive guard"
    );
    assert_eq!(world.firm_id_for_actor_alias(&old_actor), Some(old.clone()));
    assert_eq!(
        engine::economy::public_actor_label(&world, &old_actor),
        old_name
    );

    // Old rival refs remain resolvable through the archive.
    let old_profile = world
        .rival_profile_view(&old, T0 + 6_000)
        .expect("archived rival profile resolves");
    assert_eq!(old_profile.firm.firm_id, old);
    assert_eq!(old_profile.firm.name, old_name);
    assert_eq!(old_profile.firm.status, "retired");
    assert_eq!(old_profile.firm.public_prints, 1);
    let ledger = world.compute_rivalry_ledger(&alice, &old);
    assert_eq!(ledger.rival_id, old);
    let public = world
        .agent_public_profile(&old, T0 + 6_000)
        .expect("archived public agent profile");
    assert_eq!(public.status, "retired");
    assert!(public.is_former);
    let directory = world.agent_directory(&AgentDirectoryQuery {
        query: None,
        archetype: None,
        status: Some("retired".to_string()),
        limit: 100,
        cursor: None,
    });
    assert!(directory.items.iter().any(|item| item.id == old));

    // Rival assignment reassigns to a distinct active agent.
    let after = world.ensure_rivals_for_profile(&alice, T0 + 7_000);
    assert!(!after.is_empty());
    assert!(after.iter().all(|assignment| assignment.firm_id != old));
    for assignment in &after {
        assert!(
            world
                .bots
                .bots
                .get(&assignment.firm_id)
                .is_some_and(engine::sim::bots::BotFirm::is_active)
        );
    }
    assert_conserved(&mut world, "retired rival");
}

#[test]
fn retire_releases_obligations_and_inactive_agents_cannot_act_anywhere() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let bot = first_active_generated(&world, "firm_");
    let firm_id = bot.id.clone();
    let actor = bot.actor_id.clone();
    let sku = bot
        .focus_skus
        .iter()
        .find(|sku| world.is_sku_tradable(sku))
        .cloned()
        .unwrap_or_else(|| world.market.seeds.keys().next().cloned().expect("sku"));

    // Open a resting Market buy order with escrow.
    let order = world
        .place_order(
            &actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(1),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting order");
    assert!(order.order.remaining_qty > 0);
    // Open a Wanted ad with Vault escrow.
    let ad = world
        .create_actor_wanted_ad(
            &actor,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 1,
                partial_fill: false,
                duration_ms: None,
                title: "bot wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    assert_conserved(&mut world, "before retire obligations");

    assert!(world.retire_agent(&firm_id, T0 + 1_000));
    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == actor && order.status.is_open()),
        "all open Market orders cancelled"
    );
    assert_eq!(
        world.wanted.ads.get(&ad.id).map(|ad| ad.status),
        Some(engine::wanted::WantedStatus::Cancelled)
    );
    assert_eq!(
        world
            .wanted
            .ads
            .get(&ad.id)
            .map(|ad| ad.escrow_remaining_cents),
        Some(0)
    );
    assert_eq!(
        world.agent_financials(&actor).map(|fin| fin.escrowed_cents),
        Some(0),
        "no orphaned escrow remains"
    );
    assert_conserved(&mut world, "after retire obligations");

    // Every venue rejects the inactive actor with profile_retired.
    let order_err = world
        .place_order(
            &actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0 + 2_000,
        )
        .expect_err("market order rejected");
    assert!(
        matches!(order_err, WorldError::ProfileRetired),
        "{order_err:?}"
    );

    let wanted_err = world
        .create_actor_wanted_ad(
            &actor,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 1,
                partial_fill: false,
                duration_ms: None,
                title: "blocked".to_string(),
            },
            T0 + 2_000,
        )
        .expect_err("wanted rejected");
    assert!(
        matches!(wanted_err, WorldError::ProfileRetired),
        "{wanted_err:?}"
    );

    let exchange_err = world
        .create_actor_exchange_offer(
            &actor,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                ..ExchangeOfferRequest::default()
            },
            T0 + 2_000,
        )
        .expect_err("exchange rejected");
    assert!(
        matches!(exchange_err, WorldError::ProfileRetired),
        "{exchange_err:?}"
    );

    let prediction_err = world
        .execute_prediction_trade(
            &actor,
            &PredictionTradeRequest {
                market_id: "missing".to_string(),
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(100),
                ..PredictionTradeRequest::default()
            },
            T0 + 2_000,
        )
        .expect_err("prediction rejected");
    assert!(
        matches!(prediction_err, WorldError::ProfileRetired),
        "{prediction_err:?}"
    );

    let checkout_err = world
        .execute_checkout(
            &actor,
            &CheckoutRequest {
                items: vec![CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(sku.clone()),
                    qty: Some(1),
                    expected_unit_price_cents: None,
                }],
                expected_total_cents: None,
                accept_changed: true,
            },
            T0 + 2_000,
        )
        .expect_err("checkout rejected");
    assert!(
        matches!(checkout_err, WorldError::ProfileRetired),
        "{checkout_err:?}"
    );

    let credit_err = world
        .borrow_credit(
            &actor,
            &engine::credit::CreditBorrowRequest {
                principal_cents: 100,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0 + 2_000,
        )
        .expect_err("credit rejected");
    assert!(
        matches!(credit_err, WorldError::ProfileRetired),
        "{credit_err:?}"
    );

    let lot_err = world
        .place_lot_bid(&actor, "missing", 100, T0 + 2_000)
        .expect_err("lot bid rejected");
    assert!(matches!(lot_err, WorldError::ProfileRetired), "{lot_err:?}");

    let games_err = world
        .open_game_cases(
            &actor,
            "missing",
            &engine::games::OpenGameCasesRequest { qty: Some(1) },
            T0 + 2_000,
        )
        .expect_err("games rejected");
    assert!(
        matches!(games_err, WorldError::ProfileRetired),
        "{games_err:?}"
    );
}

#[test]
fn bankrupt_agent_archives_and_conserves_money_and_supply() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let bot = first_active_generated(&world, "firm_");
    let firm_id = bot.id.clone();
    let actor = bot.actor_id.clone();
    let sku = bot
        .focus_skus
        .iter()
        .find(|sku| world.is_sku_tradable(sku))
        .cloned()
        .unwrap_or_else(|| world.market.seeds.keys().next().cloned().expect("sku"));
    let _ = world
        .place_order(
            &actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku,
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting order");

    assert!(world.bankrupt_agent(&firm_id, T0 + 500));
    assert!(!world.bots.bots.contains_key(&firm_id));
    assert_eq!(
        world.former_agent(&firm_id).map(|former| former.status),
        Some(AgentStatus::Bankrupt)
    );
    assert!(world.firm_actor_is_inactive(&actor));
    assert_eq!(
        world
            .agent_public_profile(&firm_id, T0 + 600)
            .map(|profile| profile.status),
        Some("bankrupt".to_string())
    );
    assert!(world.leagues.bankrupt_firms.contains(&firm_id));
    assert!(
        world
            .world_events
            .obituaries
            .iter()
            .any(|obituary| obituary.firm_id == firm_id)
    );
    assert_conserved(&mut world, "bankrupt agent");
}

#[test]
fn split_off_transfers_tracked_capital_and_inventory() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let parent = first_active_generated(&world, "firm_");
    let parent_id = parent.id.clone();
    let parent_actor = parent.actor_id.clone();
    let (market_before, vault_before) = world.bot_balances_cents(&parent_actor);
    let parent_instances: Vec<String> = world
        .owned_instances(&parent_actor)
        .into_iter()
        .map(|instance| instance.id.clone())
        .collect();
    let parent_stacks: Vec<(String, u64)> = world
        .owned_stacks(&parent_actor)
        .into_iter()
        .map(|stack| (stack.id.clone(), stack.qty))
        .collect();
    let supply_before = money_supply(&world);
    let parent_external_before = world
        .bots
        .bots
        .get(&parent_id)
        .expect("parent")
        .external_inflow_cents;

    let child_id = world
        .split_off_agent(&parent_id, T0 + 2_000)
        .expect("split-off child");
    let child = world
        .bots
        .bots
        .get(&child_id)
        .expect("child active")
        .clone();
    assert!(child.is_active());
    assert_eq!(child.parent_firm_id.as_deref(), Some(parent_id.as_str()));
    assert_ne!(child.actor_id, parent_actor);
    assert!(world.venue_accounts.accounts.contains_key(&child.actor_id));
    assert!(child.id.starts_with("firm_"));
    assert!(!child.bio.is_empty());
    assert!(!child.strategy_traits.is_empty());
    assert!(child.home_categories.len() <= 2);

    let (market_after, vault_after) = world.bot_balances_cents(&parent_actor);
    let (child_market, child_vault) = world.bot_balances_cents(&child.actor_id);
    assert!(market_after < market_before || vault_after < vault_before);
    assert_eq!(
        market_after.saturating_add(child_market),
        market_before,
        "Market cash transfer conserved"
    );
    assert_eq!(
        vault_after.saturating_add(child_vault),
        vault_before,
        "Vault cash transfer conserved"
    );

    let child_instances = world.owned_instances(&child.actor_id).len();
    let child_stacks = world.owned_stacks(&child.actor_id).len();
    if !parent_instances.is_empty() {
        assert!(child_instances > 0, "some unique inventory transferred");
    }
    if !parent_stacks.is_empty() {
        assert!(child_stacks > 0, "some stack inventory transferred");
    }
    let child_external = child.external_inflow_cents;
    let parent_external_after = world
        .bots
        .bots
        .get(&parent_id)
        .expect("parent")
        .external_inflow_cents;
    assert!(child_external > 0);
    assert_eq!(
        parent_external_after.saturating_add(child_external),
        parent_external_before,
        "capital basis reallocated, not externally minted"
    );

    let supply_after = money_supply(&world);
    assert_eq!(supply_after.total_cents, supply_before.total_cents);
    assert_eq!(
        supply_after.external_net_inflow_cents,
        supply_before.external_net_inflow_cents
    );
    assert_conserved(&mut world, "split-off");
    let profile = world
        .agent_public_profile(&child_id, T0 + 2_500)
        .expect("child profile");
    assert_eq!(profile.status, "active");
}

#[test]
fn archive_cap_prunes_deterministically_and_snapshot_roundtrips() {
    let (mut world, catalog, content) = enabled_world(730, |config| {
        config.simulation.population.max_archived = 2;
    });
    let generated: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .collect();
    assert!(generated.len() >= 4);
    for (index, firm_id) in generated.iter().take(4).enumerate() {
        let now = T0 + i64::try_from(index).unwrap_or(0) * 1_000;
        assert!(world.retire_agent(firm_id, now));
    }
    assert_eq!(world.former_agent_count(), 2);
    let archived: Vec<String> = world.bots.former_agents.keys().cloned().collect();
    assert_eq!(
        archived,
        generated[2..4].to_vec(),
        "deterministic oldest-first archive pruning"
    );
    assert!(!world.bots.bots.contains_key(&generated[0]));
    assert!(!world.bots.bots.contains_key(&generated[1]));
    assert!(
        world.active_agent_count() > 0,
        "active generation data preserved"
    );

    // Snapshot roundtrip preserves archives, aliases and inactive resolution.
    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.former_agent_count(), 2);
    assert_eq!(decoded.bots.former_agents, world.bots.former_agents);
    for firm_id in &archived {
        let former = decoded.former_agent(firm_id).expect("former restored");
        assert_eq!(
            decoded.firm_actor_id(firm_id),
            Some(former.actor_id.clone())
        );
        assert!(decoded.firm_actor_is_inactive(&former.actor_id));
        let profile: AgentPublicProfileView = decoded
            .agent_public_profile(firm_id, T0 + 9_000)
            .expect("former profile after hydration");
        assert!(profile.is_former);
    }
    let mut unique = BTreeMap::new();
    for bot in decoded.bots.bots.values() {
        assert!(
            unique
                .insert(bot.id.clone(), bot.actor_id.clone())
                .is_none()
        );
    }
    for former in decoded.bots.former_agents.values() {
        assert!(
            unique
                .insert(former.id.clone(), former.actor_id.clone())
                .is_none()
        );
    }
    assert_conserved(&mut decoded, "snapshot archive");
}

fn active_generated_bots(world: &World) -> Vec<BotFirm> {
    let mut bots: Vec<BotFirm> = world
        .bots
        .bots
        .values()
        .filter(|bot| {
            bot.is_active()
                && bot.id.starts_with("firm_")
                && world.bot_balances_cents(&bot.actor_id).0 > 0
                && world.bot_balances_cents(&bot.actor_id).1 > 0
        })
        .cloned()
        .collect();
    bots.sort_by(|a, b| a.id.cmp(&b.id));
    bots
}

fn stackable_tradable_sku(world: &World) -> String {
    world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("stackable tradable sku")
}

#[test]
fn retire_settles_all_open_venue_obligations_and_conserves() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let bots = active_generated_bots(&world);
    assert!(bots.len() >= 2, "two funded generated bots");
    let bot_a = bots[0].clone();
    let bot_b = bots[1].clone();
    let firm_a = bot_a.id.clone();
    let actor_a = bot_a.actor_id.clone();
    let actor_b = bot_b.actor_id.clone();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;

    let stack_sku = stackable_tradable_sku(&world);
    // Ensure both actors own tradable stacks for lots/quiet/exchange/collateral.
    world
        .mint_stack(
            &actor_a,
            &stack_sku,
            10,
            1_000,
            "test_obligation",
            None,
            None,
        )
        .expect("mint A stack");
    world
        .mint_stack(&actor_b, &stack_sku, 4, 400, "test_obligation", None, None)
        .expect("mint B stack");
    let collateral_sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .max_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("high-value stackable tradable sku");
    world
        .mint_stack(
            &actor_a,
            &collateral_sku,
            5,
            5_000,
            "test_collateral",
            None,
            None,
        )
        .expect("mint collateral");

    // Market: limit order, iceberg and ladder all resting below market.
    world
        .place_order(
            &actor_a,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                price_cents: Some(1),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("limit order");
    world
        .place_order(
            &actor_a,
            &OrderRequest {
                kind: "iceberg".to_string(),
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                price_cents: Some(1),
                qty: 2,
                tip_qty: Some(1),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("iceberg order");
    world
        .create_ladder(
            &actor_a,
            &LadderRequest {
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                total_qty: 2,
                start_price_cents: Some(1),
                end_price_cents: Some(2),
                steps: 2,
                distribution: "equal".to_string(),
                ..LadderRequest::default()
            },
            T0,
        )
        .expect("buy ladder");

    // Wanted ad with Vault escrow.
    let ad = world
        .create_actor_wanted_ad(
            &actor_a,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 5,
                partial_fill: false,
                duration_ms: None,
                title: "bot wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");

    // Lots: owned live bundle lot + bid on a foreign live auction.
    let owned_lot = world
        .create_bundle_lot(
            &actor_a,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                price_cents: 500,
                duration_days: 1,
                title: "bot bundle".to_string(),
                description: String::new(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("owned bundle lot");
    let auction_duration = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or(21_600_000);
    let foreign_lot = world
        .create_auction_lot(
            &actor_b,
            &CreateAuctionRequest {
                title: "foreign auction".to_string(),
                description: "auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 100,
                duration_ms: auction_duration,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("foreign auction lot");
    world
        .place_lot_bid(&actor_a, &foreign_lot.id, 100, T0)
        .expect("foreign lot bid");

    // Quiet Desk: countered deal with locked Vault escrow.
    let _ = world.quiet_indications(&actor_a).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (quiet_sku, _) = holdings
        .iter()
        .find(|(sku, qty)| **qty >= 1 && sku.ends_with("_stack"))
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("quiet counterparty stack");
    let receive_fvm = world.venue_unit_fvm_cents(&quiet_sku, None);
    let receive_value =
        engine::valuation::mul_div_sat(receive_fvm, cp.archetype.default_receive_pct_bps(), 10_000);
    let required =
        engine::valuation::mul_div_sat(receive_value, 10_000 + cp.archetype.margin_bps(), 10_000);
    let low_topup = required * 80 / 100;
    let quiet_deal = world
        .create_quiet_deal(
            &actor_a,
            &QuietDealRequest {
                counterparty_id: Some(cp.id.clone()),
                receive_stacks: vec![StackLine {
                    sku: quiet_sku,
                    qty: 1,
                }],
                profile_topup_cents: low_topup,
                ..QuietDealRequest::default()
            },
            T0,
        )
        .expect("quiet deal");
    assert_eq!(quiet_deal.status, QuietDealStatus::Countered);
    assert!(quiet_deal.escrow.is_some());

    // Exchange: pending actor offer to a manual local profile.
    let exchange_offer = world
        .create_actor_exchange_offer(
            &actor_a,
            &ExchangeOfferRequest {
                partner_id: format!("profile_{alice}"),
                give_stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                partner_topup_cents: 100,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("pending exchange offer");
    assert_eq!(
        exchange_offer.status,
        engine::exchange::OfferStatus::Pending
    );

    // Credit loan + pledged collateral.
    let borrow = world
        .borrow_credit(
            &actor_a,
            &CreditBorrowRequest {
                principal_cents: 500,
                stacks: vec![StackLine {
                    sku: collateral_sku,
                    qty: 5,
                }],
                ..CreditBorrowRequest::default()
            },
            T0,
        )
        .expect("credit borrow");
    assert!(borrow.principal_cents > 0);
    assert_conserved(&mut world, "before retire all obligations");

    assert!(world.retire_agent(&firm_a, T0 + 1_000));

    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == actor_a && order.status.is_open()),
        "all market orders/icebergs cancelled"
    );
    assert!(
        !world
            .market
            .icebergs
            .values()
            .any(|group| group.owner_id == actor_a && group.status == IcebergStatus::Open),
        "all iceberg groups closed"
    );
    assert!(
        world
            .market
            .ladders
            .values()
            .filter(|ladder| ladder.owner_id == actor_a)
            .all(|ladder| ladder.cancelled),
        "all ladders cancelled"
    );
    assert_eq!(
        world.wanted.ads.get(&ad.id).map(|ad| ad.status),
        Some(WantedStatus::Cancelled)
    );
    assert_eq!(
        world
            .wanted
            .ads
            .get(&ad.id)
            .map(|ad| ad.escrow_remaining_cents),
        Some(0)
    );
    assert_eq!(
        world.lots.lots.get(&owned_lot.id).map(|lot| lot.status),
        Some(LotStatus::Cancelled)
    );
    let foreign = world
        .lots
        .lots
        .get(&foreign_lot.id)
        .expect("foreign lot stays live");
    assert_eq!(foreign.status, LotStatus::Live);
    assert!(foreign.highest_bid_id.is_none());
    assert!(
        foreign
            .bids
            .iter()
            .all(|bid| bid.bidder_id != actor_a || bid.status != LotBidStatus::Active)
    );
    let quiet_now = world.quiet.deals.get(&quiet_deal.id).expect("quiet deal");
    assert!(!quiet_now.status.is_open());
    assert!(quiet_now.escrow.is_none());
    let exchange_now = world
        .exchange
        .offers
        .get(&exchange_offer.id)
        .expect("exchange offer retained");
    assert_eq!(
        exchange_now.status,
        engine::exchange::OfferStatus::Cancelled
    );
    let credit_summary = world.credit_summary(&actor_a);
    assert!(credit_summary.loan.is_none(), "loan closed");
    assert_eq!(world.credit_account_collateral_values(&actor_a).0, 0);
    assert_eq!(
        world.agent_financials(&actor_a).map(|f| f.escrowed_cents),
        Some(0)
    );
    assert_conserved(&mut world, "after retire all obligations");
}

#[test]
fn inactive_actors_rejected_by_every_venue_entry_point() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let bot = first_active_generated(&world, "firm_");
    let firm_id = bot.id.clone();
    let actor = bot.actor_id.clone();
    assert!(world.retire_agent(&firm_id, T0 + 500));

    let expect_retired = |label: &str, result: Result<(), WorldError>| {
        assert!(
            matches!(result, Err(WorldError::ProfileRetired)),
            "{label}: expected ProfileRetired, got {result:?}"
        );
    };

    // Market orders/ladders/baskets/cancels.
    let order_req = OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: stackable_tradable_sku(&world),
        price_cents: Some(1),
        qty: 1,
        ..OrderRequest::default()
    };
    expect_retired(
        "place_order",
        world.place_order(&actor, &order_req, T0).map(|_| ()),
    );
    expect_retired(
        "cancel_order",
        world.cancel_order(&actor, "x", T0).map(|_| ()),
    );
    let ladder_req = LadderRequest {
        side: "buy".to_string(),
        sku: stackable_tradable_sku(&world),
        total_qty: 2,
        start_price_cents: Some(1),
        end_price_cents: Some(2),
        steps: 2,
        distribution: "equal".to_string(),
        ..LadderRequest::default()
    };
    expect_retired(
        "create_ladder",
        world.create_ladder(&actor, &ladder_req, T0).map(|_| ()),
    );
    expect_retired(
        "cancel_ladder",
        world.cancel_ladder(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "execute_basket",
        world
            .execute_basket(&actor, &BasketRequest::default(), T0)
            .map(|_| ()),
    );

    // Exchange/OTC/Quiet all lifecycle and create entry points.
    let exchange_req = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        ..ExchangeOfferRequest::default()
    };
    expect_retired(
        "create_actor_exchange_offer",
        world
            .create_actor_exchange_offer(&actor, &exchange_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_incoming_exchange_offer",
        world
            .create_incoming_exchange_offer(&actor, &exchange_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "accept_exchange_offer",
        world.accept_exchange_offer(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "decline_exchange_offer",
        world.decline_exchange_offer(&actor, "x", None).map(|_| ()),
    );
    expect_retired(
        "cancel_exchange_offer",
        world.cancel_exchange_offer(&actor, "x").map(|_| ()),
    );
    expect_retired(
        "counter_exchange_offer",
        world
            .counter_exchange_offer(&actor, "x", &exchange_req, T0)
            .map(|_| ()),
    );
    let otc = OtcQuoteRequest {
        desk: "liquidity".to_string(),
        side: "buy".to_string(),
        sku: stackable_tradable_sku(&world),
        qty: 1,
        unit_price_cents: None,
    };
    expect_retired(
        "execute_otc",
        world.execute_otc(&actor, &otc, T0).map(|_| ()),
    );
    let quiet_req = QuietDealRequest::default();
    expect_retired(
        "create_quiet_deal",
        world.create_quiet_deal(&actor, &quiet_req, T0).map(|_| ()),
    );
    expect_retired(
        "execute_quiet_indication",
        world
            .execute_quiet_indication(&actor, &QuietIndicationRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_incoming_quiet_offer",
        world
            .create_incoming_quiet_offer(&actor, &quiet_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "decline_quiet_deal",
        world.decline_quiet_deal(&actor, "x", None, T0).map(|_| ()),
    );
    expect_retired(
        "counter_quiet_deal",
        world
            .counter_quiet_deal(&actor, "x", &quiet_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "accept_quiet_deal",
        world.accept_quiet_deal(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "cancel_quiet_deal",
        world.cancel_quiet_deal(&actor, "x", T0).map(|_| ()),
    );

    // Wanted.
    let wanted_req = WantedAdRequest {
        criteria: WantedCriteria {
            sku: Some(stackable_tradable_sku(&world)),
            ..WantedCriteria::default()
        },
        quantity: 1,
        price_per_unit_cents: 1,
        ..WantedAdRequest::default()
    };
    expect_retired(
        "create_actor_wanted_ad",
        world
            .create_actor_wanted_ad(&actor, &wanted_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "cancel_wanted_ad",
        world.cancel_wanted_ad(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "fulfill_wanted_ad_as",
        world
            .fulfill_wanted_ad_as(&actor, "x", &WantedFulfillRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "bot_fulfill_wanted_ad",
        world.bot_fulfill_wanted_ad("x", &actor, T0).map(|_| ()),
    );

    // Lots.
    expect_retired(
        "create_bundle_lot",
        world
            .create_bundle_lot(&actor, &CreateBundleRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_auction_lot",
        world
            .create_auction_lot(&actor, &CreateAuctionRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_liquidation_lot",
        world
            .create_liquidation_lot(&actor, &CreateLiquidationRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "place_lot_bid",
        world.place_lot_bid(&actor, "x", 1, T0).map(|_| ()),
    );
    expect_retired(
        "buy_lot_now",
        world.buy_lot_now(&actor, "x", T0).map(|_| ()),
    );
    expect_retired("cancel_lot", world.cancel_lot(&actor, "x", T0).map(|_| ()));

    // Predictions, games, vault/shop/OTC/shop trade, credit, actions.
    expect_retired(
        "execute_prediction_trade",
        world
            .execute_prediction_trade(
                &actor,
                &PredictionTradeRequest {
                    market_id: "x".to_string(),
                    side: "yes".to_string(),
                    action: "buy".to_string(),
                    amount_cents: Some(1),
                    ..PredictionTradeRequest::default()
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "open_game_cases",
        world
            .open_game_cases(&actor, "x", &OpenGameCasesRequest { qty: Some(1) }, T0)
            .map(|_| ()),
    );
    expect_retired(
        "battle_quote",
        world
            .battle_quote(
                &actor,
                &BattleRequest {
                    case_ids: vec![],
                    opponents: 1,
                    mode: BattleMode::default(),
                },
            )
            .map(|_| ()),
    );
    expect_retired(
        "execute_case_battle",
        world
            .execute_case_battle(
                &actor,
                &BattleRequest {
                    case_ids: vec![],
                    opponents: 1,
                    mode: BattleMode::default(),
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "execute_upgrade",
        world
            .execute_upgrade(&actor, &UpgradeRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "execute_checkout",
        world
            .execute_checkout(
                &actor,
                &CheckoutRequest {
                    items: vec![],
                    expected_total_cents: None,
                    accept_changed: false,
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "execute_buyback",
        world
            .execute_buyback(&actor, &BuybackRequest { items: vec![] }, T0)
            .map(|_| ()),
    );
    expect_retired(
        "execute_shop_trade",
        world
            .execute_shop_trade(&actor, &ShopTradeRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "borrow_credit",
        world
            .borrow_credit(
                &actor,
                &CreditBorrowRequest {
                    principal_cents: 100,
                    ..CreditBorrowRequest::default()
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "repay_credit",
        world
            .repay_credit(&actor, &CreditRepayRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "add_credit_collateral",
        world
            .add_credit_collateral(&actor, &CreditCollateralRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "remove_credit_collateral",
        world
            .remove_credit_collateral(&actor, &CreditCollateralRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "execute_trade_up",
        world
            .execute_trade_up(
                &actor,
                &TradeUpRequest {
                    instance_ids: vec![],
                },
                T0,
            )
            .map(|_| ()),
    );
    let armory_err =
        engine::progression::armory::redeem_armory_offer(&mut world, &actor, "missing", T0)
            .expect_err("armory rejected");
    assert!(matches!(armory_err, WorldError::ProfileRetired));
    let challenge_err = world
        .offer_rival_challenge(&alice, &firm_id, "rival_newsroom_sprint", T0)
        .expect_err("inactive rival challenge rejected");
    assert!(matches!(challenge_err, WorldError::RivalNotFound(_)));
    assert_eq!(
        world
            .execute_checkout(
                &actor,
                &CheckoutRequest {
                    items: vec![],
                    expected_total_cents: None,
                    accept_changed: false,
                },
                T0
            )
            .expect_err("checkout rejected"),
        WorldError::ProfileRetired
    );
}

#[test]
fn bankrupt_rival_is_reassigned_immediately_and_old_refs_resolve() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let before = world.ensure_rivals_for_profile(&alice, T0);
    assert!(!before.is_empty());
    let old = before[0].firm_id.clone();
    let old_actor = world
        .bots
        .bots
        .get(&old)
        .expect("active rival")
        .actor_id
        .clone();
    let before_count = before.len();
    assert!(world.bankrupt_agent(&old, T0 + 1_000));
    assert!(!world.bots.bots.contains_key(&old));
    assert_eq!(
        world.former_agent(&old).map(|former| former.status),
        Some(AgentStatus::Bankrupt)
    );
    let after = world
        .leagues
        .rival_assignments
        .get(&alice)
        .cloned()
        .expect("assignments present immediately after bankruptcy");
    assert_eq!(
        after.len(),
        before_count,
        "bankrupt rival slot is immediately replaced"
    );
    assert!(after.iter().all(|assignment| assignment.firm_id != old));
    for assignment in &after {
        assert!(
            world
                .bots
                .bots
                .get(&assignment.firm_id)
                .is_some_and(BotFirm::is_active),
            "replacement rival is active"
        );
    }
    let old_profile = world
        .rival_profile_view(&old, T0 + 2_000)
        .expect("old bankrupt rival ref resolves via archive");
    assert_eq!(old_profile.firm.status, "bankrupt");
    assert_eq!(world.firm_actor_id(&old), Some(old_actor.clone()));
    assert!(world.firm_actor_is_inactive(&old_actor));
}

#[test]
fn archive_prune_keeps_frozen_guard_sweeps_accounts_and_bounds_state() {
    let (mut world, catalog, content) = enabled_world(730, |config| {
        config.simulation.population.max_archived = 2;
    });
    let generated: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .collect();
    assert!(generated.len() >= 8, "generated population for prune test");
    let founder = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && !bot.id.starts_with("firm_"))
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .expect("content founder");
    let mut retired_actors = Vec::new();
    for (index, firm_id) in generated.iter().take(4).enumerate() {
        let actor = world
            .bots
            .bots
            .get(firm_id)
            .expect("active generated")
            .actor_id
            .clone();
        let before_house = world.venue_balance(
            engine::vault::HOUSE_TREASURY_ACTOR,
            domain::enums::Wallet::Market,
        );
        assert!(world.retire_agent(firm_id, T0 + i64::try_from(index).unwrap_or(0) * 1_000));
        assert!(
            world.venue_balance(
                engine::vault::HOUSE_TREASURY_ACTOR,
                domain::enums::Wallet::Market
            ) >= before_house
        );
        retired_actors.push((firm_id.clone(), actor));
    }
    // Retire a content founder too so it is pruned and cannot fall back Active.
    assert!(world.retire_agent(&founder.0, T0 + 10_000));
    retired_actors.push(founder.clone());
    // Bankruptcy ids must also stay bounded (no forever-growing set).
    for (index, firm_id) in generated.iter().skip(4).take(4).enumerate() {
        let actor = world
            .bots
            .bots
            .get(firm_id)
            .expect("active generated")
            .actor_id
            .clone();
        assert!(world.bankrupt_agent(
            firm_id,
            T0 + 20_000 + i64::try_from(index).unwrap_or(0) * 1_000
        ));
        retired_actors.push((firm_id.clone(), actor));
    }
    assert_eq!(world.former_agent_count(), 2);
    assert!(
        world.bots.frozen_agents.len()
            <= engine::sim::bots::frozen_agent_cap(
                usize::try_from(world.rules.simulation.population.max_archived)
                    .unwrap_or(usize::MAX)
            ),
        "frozen markers bounded"
    );
    assert!(
        world.leagues.bankrupt_firms.len()
            <= usize::try_from(world.rules.simulation.population.max_archived).unwrap_or(0),
        "bankrupt_firms bounded/pruned with archive"
    );
    for (firm_id, actor) in &retired_actors {
        assert_ne!(
            world.firm_status(firm_id),
            Some(AgentStatus::Active),
            "pruned/frozen {firm_id} never Active"
        );
        assert!(!world.firm_is_active(firm_id));
        assert!(world.firm_actor_is_inactive(actor));
        assert!(world.firm_actor_is_inactive(&format!("firm_{firm_id}")));
        assert!(matches!(
            world.ensure_actor_can_act(actor),
            Err(WorldError::ProfileRetired)
        ));
        let err = world
            .place_order(
                actor,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: stackable_tradable_sku(&world),
                    price_cents: Some(1),
                    qty: 1,
                    ..OrderRequest::default()
                },
                T0 + 50_000,
            )
            .expect_err("frozen actor cannot trade after prune");
        assert!(matches!(err, WorldError::ProfileRetired));
    }
    // Pruned generated actors have swept venue accounts/inventory.
    let pruned_generated = &retired_actors[0];
    assert!(
        !world
            .venue_accounts
            .accounts
            .contains_key(&pruned_generated.1)
    );
    assert!(world.owned_instances(&pruned_generated.1).is_empty());
    assert!(world.owned_stacks(&pruned_generated.1).is_empty());
    assert_eq!(
        world.firm_status(&pruned_generated.0),
        Some(AgentStatus::Retired)
    );
    assert!(matches!(
        world.decline_quiet_deal(&pruned_generated.1, "x", None, T0 + 60_000),
        Err(WorldError::ProfileRetired)
    ));
    assert_eq!(
        world.firm_status(&founder.0),
        Some(AgentStatus::Retired),
        "pruned founder frozen status never falls back to content Active"
    );
    assert_conserved(&mut world, "pruned archive sweep");

    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    for (firm_id, actor) in &retired_actors {
        assert_ne!(decoded.firm_status(firm_id), Some(AgentStatus::Active));
        assert!(decoded.firm_actor_is_inactive(actor));
        assert!(matches!(
            decoded.ensure_actor_can_act(actor),
            Err(WorldError::ProfileRetired)
        ));
    }
    assert_conserved(&mut decoded, "pruned snapshot");
}

#[test]
fn agent_directory_single_pass_aggregates_1k_agents_and_bounded_tape() {
    let (mut world, _catalog, _content) = configured_world(730, |config| {
        config.simulation.population.enabled = true;
    });
    assert_eq!(world.active_agent_count(), 1_000);
    let actors: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .take(10)
        .map(|bot| bot.actor_id.clone())
        .collect();
    assert_eq!(actors.len(), 10);
    for index in 0..500_u64 {
        let actor = &actors[usize::try_from(index % 10).unwrap_or(0)];
        let _ = world.record_tape_print(tape_print(
            actor,
            "vault_retail",
            1_000 + i64::try_from(index).unwrap_or(0),
        ));
    }
    let target_actor = actors[0].clone();
    let target_firm = world
        .bots
        .bots
        .values()
        .find(|bot| bot.actor_id == target_actor)
        .expect("target firm")
        .id
        .clone();
    let started = Instant::now();
    let page = world.agent_directory(&AgentDirectoryQuery {
        query: None,
        archetype: None,
        status: Some("active".to_string()),
        limit: 5,
        cursor: None,
    });
    let elapsed = started.elapsed();
    eprintln!("agent_directory 1k agents / 500 tape: {elapsed:?}");
    assert_eq!(page.total, 1_000);
    assert_eq!(page.items.len(), 5);
    assert!(page.next_cursor.is_some());
    assert!(
        elapsed < Duration::from_secs(5),
        "directory should stay bounded at 1k agents: {elapsed:?}"
    );
    let filtered = world.agent_directory(&AgentDirectoryQuery {
        query: Some(target_firm.clone()),
        archetype: None,
        status: None,
        limit: 10,
        cursor: None,
    });
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items[0].id, target_firm);
    assert_eq!(filtered.items[0].public_stats.prints, 50);
    assert_eq!(filtered.items[0].recent_prints.len(), 8);
    assert_eq!(filtered.items[0].recent_prints[0].role, "buyer");
}

#[test]
fn replenish_builds_focus_pool_once_per_batch_and_respects_max_births() {
    let (mut world, _catalog, _content) = enabled_world(730, |config| {
        config.simulation.population.max_births_per_tick = 2;
    });
    let generated: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .collect();
    assert!(generated.len() >= 2);
    assert!(world.retire_agent(&generated[0], T0));
    assert!(world.retire_agent(&generated[1], T0));
    let tick_ms = world.rules.tick_ms.max(1);
    let due_tick = u64::try_from(T0.div_euclid(tick_ms))
        .unwrap_or(0)
        .saturating_add(world.rules.simulation.population.replenish_delay_ticks);
    let due_ms = i64::try_from(due_tick).unwrap_or(0).saturating_mul(tick_ms);
    let serial_before = world.bots.next_agent_serial;
    let started = Instant::now();
    let births = world.replenish_population(due_ms);
    let elapsed = started.elapsed();
    eprintln!("replenish batch (2 births): {elapsed:?}");
    assert_eq!(births, 2, "both deferred slots replenished in one batch");
    assert!(world.bots.next_agent_serial >= serial_before + 2);
    assert!(elapsed < Duration::from_secs(5));
    assert_conserved(&mut world, "replenish batch");
}
