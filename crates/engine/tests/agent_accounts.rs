//! Task T27: isolated per-firm accounts, canonical actor resolution and
//! legacy venue actor separation.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{Difficulty, Venue};
use engine::economy::money_supply;
use engine::exchange::{PartnerModel, list_partners, resolve_partner};
use engine::market::requests::OrderRequest;
use engine::tape::TapePrintInput;
use engine::valuation::mul_div_sat;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const LEGACY_VENUE_BOTS: [&str; 4] = ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"];

fn curated_world() -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    (world, catalog, content)
}

fn full_catalog_small_world() -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::repository_data_dir());
    content.config.simulation.population.enabled = false;
    for counts in content.config.bots.counts.values_mut() {
        for count in counts.values_mut() {
            *count = 1;
        }
    }
    let config = content.config.clone();
    let mut world = engine::world::initialize_new_world(&catalog, &content, &config, 730, T0)
        .expect("full catalog world");
    world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    (world, catalog, content)
}

fn assert_fresh_seed_isolated(world: &mut World, label: &str) {
    let before = money_supply(world);
    let minted_before = world.economy.minted_entrant_capital_cents;
    let basis_before = world.economy.minted_entrant_inventory_basis_cents;
    world.ensure_bots_initialized(T0);
    let after = money_supply(world);
    assert!(
        after.total_cents > before.total_cents,
        "{label}: seeding firms adds tracked external capital"
    );
    assert!(!world.bots.bots.is_empty(), "{label}: seeded firms");
    assert_eq!(
        after.conservation_residual_cents, 0,
        "{label}: cash conservation residual"
    );
    assert_eq!(
        after.total_cents, after.external_net_inflow_cents,
        "{label}: money supply equals tracked external inflow"
    );

    let mut actor_to_firm = BTreeMap::new();
    let mut stack_ids = BTreeSet::new();
    let mut instance_ids = BTreeSet::new();
    let mut total_capital = 0i64;
    let mut total_inventory_basis = 0i64;
    let difficulty = world.bots.difficulty.clone();
    for bot in world.bots.bots.values() {
        assert!(bot.is_active(), "{label}: firm {} seeded active", bot.id);
        assert!(
            !bot.actor_id.trim().is_empty(),
            "{label}: firm {} actor_id must be non-empty",
            bot.id
        );
        let expected_actor = if bot.archetype == "analyst" || bot.is_analyst {
            format!("bot_analyst_{}", bot.id)
        } else {
            format!("bot_{}", bot.id)
        };
        assert_eq!(
            bot.actor_id, expected_actor,
            "{label}: firm {} must use canonical actor",
            bot.id
        );
        assert!(
            !LEGACY_VENUE_BOTS.contains(&bot.actor_id.as_str()),
            "{label}: firm {} must not reuse legacy venue actor {}",
            bot.id,
            bot.actor_id
        );
        assert!(
            actor_to_firm
                .insert(bot.actor_id.clone(), bot.id.clone())
                .is_none(),
            "{label}: duplicate actor {} shared by two firms",
            bot.actor_id
        );
        assert!(
            world.venue_accounts.accounts.contains_key(&bot.actor_id),
            "{label}: firm {} has explicit venue account",
            bot.id
        );
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(
            market >= 0 && vault >= 0,
            "{label}: firm {} non-negative wallets",
            bot.id
        );
        assert!(
            market.saturating_add(vault) > 0,
            "{label}: firm {} funded with cash",
            bot.id
        );
        assert_eq!(
            world.actor_cash(&bot.actor_id),
            market,
            "{label}: market actor cash mirror synced for {}",
            bot.actor_id
        );

        let tier = world
            .rules
            .bots
            .capital_tiers
            .iter()
            .find(|tier| tier.tier == bot.capital_tier)
            .expect("tier config");
        let multiplier = tier
            .difficulty_multiplier_micro
            .get(&difficulty)
            .copied()
            .map_or(1_000_000, |value| i64::try_from(value).unwrap_or(1_000_000));
        let lower = mul_div_sat(tier.min_cents.max(1), multiplier, 1_000_000).max(1);
        let upper = mul_div_sat(tier.max_cents.max(1), multiplier, 1_000_000).max(lower);
        assert!(
            (lower..=upper).contains(&bot.initial_capital_cents),
            "{label}: firm {} capital {} outside tier {} bounds [{lower}, {upper}]",
            bot.id,
            bot.initial_capital_cents,
            bot.capital_tier
        );
        assert_eq!(
            bot.external_inflow_cents, bot.initial_capital_cents,
            "{label}: firm {} capital funded from tracked external ledger",
            bot.id
        );
        let financials = world
            .agent_financials(&bot.actor_id)
            .expect("firm financials");
        assert_eq!(
            financials.net_worth_cents,
            bot.initial_capital_cents
                .saturating_add(financials.realized_pnl_cents)
                .saturating_add(financials.unrealized_pnl_cents),
            "{label}: firm {} PnL identity",
            bot.id
        );
        total_capital = total_capital.saturating_add(bot.initial_capital_cents);

        for stack in world.owned_stacks(&bot.actor_id) {
            assert_eq!(stack.owner_id, bot.actor_id);
            assert!(
                stack_ids.insert(stack.id.clone()),
                "{label}: stack {} owned by two firms",
                stack.id
            );
            total_inventory_basis =
                total_inventory_basis.saturating_add(stack.cost_basis_total_cents.max(0));
        }
        for instance in world.owned_instances(&bot.actor_id) {
            assert_eq!(instance.owner_id, bot.actor_id);
            assert!(
                instance_ids.insert(instance.id.clone()),
                "{label}: instance {} owned by two firms",
                instance.id
            );
            total_inventory_basis =
                total_inventory_basis.saturating_add(instance.cost_basis_cents.max(0));
        }
    }

    let minted_delta = after
        .minted_entrant_capital_cents
        .saturating_sub(minted_before);
    assert_eq!(
        minted_delta, total_capital,
        "{label}: sum of firm capital must equal tracked entrant funding"
    );
    let basis_delta = after
        .minted_entrant_inventory_basis_cents
        .saturating_sub(basis_before);
    assert_eq!(
        basis_delta, total_inventory_basis,
        "{label}: sum of firm inventory basis must equal tracked in-kind funding"
    );

    // Legacy generic seed actors stay separate venue participants.
    for legacy in LEGACY_VENUE_BOTS {
        assert!(
            world.venue_accounts.accounts.contains_key(legacy),
            "{label}: legacy actor {legacy} remains a standalone venue account"
        );
        assert!(
            !actor_to_firm.contains_key(legacy),
            "{label}: no firm may own legacy actor {legacy}"
        );
        let (market, vault) = world.bot_balances_cents(legacy);
        assert!(
            market.saturating_add(vault) > 0,
            "{label}: legacy actor {legacy} keeps its own funded books"
        );
    }
}

