//! Task T29: bounded conserved agent lifecycle, archives/tombstones,
//! replenishment, alias indexes and inactive-actor guards.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::GameConfig;
use domain::enums::{Difficulty, Venue};
use engine::WorldError;
use engine::economy::money_supply;
use engine::exchange::ExchangeOfferRequest;
use engine::market::requests::OrderRequest;
use engine::predictions::PredictionTradeRequest;
use engine::sim::bots::{AgentDirectoryQuery, AgentPublicProfileView, AgentStatus};
use engine::tape::TapePrintInput;
use engine::vault::{CheckoutLineRequest, CheckoutRequest};
use engine::wanted::{WantedAdRequest, WantedCriteria};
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