#[test]
fn curated_fresh_seed_isolates_every_firm_actor_account_and_capital() {
    let (mut world, _catalog, _content) = curated_world();
    assert_fresh_seed_isolated(&mut world, "curated");
}

#[test]
fn full_catalog_small_seed_isolates_every_firm_actor_account_and_capital() {
    let (mut world, _catalog, _content) = full_catalog_small_world();
    assert_fresh_seed_isolated(&mut world, "full-catalog-small");
}

#[test]
fn formerly_shared_flipper_firm_uses_own_actor_and_public_tape() {
    let (mut world, _catalog, _content) = curated_world();
    world.ensure_bots_initialized(T0);
    let alice = world
        .profiles
        .first()
        .map(|profile| profile.id.clone())
        .expect("alice");
    let firm_id = "daybreak_flips";
    let firm = world
        .bots
        .bots
        .get(firm_id)
        .expect("daybreak firm seeded on standard difficulty")
        .clone();
    assert_eq!(firm.actor_id, "bot_daybreak_flips");
    assert_ne!(firm.actor_id, "bot_flipper");
    let legacy_actor = "bot_flipper";
    let sku = firm
        .focus_skus
        .first()
        .cloned()
        .unwrap_or_else(|| world.market.seeds.keys().next().cloned().expect("sku"));
    let print = |buyer: &str, price: i64| TapePrintInput {
        sku: sku.clone(),
        qty: 1,
        unit_price_cents: price,
        gross_cents: price,
        venue: Venue::Market,
        buyer_id: buyer.to_string(),
        seller_id: "vault_retail".to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    };
    let _ = world.record_tape_print(print(&alice, 5_000));
    let _ = world.record_tape_print(print(&firm.actor_id, 5_500));
    let _ = world.record_tape_print(print(legacy_actor, 99_999));

    let profile = world
        .rival_profile_view(firm_id, T0)
        .expect("rival profile");
    assert_eq!(profile.firm.public_prints, 1);
    assert_eq!(profile.firm.public_volume_cents, 5_500);
    assert_eq!(profile.recent_public_prints.len(), 1);
    assert!(
        profile
            .recent_public_prints
            .iter()
            .all(|entry| entry.buyer_id == firm.actor_id || entry.seller_id == firm.actor_id)
    );
    assert!(
        profile
            .recent_public_prints
            .iter()
            .all(|entry| entry.buyer_id != legacy_actor && entry.seller_id != legacy_actor)
    );

    let ledger = world.compute_rivalry_ledger(&alice, firm_id);
    assert!(ledger.shared_skus.contains(&sku));
    assert_eq!(ledger.profile_volume_cents, 5_000);
    assert_eq!(ledger.rival_volume_cents, 5_500);
}

#[test]
fn exchange_partners_resolve_named_firms_and_generic_legacy_bots_separately() {
    let (mut world, _catalog, _content) = curated_world();
    world.ensure_bots_initialized(T0);
    let alice = world
        .profiles
        .first()
        .map(|profile| profile.id.clone())
        .expect("alice");
    for (legacy, model) in [
        ("bot_collector", PartnerModel::Collector),
        ("bot_flipper", PartnerModel::Flipper),
        ("bot_whale", PartnerModel::Whale),
        ("bot_sniper", PartnerModel::Sniper),
    ] {
        let partner = resolve_partner(&world, legacy, Some(&alice)).expect("legacy partner");
        assert_eq!(partner.actor_id, legacy);
        assert_eq!(partner.model, model);
    }
    let firm = world
        .bots
        .bots
        .get("daybreak_flips")
        .expect("daybreak")
        .clone();
    let partner =
        resolve_partner(&world, &firm.actor_id, Some(&alice)).expect("named firm partner");
    assert_eq!(partner.actor_id, firm.actor_id);
    assert_eq!(partner.id, firm.actor_id);
    assert_eq!(partner.model, PartnerModel::Flipper);
    let by_firm_id =
        resolve_partner(&world, "daybreak_flips", Some(&alice)).expect("named firm id partner");
    assert_eq!(by_firm_id.actor_id, firm.actor_id);

    let partners = list_partners(&world, Some(&alice));
    let named = partners
        .iter()
        .find(|info| info.partner.actor_id == firm.actor_id)
        .expect("named firm listed as partner");
    assert_eq!(named.name, firm.name);
    assert!(partners.iter().any(|info| info.partner.id == "bot_flipper"));
    assert_eq!(
        partners
            .iter()
            .filter(|info| info.partner.actor_id == firm.actor_id)
            .count(),
        1
    );
}

#[test]
fn canonical_resolver_resolves_registry_and_safe_legacy_aliases() {
    let (mut world, _catalog, _content) = curated_world();
    // Before bot initialization, legacy firm-specific aliases still resolve;
    // generic venue actors never map to a firm.
    assert_eq!(
        world.firm_actor_id("daybreak_flips"),
        Some("bot_daybreak_flips".to_string())
    );
    let pre_aliases = world.firm_actor_aliases("daybreak_flips");
    assert!(pre_aliases.contains(&"daybreak_flips".to_string()));
    assert!(pre_aliases.contains(&"bot_daybreak_flips".to_string()));
    assert!(pre_aliases.contains(&"firm_daybreak_flips".to_string()));
    assert!(!pre_aliases.contains(&"bot_flipper".to_string()));

    world.ensure_bots_initialized(T0);
    let mut alias_owner: BTreeMap<String, String> = BTreeMap::new();
    for (firm_id, bot) in &world.bots.bots {
        assert_eq!(
            world.firm_actor_id(firm_id),
            Some(bot.actor_id.clone()),
            "resolver must return registry actor for {firm_id}"
        );
        let aliases = world.firm_actor_aliases(firm_id);
        assert!(!aliases.is_empty());
        assert!(aliases.contains(&bot.actor_id));
        let unique: BTreeSet<&String> = aliases.iter().collect();
        assert_eq!(
            unique.len(),
            aliases.len(),
            "duplicate aliases for {firm_id}"
        );
        for alias in &aliases {
            assert!(
                !LEGACY_VENUE_BOTS.contains(&alias.as_str()),
                "generic legacy actor {alias} must not map to firm {firm_id}"
            );
            if let Some(previous) = alias_owner.insert(alias.clone(), firm_id.clone()) {
                panic!("alias {alias} maps to both {previous} and {firm_id}");
            }
        }
    }
    let analyst = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_analyst)
        .expect("analyst firm");
    assert_eq!(analyst.actor_id, format!("bot_analyst_{}", analyst.id));
    assert!(
        world
            .firm_actor_aliases(&analyst.id)
            .contains(&analyst.actor_id)
    );
    let account = world.agent_account(&analyst.id).expect("agent account");
    assert_eq!(account.id, analyst.id);
    assert_eq!(account.actor_id, analyst.actor_id);
    assert_eq!(account.status, engine::sim::bots::AgentStatus::Active);
    assert_eq!(world.agent_accounts().len(), world.bots.bots.len());
}

#[test]
fn alias_resolution_never_maps_one_actor_to_two_firms() {
    let (mut world, _catalog, _content) = curated_world();
    world.ensure_bots_initialized(T0);
    let ids: Vec<String> = world.bots.bots.keys().cloned().collect();
    assert!(ids.len() >= 2);
    let first = &ids[0];
    let second = &ids[1];
    let first_actor = world.firm_actor_id(first).expect("first actor");
    world
        .bots
        .bots
        .get_mut(second)
        .expect("second firm")
        .actor_id = first_actor.clone();
    assert_eq!(world.firm_actor_id(first), Some(first_actor.clone()));
    assert_ne!(world.firm_actor_id(second), Some(first_actor.clone()));
    let first_aliases = world.firm_actor_aliases(first);
    let second_aliases = world.firm_actor_aliases(second);
    assert!(!second_aliases.contains(&first_actor));
    for alias in &first_aliases {
        assert!(
            !second_aliases.contains(alias),
            "alias {alias} resolved to two firms"
        );
    }
}

#[test]
fn inactive_firm_account_keeps_archive_id_but_cannot_trade() {
    let (mut world, _catalog, _content) = curated_world();
    world.ensure_bots_initialized(T0);
    let alice = world
        .profiles
        .first()
        .map(|profile| profile.id.clone())
        .expect("alice");
    let firm = world
        .bots
        .bots
        .get("daybreak_flips")
        .expect("daybreak")
        .clone();
    let actor = firm.actor_id.clone();
    let sku = firm
        .focus_skus
        .first()
        .cloned()
        .or_else(|| {
            world
                .owned_stacks(&actor)
                .first()
                .map(|stack| stack.sku.clone())
        })
        .unwrap_or_else(|| world.market.seeds.keys().next().cloned().expect("sku"));
    world
        .bots
        .bots
        .get_mut("daybreak_flips")
        .expect("daybreak")
        .status = "former".to_string();

    // Archive identity and history remain resolvable.
    assert_eq!(world.firm_actor_id("daybreak_flips"), Some(actor.clone()));
    assert!(world.firm_actor_aliases("daybreak_flips").contains(&actor));
    assert!(world.agent_financials(&actor).is_some());
    assert!(world.rival_profile_view("daybreak_flips", T0).is_some());

    // Inactive account cannot be an Exchange partner or place new orders.
    assert!(resolve_partner(&world, &actor, Some(&alice)).is_err());
    assert!(
        !list_partners(&world, Some(&alice))
            .iter()
            .any(|info| info.partner.actor_id == actor)
    );
    let err = world
        .place_order(
            &actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku,
                price_cents: Some(1),
                qty: 10,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect_err("inactive firm order must be rejected");
    assert!(matches!(err, engine::WorldError::ProfileRetired));
}

#[test]
fn legacy_shared_actor_snapshot_hydrates_without_remapping_generic_venues() {
    let (mut world, catalog, content) = curated_world();
    world.ensure_bots_initialized(T0);
    // Simulate an old shared-actor snapshot where the first flipper reused the
    // legacy generic venue actor. Hydration must stay panic-free and the
    // resolver must not map that generic venue actor to any firm.
    world
        .bots
        .bots
        .get_mut("daybreak_flips")
        .expect("daybreak")
        .actor_id = "bot_flipper".to_string();
    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("legacy decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("legacy hydrate");
    assert_eq!(
        decoded.firm_actor_id("daybreak_flips"),
        Some("bot_daybreak_flips".to_string())
    );
    assert!(
        !decoded
            .firm_actor_aliases("daybreak_flips")
            .contains(&"bot_flipper".to_string())
    );
    for firm_id in decoded.bots.bots.keys() {
        assert!(
            !decoded
                .firm_actor_aliases(firm_id)
                .contains(&"bot_flipper".to_string())
        );
    }
    assert!(decoded.venue_accounts.accounts.contains_key("bot_flipper"));
}

#[test]
fn snapshot_and_hydration_preserve_registry_accounts_and_indexes() {
    let (mut world, catalog, content) = curated_world();
    world.ensure_bots_initialized(T0);
    let before_bots = world.bots.bots.clone();
    let before_balances: BTreeMap<String, (i64, i64)> = before_bots
        .values()
        .map(|bot| {
            (
                bot.actor_id.clone(),
                world.bot_balances_cents(&bot.actor_id),
            )
        })
        .collect();
    let before_stacks: BTreeMap<String, Vec<String>> = before_bots
        .values()
        .map(|bot| {
            (
                bot.actor_id.clone(),
                world
                    .owned_stacks(&bot.actor_id)
                    .into_iter()
                    .map(|stack| stack.id.clone())
                    .collect(),
            )
        })
        .collect();
    let before_instances: BTreeMap<String, Vec<String>> = before_bots
        .values()
        .map(|bot| {
            (
                bot.actor_id.clone(),
                world
                    .owned_instances(&bot.actor_id)
                    .into_iter()
                    .map(|instance| instance.id.clone())
                    .collect(),
            )
        })
        .collect();
    let before_financials: BTreeMap<String, engine::economy::AgentFinancials> = before_bots
        .values()
        .map(|bot| {
            (
                bot.actor_id.clone(),
                world
                    .agent_financials(&bot.actor_id)
                    .expect("financials before"),
            )
        })
        .collect();

    let before_aliases: BTreeMap<String, Vec<String>> = before_bots
        .keys()
        .map(|firm_id| (firm_id.clone(), world.firm_actor_aliases(firm_id)))
        .collect();
    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");

    assert_eq!(decoded.bots.bots.len(), before_bots.len());
    for (firm_id, bot) in &before_bots {
        let restored = decoded.bots.bots.get(firm_id).expect("firm preserved");
        assert_eq!(restored.actor_id, bot.actor_id);
        assert_eq!(restored.status, bot.status);
        assert_eq!(decoded.firm_actor_id(firm_id), Some(bot.actor_id.clone()));
        assert_eq!(decoded.firm_actor_aliases(firm_id), before_aliases[firm_id]);
        assert_eq!(
            decoded.bot_balances_cents(&bot.actor_id),
            before_balances[&bot.actor_id]
        );
        let stacks: Vec<String> = decoded
            .owned_stacks(&bot.actor_id)
            .into_iter()
            .map(|stack| stack.id.clone())
            .collect();
        let instances: Vec<String> = decoded
            .owned_instances(&bot.actor_id)
            .into_iter()
            .map(|instance| instance.id.clone())
            .collect();
        assert_eq!(stacks, before_stacks[&bot.actor_id]);
        assert_eq!(instances, before_instances[&bot.actor_id]);
        assert_eq!(
            decoded.agent_financials(&bot.actor_id),
            Some(before_financials[&bot.actor_id])
        );
    }
}
