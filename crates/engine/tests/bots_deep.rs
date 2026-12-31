//! Phase MM-3 deeper finite-capital bot behavior tests: attribute-aware
//! sniper trading/relisting, specialist capsule/sticker/charm/agent/
//! collectible opening and trading, collector/whale targeted demand,
//! full-catalog bounded performance/determinism/restart, and anti-abuse.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::time::Instant;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::FeeTier;
use domain::enums::{Difficulty, Wallet};
use engine::inventory::{AppliedSticker, StackMintSpec};
use engine::ledger::LedgerKind;
use engine::market::requests::OrderRequest;
use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus, SkuMarketState};
use engine::valuation::mul_div_sat;
use engine::vault::pricing::{instance_cashout_value_cents, instance_value_cents};
use engine::vault::{SupplyTier, sku_quote};
use engine::wanted::WantedStatus;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const DAY: i64 = 86_400_000;

fn load(data_dir: &std::path::Path) -> (World, Catalog, ContentBundle) {
    let (catalog, content) = common::load_catalog_and_content(data_dir);
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    (world, catalog, content)
}

fn load_without_population(data_dir: &std::path::Path) -> (World, Catalog, ContentBundle) {
    let (catalog, mut content) = common::load_catalog_and_content(data_dir);
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    (world, catalog, content)
}

fn clean_world() -> World {
    let (mut world, _catalog, _content) = load(&common::curated_data_dir());
    world.rules.booms.enabled = false;
    world.world_events.active_booms.clear();
    world.world_events.boom_history.clear();
    world.world_events.boom_bootstrapped = true;
    world.world_events.last_boom_started_ms = None;
    world.world_events.next_boom_due_ms = None;
    world.world_events.boom_cooldowns.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.content.boom_events.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.world_events.content.promo_campaigns.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world
}

fn fund_bot(world: &mut World, actor_id: &str, wallet: Wallet, cents: i64) {
    let _ = world.credit_venue_wallet(
        actor_id,
        wallet,
        cents,
        LedgerKind::ExternalFlow,
        None,
        "test bot funding",
        world.world_time_ms,
    );
}

fn isolate_other_bots(world: &mut World, keep: &[String]) {
    for bot in world.bots.bots.values_mut() {
        if keep.contains(&bot.id) {
            continue;
        }
        bot.weekly_budget_cents = bot.weekly_budget_cents.max(1);
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = bot.weekly_budget_cents;
    }
}

/// Units of `sku` currently held by `actor_id`, including stacks sitting in
/// open resting sell orders (same-platform Market relists are allowed while
/// the acquisition lock only blocks Platform 2).
fn bot_specialist_units(world: &World, actor_id: &str, sku: &str) -> u64 {
    let inventory: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor_id && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum();
    let listed: u64 = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id == actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
        })
        .flat_map(|order| order.escrow.stack_lots.iter())
        .filter(|lot| lot.sku == sku)
        .map(|lot| lot.qty)
        .sum();
    inventory.saturating_add(listed)
}

fn find_bot(world: &World, archetype: &str) -> engine::sim::bots::BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == archetype)
        .cloned()
        .expect("bot archetype")
}

fn assert_bot_finance_invariants(world: &World) {
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0, "{} market negative", bot.id);
        assert!(vault >= 0, "{} vault negative", bot.id);
        assert!(
            bot.weekly_spent_cents <= bot.weekly_budget_cents,
            "{} overspent {}/{}",
            bot.id,
            bot.weekly_spent_cents,
            bot.weekly_budget_cents
        );
        assert!(world.actor_cash(&bot.actor_id) >= 0);
    }
}

fn seller_order(
    world: &mut World,
    seller: &str,
    sku: &str,
    price: i64,
    instance_ids: Option<Vec<String>>,
) -> String {
    let outcome = world
        .place_order(
            seller,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.to_string(),
                price_cents: Some(price),
                qty: 1,
                instance_ids,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("sell order");
    assert!(outcome.order.status.is_open(), "sell ask should rest");
    outcome.order.id
}

#[test]
fn sniper_variant_valuation_respects_cashout_lock_and_fee_floor() {
    let mut world = clean_world();
    let seller = world
        .create_profile("Seller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let sniper = find_bot(&world, "sniper");
    isolate_other_bots(&mut world, std::slice::from_ref(&sniper.id));
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &sniper.actor_id, Wallet::Market, 500_000_000);

    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.min_float_micro.is_some())
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique skin");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    let sticker = world
        .catalog
        .skus_in_category("stickers")
        .first()
        .cloned()
        .expect("sticker sku");
    {
        let sticker_state = SkuMarketState::seeded(50_000);
        world.market.skus.insert(sticker.clone(), sticker_state);
    }
    let instance_id = world
        .mint_instance(
            &seller,
            &sku,
            meta.min_float_micro.unwrap_or(0),
            meta.wear.clone(),
            meta.edition.clone(),
            10,
            "test_seller",
            None,
            None,
        )
        .expect("mint seller instance");
    if let Some(instance) = world.inventory.instances.get_mut(&instance_id) {
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
        instance.pattern_seed = Some(7);
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: sticker,
            applied_at_ms: T0,
            cost_basis_cents: 1,
        });
    }
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .cloned()
        .expect("instance");
    let fair = instance_value_cents(&world, &instance);
    let cashout = instance_cashout_value_cents(&world, &instance);
    assert!(
        fair > cashout,
        "display sticker uplift must exceed cashout cap"
    );

    // Between the cashout limit and display fair value: must not buy.
    let ask_too_high = cashout + (fair - cashout) / 2;
    let order_high = seller_order(
        &mut world,
        &seller,
        &sku,
        ask_too_high,
        Some(vec![instance_id.clone()]),
    );
    for _ in 0..12 {
        world.advance_ticks(1);
        if world
            .inventory
            .instances
            .get(&instance_id)
            .is_some_and(|inst| inst.owner_id != seller)
        {
            break;
        }
    }
    assert_eq!(
        world
            .inventory
            .instances
            .get(&instance_id)
            .map(|inst| inst.owner_id.clone()),
        Some(seller.clone()),
        "sniper must respect attribute cashout limit and refuse overpaying above it"
    );
    world
        .cancel_order(&seller, &order_high, world.world_time_ms)
        .expect("cancel high ask");

    // Clearly underpriced below cashout: sniper buys after taking the book.
    let ask = (cashout * 8 / 10).max(1);
    let seller_cash_before = world.venue_balance(&seller, Wallet::Market);
    let _relist_ask = seller_order(
        &mut world,
        &seller,
        &sku,
        ask,
        Some(vec![instance_id.clone()]),
    );
    let mut bought = false;
    for _ in 0..24 {
        world.advance_ticks(1);
        if world
            .inventory
            .instances
            .get(&instance_id)
            .is_some_and(|inst| inst.owner_id == sniper.actor_id && inst.source == "market")
        {
            bought = true;
            break;
        }
    }
    assert!(bought, "sniper should buy underpriced variant offer");
    let owned = world
        .inventory
        .instances
        .get(&instance_id)
        .cloned()
        .expect("owned");
    assert!(
        owned
            .unlock_at_ms
            .is_some_and(|until| until > world.world_time_ms),
        "purchase lock applies to bought variant"
    );
    assert_eq!(
        owned.lock_scope,
        domain::enums::LockScope::NonMarket,
        "Market acquisition blocks Platform 2 only"
    );
    // Same-platform Market relist is unlocked immediately; no need to wait
    // for the Platform 2 purchase lock to expire.
    let mut relisted = false;
    for _ in 0..20 {
        world.advance_ticks(1);
        if world.market.orders.values().any(|order| {
            order.owner_id == sniper.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
                && order.escrow.instance_ids.contains(&instance_id)
        }) {
            relisted = true;
            break;
        }
    }
    assert!(relisted, "sniper relists variant on Market");
    let relist = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == sniper.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
                && order.escrow.instance_ids.contains(&instance_id)
        })
        .cloned()
        .expect("sniper relist");
    let price = relist.price_cents.expect("limit price");
    let fee = world.seller_fee_cents(&sniper.actor_id, price);
    assert!(
        price.saturating_sub(fee) >= owned.cost_basis_cents.max(ask),
        "relist price {price} minus fee {fee} must cover basis {}",
        owned.cost_basis_cents
    );
    assert_eq!(
        world.venue_balance(&seller, Wallet::Market),
        seller_cash_before + ask - world.seller_fee_cents(&seller, ask),
        "market purchase transfers buyer cash to seller minus fee only"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn unboxer_specialist_opens_positive_ev_and_respects_budget() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);

    let container_sku = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| !container.requires_key && !container.drop_table.is_empty())
        .map(|container| container.sku.clone())
        .expect("container");
    let container = world
        .catalog
        .container_by_sku(&container_sku)
        .cloned()
        .expect("container meta");
    let target = container.drop_table[0].target_sku.clone();
    {
        let state = world
            .market
            .skus
            .entry(target.clone())
            .or_insert_with(|| SkuMarketState::seeded(100_000));
        state.seed_price_cents = 100_000;
        state.reference_price_cents = 100_000;
        state.reference_anchor_cents = 100_000;
        state.fvm_cents = 100_000;
    }
    // Owned/free containers open without paying Vault retail replacement;
    // mint one so the positive-EV opening path is exercised deterministically.
    world
        .mint_stack(
            &unboxer.actor_id,
            &container_sku,
            1,
            100,
            "test",
            None,
            None,
        )
        .expect("owned container");
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![container_sku.clone()];
    }
    let before_outputs = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    for _ in 0..28 {
        world.advance_ticks(1);
        let after = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
            .count()
            + world
                .inventory
                .instances
                .values()
                .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
                .count();
        if after > before_outputs {
            break;
        }
    }
    let after_outputs = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    assert!(
        after_outputs > before_outputs,
        "unboxer should buy/open positive-EV container"
    );
    assert_bot_finance_invariants(&world);

    // Tiny budget must block container purchases and opening.
    let mut guarded = clean_world();
    guarded.ensure_bots_initialized(T0);
    let guarded_unboxer = find_bot(&guarded, "unboxer_alchemist");
    isolate_other_bots(&mut guarded, std::slice::from_ref(&guarded_unboxer.id));
    // Clear seeded containers so a free owned open cannot bypass the budget
    // guard; only Vault-purchased containers could be opened here.
    let seeded_containers: Vec<String> = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == guarded_unboxer.actor_id
                && guarded.catalog.container_by_sku(&stack.sku).is_some()
        })
        .map(|stack| stack.id.clone())
        .collect();
    for id in seeded_containers {
        // No public fixture helper removes stacks without going through real
        // sell/burn paths. Direct removal can leave the transient owner index
        // holding stale stack IDs until a rebuild, which is fixture-safe here:
        // owned-stack/available-unit reads filter IDs through
        // `inventory.stacks`, and the bot candidate/preview path resolves actual
        // stack qty so a stale container SKU only surfaces as an unowned
        // purchase attempt that the tiny budget blocks.
        guarded.inventory.stacks.remove(&id);
    }
    let owned_before: BTreeSet<String> = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == guarded_unboxer.actor_id)
        .map(|stack| stack.sku.clone())
        .collect();
    let container_sku = guarded
        .catalog
        .containers_by_sku
        .values()
        .find(|container| {
            !container.requires_key
                && !owned_before.contains(&container.sku)
                && !container.drop_table.is_empty()
        })
        .map(|container| container.sku.clone())
        .expect("unowned container");
    let container = guarded
        .catalog
        .container_by_sku(&container_sku)
        .cloned()
        .expect("container meta");
    let target = container.drop_table[0].target_sku.clone();
    {
        let state = guarded
            .market
            .skus
            .entry(target.clone())
            .or_insert_with(|| SkuMarketState::seeded(100_000));
        state.seed_price_cents = 100_000;
        state.reference_price_cents = 100_000;
        state.reference_anchor_cents = 100_000;
        state.fvm_cents = 100_000;
    }
    if let Some(bot) = guarded.bots.bots.get_mut(&guarded_unboxer.id) {
        bot.focus_skus = vec![container_sku.clone()];
        bot.weekly_budget_cents = 1;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    let vault_before = guarded.venue_balance(&guarded_unboxer.actor_id, Wallet::Vault);
    let outputs_before = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == guarded_unboxer.actor_id && stack.source == "container")
        .count()
        + guarded
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == guarded_unboxer.actor_id && inst.source == "container")
            .count();
    guarded.advance_ticks(24);
    let outputs_after = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == guarded_unboxer.actor_id && stack.source == "container")
        .count()
        + guarded
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == guarded_unboxer.actor_id && inst.source == "container")
            .count();
    assert_eq!(outputs_after, outputs_before, "budget must block open");
    assert_eq!(
        guarded.venue_balance(&guarded_unboxer.actor_id, Wallet::Vault),
        vault_before,
        "budget guard must prevent Vault purchase"
    );
    assert_bot_finance_invariants(&guarded);
}

#[test]
fn unboxer_specialist_buys_underpriced_sticker_and_lists_outputs() {
    let mut world = clean_world();
    let seller = world
        .create_profile("StickerSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);

    let sku = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 100)
        })
        .cloned()
        .expect("sticker sku");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    let ask = (meta.seed_price_cents * 7 / 10).max(1);
    let _ = world
        .mint_stack(&seller, &sku, 1, meta.seed_price_cents, "test", None, None)
        .expect("seller stack");
    let _order = seller_order(&mut world, &seller, &sku, ask, None);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    let mut bought = false;
    for _ in 0..28 {
        world.advance_ticks(1);
        if bot_specialist_units(&world, &unboxer.actor_id, &sku) > 0 {
            bought = true;
            break;
        }
    }
    assert!(bought, "unboxer should take underpriced specialist ask");
    // Same-platform Market relist is immediate; wait for the fee-aware listing.
    for _ in 0..20 {
        world.advance_ticks(1);
        if world.market.orders.values().any(|order| {
            order.owner_id == unboxer.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
        }) {
            break;
        }
    }
    let listed = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == unboxer.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
        })
        .cloned()
        .expect("listed sticker duplicate/output");
    let price = listed.price_cents.expect("price");
    assert!(
        price >= ask,
        "listed target {price} should not be below acquisition {ask}"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn collector_and_whale_target_souvenirs_collections_crafts_and_boosters() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    let whale = find_bot(&world, "whale");
    let keep = vec![collector.id.clone(), whale.id.clone()];
    isolate_other_bots(&mut world, &keep);
    for bot_id in [&collector.id, &whale.id] {
        if let Some(bot) = world.bots.bots.get_mut(bot_id) {
            bot.weekly_budget_cents = 500_000_000;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
    }
    fund_bot(&mut world, &collector.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &collector.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &whale.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &whale.actor_id, Wallet::Vault, 500_000_000);
    world.wanted.ads.clear();

    // Seed a collection holding for collection completion.
    let collection = world
        .catalog
        .collection_skus
        .iter()
        .find(|(_, skus)| {
            skus.len() >= 2
                && skus
                    .iter()
                    .any(|sku| world.catalog.sku(sku).is_some_and(|meta| !meta.stackable))
        })
        .map(|(collection, skus)| (collection.clone(), skus.clone()))
        .expect("collection");
    let owned_sku = collection
        .1
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| !meta.stackable && meta.min_float_micro.is_some())
        })
        .or_else(|| {
            collection
                .1
                .iter()
                .find(|sku| world.catalog.sku(sku).is_some_and(|meta| !meta.stackable))
        })
        .cloned()
        .or_else(|| collection.1.first().cloned())
        .expect("owned sku");
    let owned_meta = world.catalog.sku(&owned_sku).cloned().expect("meta");
    if owned_meta.stackable {
        world
            .mint_stack(&collector.actor_id, &owned_sku, 1, 100, "test", None, None)
            .expect("seed collection stack");
    } else {
        world
            .mint_instance(
                &collector.actor_id,
                &owned_sku,
                owned_meta.min_float_micro.unwrap_or(0),
                owned_meta.wear.clone(),
                owned_meta.edition.clone(),
                100,
                "test",
                None,
                None,
            )
            .expect("seed collection instance");
    }

    let souvenir = world
        .catalog
        .skus_in_edition("souvenir")
        .first()
        .cloned()
        .expect("curated souvenir sku");
    if let Some(bot) = world.bots.bots.get_mut(&collector.id) {
        bot.focus_skus = vec![souvenir.clone()];
    }
    // Collector needs up to 5 cadence windows to fill bounded ad goals.
    for _ in 0..140 {
        world.advance_ticks(1);
        let ads: Vec<_> = world
            .wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == collector.actor_id && ad.status == WantedStatus::Open)
            .collect();
        if ads.iter().any(|ad| ad.title == "Collection completion")
            && ads.iter().any(|ad| ad.title == "Booster pack demand")
            && ads.iter().any(|ad| ad.title == "Rare craft demand")
            && ads.iter().any(|ad| {
                ad.criteria.sku.as_deref() == Some(souvenir.as_str())
                    && ad.criteria.edition.as_deref() == Some("souvenir")
            })
        {
            break;
        }
    }
    let ads: Vec<_> = world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.poster_id == collector.actor_id && ad.status == WantedStatus::Open)
        .collect();
    assert!(
        ads.iter().any(|ad| {
            ad.criteria.sku.as_deref() == Some(souvenir.as_str())
                && ad.criteria.edition.as_deref() == Some("souvenir")
        }),
        "collector targets souvenir edition"
    );
    let owned_collections: BTreeSet<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == collector.actor_id)
        .filter_map(|instance| world.catalog.sku(&instance.sku)?.collection.clone())
        .chain(
            world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == collector.actor_id)
                .filter_map(|stack| world.catalog.sku(&stack.sku)?.collection.clone()),
        )
        .collect();
    assert!(
        ads.iter().any(|ad| {
            ad.title == "Collection completion"
                && ad.criteria.sku.as_deref().is_some_and(|sku| {
                    world.catalog.sku(sku).is_some_and(|meta| {
                        meta.collection
                            .as_deref()
                            .is_some_and(|collection| owned_collections.contains(collection))
                    })
                })
        }),
        "collector targets missing collection SKU from an owned collection"
    );
    assert!(
        ads.iter().any(|ad| {
            ad.title == "Rare craft demand"
                && (ad.criteria.pattern_tier.is_some() || ad.criteria.float_max_micro.is_some())
        }),
        "collector posts rare craft criteria"
    );
    assert!(
        ads.iter().any(|ad| ad.title == "Booster pack demand"
            && ad
                .criteria
                .sku
                .as_deref()
                .is_some_and(|sku| world.catalog.container_by_sku(sku).is_some())),
        "collector targets booster/container demand"
    );
    assert!(
        ads.len() <= 5,
        "collector wanted ads are bounded, got {}",
        ads.len()
    );
    for ad in &ads {
        assert!(ad.price_per_unit_cents <= 500_000_000);
        assert!(ad.escrow_remaining_cents >= 0);
    }
    assert_bot_finance_invariants(&world);

    // Whale targeted demand: focus container -> booster market bid, then other targets.
    // The collector warm-up above also advances whale ticks, so the whale may
    // already sit at WHALE_MAX_OPEN_TARGET_ORDERS resting bids from its seeded
    // focus/hot targets. Cancel those open orders first so this focus override
    // exercises the targeted booster demand from a clean open-order budget.
    let whale_open_orders: Vec<String> = world
        .market
        .orders
        .values()
        .filter(|order| order.owner_id == whale.actor_id && order.status.is_open())
        .map(|order| order.id.clone())
        .collect();
    let cancel_now_ms = world.world_time_ms;
    for order_id in whale_open_orders {
        world
            .cancel_order(&whale.actor_id, &order_id, cancel_now_ms)
            .expect("cancel whale open order before focus override");
    }
    let container_sku = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| !container.drop_table.is_empty())
        .map(|container| container.sku.clone())
        .expect("container sku");
    if let Some(bot) = world.bots.bots.get_mut(&whale.id) {
        bot.focus_skus = vec![container_sku.clone()];
    }
    let external_before = world
        .bots
        .bots
        .get(&whale.id)
        .map_or(0, |bot| bot.external_inflow_cents);
    for _ in 0..80 {
        world.advance_ticks(1);
        if world.market.orders.values().any(|order| {
            order.owner_id == whale.actor_id
                && order.side == OrderSide::Buy
                && order.status.is_open()
                && order.sku == container_sku
        }) {
            break;
        }
    }
    let bid = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == whale.actor_id
                && order.side == OrderSide::Buy
                && order.status.is_open()
                && order.sku == container_sku
        })
        .cloned()
        .expect("whale booster market bid");
    assert!(bid.price_cents.unwrap_or(0) > 0);
    assert_eq!(
        world
            .bots
            .bots
            .get(&whale.id)
            .map_or(0, |bot| bot.external_inflow_cents),
        external_before,
        "targeted demand cannot create external inflow/faucet funds"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn full_production_catalog_bot_ticks_bounded_deterministic_and_restart_safe() {
    let (mut world, catalog, content) = load(&common::repository_data_dir());
    let _profile = world
        .create_profile("ProdTrader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let init_start = Instant::now();
    world.advance_ticks(1);
    let init_elapsed = init_start.elapsed();
    assert!(world.bots.initialized);
    assert!(world.bots.active_count() >= 20);
    let start = Instant::now();
    world.advance_ticks(4);
    let tick_elapsed = start.elapsed();
    println!(
        "full catalog init={init_elapsed:?} 4 bot ticks={tick_elapsed:?} active={} actions={}",
        world.bots.active_count(),
        world.bots.total_actions
    );
    let limit_ms = if cfg!(debug_assertions) {
        30_000
    } else {
        2_000
    };
    assert!(
        tick_elapsed.as_millis() < limit_ms,
        "full-catalog bot ticks too slow: {tick_elapsed:?}"
    );
    assert_bot_finance_invariants(&world);
    // Bounded per-firm actions/orders: no bot may accumulate unbounded wanted ads.
    let mut ads_per_firm: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    for ad in world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.status == WantedStatus::Open)
    {
        *ads_per_firm.entry(ad.poster_id.as_str()).or_insert(0) += 1;
    }
    for (actor, count) in ads_per_firm {
        assert!(count <= 5, "unbounded wanted ads for {actor}: {count}");
    }
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut replay = World::from_snapshot_value(snapshot).expect("decode");
    replay
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    let mut original = world;
    original.advance_ticks(4);
    replay.advance_ticks(4);
    assert_eq!(
        replay.to_snapshot_value().expect("replay"),
        original.to_snapshot_value().expect("original"),
        "restart/hydration plus identical bot ticks must be deterministic"
    );

    // Full-catalog specialist category sample: use an isolated legacy-roster
    // world (concrete curated economy without enabled liquidity desks) so the
    // sampled specialist is the only counterparty for the underpriced ask.
    let (mut original, _catalog, _content) =
        load_without_population(&common::repository_data_dir());
    original.ensure_bots_initialized(T0);
    let tick_ms = original.rules.tick_ms.max(1);
    let next_tick = u64::try_from(original.world_time_ms / tick_ms).unwrap_or(0) + 1;
    let unboxers: Vec<engine::sim::bots::BotFirm> = original
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "unboxer_alchemist")
        .cloned()
        .collect();
    assert!(!unboxers.is_empty());
    let fnv1a = |bytes: &[u8]| -> u64 {
        let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        hash
    };
    let mut best: Option<(u64, u64, engine::sim::bots::BotFirm)> = None;
    for bot in unboxers {
        let offset = domain::rng::splitmix64(original.seed ^ fnv1a(bot.id.as_bytes())) % 20;
        let wait = (20 - ((next_tick + offset) % 20)) % 20;
        if best
            .as_ref()
            .is_none_or(|(best_wait, _, _)| wait < *best_wait)
        {
            best = Some((wait, next_tick + wait, bot));
        }
    }
    let (wait, target_tick, target_bot) = best.expect("unboxer target");
    let sample_pool = original.catalog.skus_in_category("stickers");
    let tick_mix = domain::rng::splitmix64(
        original.seed
            ^ fnv1a(target_bot.id.as_bytes())
            ^ target_tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    let sample_mix = domain::rng::splitmix64(tick_mix ^ fnv1a(b"stickers"));
    let sample_sku = sample_pool
        .get(
            usize::try_from(sample_mix % u64::try_from(sample_pool.len()).unwrap_or(1))
                .unwrap_or(0),
        )
        .cloned()
        .expect("sampled specialist sku");
    let seller = original
        .create_profile(
            "ProdSpecSeller",
            Difficulty::Standard,
            None,
            original.world_time_ms,
        )
        .expect("seller")
        .id;
    let keep = vec![target_bot.id.clone()];
    isolate_other_bots(&mut original, &keep);
    if let Some(bot) = original.bots.bots.get_mut(&target_bot.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    fund_bot(
        &mut original,
        &target_bot.actor_id,
        Wallet::Market,
        500_000_000,
    );
    fund_bot(
        &mut original,
        &target_bot.actor_id,
        Wallet::Vault,
        500_000_000,
    );
    let fair = original
        .quote(&sample_sku, None)
        .expect("quote")
        .fvm_cents
        .max(1);
    let ask = (fair * 6 / 10).max(1);
    original
        .mint_stack(&seller, &sample_sku, 1, fair, "test", None, None)
        .expect("seller stack");
    let _ = seller_order(&mut original, &seller, &sample_sku, ask, None);
    let before_units = bot_specialist_units(&original, &target_bot.actor_id, &sample_sku);
    original.advance_ticks(wait + 1);
    let after_units = bot_specialist_units(&original, &target_bot.actor_id, &sample_sku);
    assert!(
        after_units > before_units,
        "full-production category-sampled specialist {sample_sku} must be considered/bought"
    );
    assert_bot_finance_invariants(&original);
}

#[test]
fn deeper_bot_paths_respect_promo_caps_and_no_free_money_invariants() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    let whale = find_bot(&world, "whale");
    let unboxer = find_bot(&world, "unboxer_alchemist");
    let keep = vec![collector.id.clone(), whale.id.clone(), unboxer.id.clone()];
    isolate_other_bots(&mut world, &keep);
    for bot_id in [&collector.id, &whale.id, &unboxer.id] {
        if let Some(bot) = world.bots.bots.get_mut(bot_id) {
            bot.weekly_budget_cents = 500_000_000;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
    }
    fund_bot(&mut world, &collector.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &collector.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &whale.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    world.wanted.ads.clear();

    // Promo on unique focus SKU: collector/whale demand must be capped.
    let unique = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 1_000)
        .map(|(sku, _)| sku.clone())
        .expect("unique");
    let promo_sale = sku_quote(&world, &unique, None)
        .expect("quote")
        .sale_cents
        .min(world.sku_fvm_cents(&unique).max(1));
    let discount = 3_000u64;
    let reference = world
        .quote(&unique, None)
        .expect("quote")
        .reference_price_cents
        .max(1);
    let promo_discount = promo_sale.saturating_sub(1).max(0);
    let _ = promo_discount;
    let _promo = world
        .create_vault_promo(
            &unique,
            "scheduled",
            discount,
            50,
            world.world_time_ms,
            world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    let cap = world.promo_aware_max_buy_price(&unique, i64::MAX / 4);
    assert!(cap < reference, "promo cap must bind below reference");
    if let Some(bot) = world.bots.bots.get_mut(&collector.id) {
        bot.focus_skus = vec![unique.clone()];
    }
    if let Some(bot) = world.bots.bots.get_mut(&whale.id) {
        bot.focus_skus = vec![unique.clone()];
    }
    // Promo container: low EV must not be bought/opened even though promo is cheap.
    let container_sku = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| {
            !container.requires_key
                && !container.drop_table.is_empty()
                && world
                    .catalog
                    .sku(&container.sku)
                    .is_some_and(|meta| !meta.seed_price_cents.eq(&0))
        })
        .map(|container| container.sku.clone())
        .expect("container");
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![container_sku.clone()];
    }
    let _container_promo = world
        .create_vault_promo(
            &container_sku,
            "scheduled",
            5_000,
            50,
            world.world_time_ms,
            world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    let promo_qty_before: u64 = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.sku == container_sku)
        .map(|promo| promo.qty_sold)
        .sum();
    let unboxer_vault_before = world.venue_balance(&unboxer.actor_id, Wallet::Vault);
    let collector_vault_before = world.venue_balance(&collector.actor_id, Wallet::Vault);
    let mut max_cap = cap;
    let mut whale_bid_observed = None;
    // T40 derived prices move every tick, so the promo-aware cap based on the
    // live reference moves too; track the maximum allowed cap across ticks and
    // assert every observed bot bid/ad stayed within the cap active then.
    for _ in 0..60 {
        world.advance_ticks(1);
        let current_cap = world.promo_aware_max_buy_price(&unique, i64::MAX / 4);
        max_cap = max_cap.max(current_cap);
        for order in world.market.orders.values().filter(|order| {
            order.status.is_open()
                && order.side == OrderSide::Buy
                && order.owner_id == whale.actor_id
                && order.sku == unique
        }) {
            let price = order.price_cents.unwrap_or(0);
            // Orders placed during bots run before the following market tick
            // advances derived reference; allow the max cap active over the
            // window but never anything above it.
            assert!(
                price <= max_cap,
                "whale bid {price} above max observed promo cap {max_cap}"
            );
            whale_bid_observed.get_or_insert_with(|| order.clone());
        }
    }
    for order in world.market.orders.values().filter(|order| {
        order.status.is_open()
            && order.side == OrderSide::Buy
            && matches!(
                order.owner_id.as_str(),
                id if id == collector.actor_id || id == whale.actor_id
            )
    }) {
        if order.sku == unique {
            assert!(
                order.price_cents.unwrap_or(0) <= max_cap,
                "bot buy order above promo cap"
            );
        }
    }
    let mut collector_ad_seen = false;
    for ad in world.wanted.ads.values().filter(|ad| {
        ad.status == WantedStatus::Open
            && (ad.poster_id == collector.actor_id || ad.poster_id == whale.actor_id)
            && ad.criteria.sku.as_deref() == Some(unique.as_str())
    }) {
        if ad.poster_id == collector.actor_id {
            collector_ad_seen = true;
        }
        assert!(
            ad.price_per_unit_cents <= max_cap,
            "bot wanted ad above promo cap"
        );
    }
    assert!(
        collector_ad_seen,
        "collector must post targeted promo wanted demand within cap"
    );
    let whale_bid = whale_bid_observed.or_else(|| {
        world
            .market
            .orders
            .values()
            .find(|order| {
                order.owner_id == whale.actor_id
                    && order.status.is_open()
                    && order.side == OrderSide::Buy
                    && order.sku == unique
            })
            .cloned()
    });
    assert!(
        whale_bid.is_some(),
        "whale must place targeted promo market bid"
    );
    if let Some(order) = whale_bid {
        assert!(order.price_cents.unwrap_or(0) <= max_cap);
    }
    let promo_qty_after: u64 = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.sku == container_sku)
        .map(|promo| promo.qty_sold)
        .sum();
    assert_eq!(
        promo_qty_after, promo_qty_before,
        "unboxer must not buy negative-EV promo container"
    );
    let recorded_sale_proceeds: i64 = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.seller_id == unboxer.actor_id && entry.sku != container_sku)
        .map(|entry| entry.gross_cents.max(0))
        .fold(0i64, i64::saturating_add);
    assert!(
        world.venue_balance(&unboxer.actor_id, Wallet::Vault)
            <= unboxer_vault_before.saturating_add(recorded_sale_proceeds),
        "unboxer must not increase Vault beyond recorded non-container sale proceeds"
    );
    assert!(
        !world.tape.entries.iter().any(|entry| {
            entry.venue == domain::enums::Venue::VaultRetail
                && entry.buyer_id == unboxer.actor_id
                && entry.sku == container_sku
        }),
        "unboxer must not buy low-EV promo container from Vault"
    );
    // No bot self-trades/washes and new demand does not mint external inflow.
    for entry in &world.tape.entries {
        assert_ne!(entry.buyer_id, entry.seller_id, "self/wash trade printed");
        assert!(
            !(entry.buyer_id.starts_with("bot_") && entry.buyer_id == entry.seller_id),
            "wash"
        );
    }
    assert_eq!(
        world
            .bots
            .bots
            .get(&collector.id)
            .map_or(0, |bot| bot.external_inflow_cents),
        world
            .bots
            .bots
            .get(&collector.id)
            .map_or(0, |bot| bot.initial_capital_cents),
        "collector demand uses only finite capital"
    );
    // Collector Vault funds moved into wanted escrow (or spent on ads) but not negative.
    assert!(world.venue_balance(&collector.actor_id, Wallet::Vault) <= collector_vault_before);
    assert_bot_finance_invariants(&world);
}

#[test]
fn unboxer_finite_supply_tier_requires_deeper_specialist_discount() {
    let mut world = clean_world();
    let seller = world
        .create_profile("FiniteSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    let sku = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker sku");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    world
        .market
        .supply_tiers
        .insert(sku.clone(), SupplyTier::Finite);
    world
        .mint_stack(&seller, &sku, 1, meta.seed_price_cents, "test", None, None)
        .expect("seller stack");
    let shallow_ask = (meta.seed_price_cents * 9 / 10).max(1);
    let order = seller_order(&mut world, &seller, &sku, shallow_ask, None);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    for _ in 0..26 {
        world.advance_ticks(1);
    }
    assert_eq!(
        bot_specialist_units(&world, &unboxer.actor_id, &sku),
        0,
        "tier-0 finite supply demands deeper discount than ordinary sticker ask"
    );
    world
        .cancel_order(&seller, &order, world.world_time_ms)
        .expect("cancel shallow ask");
    let deep_ask = (meta.seed_price_cents * 7 / 10).max(1);
    let _ = seller_order(&mut world, &seller, &sku, deep_ask, None);
    let mut bought = false;
    for _ in 0..26 {
        world.advance_ticks(1);
        if bot_specialist_units(&world, &unboxer.actor_id, &sku) > 0 {
            bought = true;
            break;
        }
    }
    assert!(
        bought,
        "tier-0 finite specialist deal still buys deeply underpriced ask"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn collector_lists_duplicate_specialist_excess_fee_aware() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    isolate_other_bots(&mut world, std::slice::from_ref(&collector.id));
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&collector.id) {
        bot.focus_skus = vec![];
    }
    let owned_stack_ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == collector.actor_id)
        .map(|stack| stack.id.clone())
        .collect();
    for id in owned_stack_ids {
        world.inventory.stacks.remove(&id);
    }
    let sku = world
        .catalog
        .skus_in_category("stickers")
        .first()
        .cloned()
        .expect("sticker");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    let basis = meta.seed_price_cents.saturating_mul(5).max(1);
    world
        .mint_stack(
            &collector.actor_id,
            &sku,
            5,
            basis,
            "test_duplicate",
            None,
            None,
        )
        .expect("collector duplicate stack");
    let mut listed = None;
    for _ in 0..25 {
        world.advance_ticks(1);
        listed = world
            .market
            .orders
            .values()
            .find(|order| {
                order.owner_id == collector.actor_id
                    && order.sku == sku
                    && order.side == OrderSide::Sell
                    && order.status.is_open()
            })
            .cloned();
        if listed.is_some() {
            break;
        }
    }
    let listing = listed.expect("collector duplicate sell listing");
    assert!((1..=2).contains(&listing.qty));
    let price = listing.price_cents.expect("price");
    let net = price - world.seller_fee_cents(&collector.actor_id, price);
    let prorated_basis = mul_div_sat(basis, i64::try_from(listing.qty).unwrap_or(1), 5);
    assert!(
        net.saturating_mul(i64::try_from(listing.qty).unwrap_or(1)) >= prorated_basis,
        "duplicate listing price must respect prorated fee-aware basis"
    );
    assert!(
        price < basis,
        "partial stack listing must not inherit whole-stack fee basis (price {price} basis {basis})"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn container_opening_consumes_free_stacks_not_collateral() {
    let mut world = clean_world();
    let opener = world
        .create_profile("ContainerOpener", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    // Builds the transient owner index so the indexed fast path is exercised.
    world.advance_ticks(1);
    let container = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| container.requires_key && container.key_sku.is_some())
        .cloned()
        .expect("keyed container");
    let key_sku = container.key_sku.clone().expect("key sku");
    let container_sku = container.sku.clone();
    let col_container = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: container_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            collateral_id: Some("test_collateral".to_string()),
            ..StackMintSpec::default()
        })
        .expect("collateral container");
    let free_container = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: container_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            ..StackMintSpec::default()
        })
        .expect("free container");
    let col_key = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: key_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            collateral_id: Some("test_collateral".to_string()),
            ..StackMintSpec::default()
        })
        .expect("collateral key");
    let free_key = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: key_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            ..StackMintSpec::default()
        })
        .expect("free key");
    assert!(col_container < free_container);
    assert!(col_key < free_key);
    assert_ne!(col_container, free_container);
    assert_ne!(col_key, free_key);
    let result = world
        .open_containers(
            &opener,
            &engine::items::containers::ContainerOpenRequest {
                sku: container_sku.clone(),
                qty: Some(1),
                all_possible: None,
            },
            world.world_time_ms,
        )
        .expect("open container");
    assert_eq!(result.opened_qty, 1);
    assert_eq!(
        world.inventory.stacks.get(&col_container).map(|s| s.qty),
        Some(1),
        "collateralized container stack must stay intact"
    );
    assert_eq!(
        world.inventory.stacks.get(&col_key).map(|s| s.qty),
        Some(1),
        "collateralized key stack must stay intact"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_container),
        "free container should be consumed"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_key),
        "free key should be consumed"
    );
}

fn boosted_container_world(unboxer_id: &str) -> (World, String, engine::sim::bots::BotFirm) {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    let keep = vec![unboxer.id.clone()];
    isolate_other_bots(&mut world, &keep);
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    // Clear seeded unboxer stacks so collateral ownership is explicit.
    let ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id)
        .map(|stack| stack.id.clone())
        .collect();
    for id in ids {
        world.inventory.stacks.remove(&id);
    }
    let _ = unboxer_id;
    (world, String::new(), unboxer)
}

#[test]
fn unboxer_deep_path_ignores_collateral_only_container() {
    let (mut world, _, unboxer) = boosted_container_world("");
    let container = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| container.requires_key && container.key_sku.is_some())
        .cloned()
        .expect("keyed container");
    let key_sku = container.key_sku.clone().expect("key");
    let sku = container.sku.clone();
    let target = container.drop_table[0].target_sku.clone();
    {
        let state = world
            .market
            .skus
            .entry(target.clone())
            .or_insert_with(|| SkuMarketState::seeded(100_000));
        state.seed_price_cents = 100_000;
        state.reference_price_cents = 100_000;
        state.reference_anchor_cents = 100_000;
        state.fvm_cents = 100_000;
    }
    let col_container = world
        .mint_stack(&unboxer.actor_id, &sku, 1, 100, "test", None, None)
        .expect("collateral container");
    if let Some(stack) = world.inventory.stacks.get_mut(&col_container) {
        stack.collateral_id = Some("loan".to_string());
    }
    // Free container and key exist so only the other container holding is
    // collateralized; a legal open must consume the free stacks only.
    let free_container = world
        .mint_stack(&unboxer.actor_id, &sku, 1, 100, "test", None, None)
        .expect("free container");
    let free_key = world
        .mint_stack(&unboxer.actor_id, &key_sku, 1, 100, "test", None, None)
        .expect("free key");
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    let before = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    let mut opened = false;
    for _ in 0..30 {
        world.advance_ticks(1);
        let after = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
            .count()
            + world
                .inventory
                .instances
                .values()
                .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
                .count();
        if after > before {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "unboxer must open owned/free container despite collateral-only container"
    );
    assert_eq!(
        world.inventory.stacks.get(&col_container).map(|s| s.qty),
        Some(1),
        "collateral container remains intact"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_container),
        "free container consumed"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_key),
        "free key consumed"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn unboxer_deep_path_ignores_collateral_only_key() {
    let (mut world, _, unboxer) = boosted_container_world("");
    let container = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| container.requires_key && container.key_sku.is_some())
        .cloned()
        .expect("keyed container");
    let key_sku = container.key_sku.clone().expect("key");
    let sku = container.sku.clone();
    let target = container.drop_table[0].target_sku.clone();
    {
        let state = world
            .market
            .skus
            .entry(target.clone())
            .or_insert_with(|| SkuMarketState::seeded(100_000));
        state.seed_price_cents = 100_000;
        state.reference_price_cents = 100_000;
        state.reference_anchor_cents = 100_000;
        state.fvm_cents = 100_000;
    }
    let free_container = world
        .mint_stack(&unboxer.actor_id, &sku, 1, 100, "test", None, None)
        .expect("free container");
    let col_key = world
        .mint_stack(&unboxer.actor_id, &key_sku, 1, 100, "test", None, None)
        .expect("collateral key");
    if let Some(stack) = world.inventory.stacks.get_mut(&col_key) {
        stack.collateral_id = Some("loan".to_string());
    }
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    let before = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    let mut opened = false;
    for _ in 0..30 {
        world.advance_ticks(1);
        let after = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
            .count()
            + world
                .inventory
                .instances
                .values()
                .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
                .count();
        if after > before {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "unboxer must buy key and open despite collateral-only key"
    );
    assert_eq!(
        world.inventory.stacks.get(&col_key).map(|s| s.qty),
        Some(1),
        "collateral key remains intact"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_container),
        "free container consumed"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn specialist_buy_respects_seller_fee_and_scarce_guards() {
    let mut world = clean_world();
    let seller = world
        .create_profile("FeeSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    let sku = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    world.rules.seller_fee_tiers.insert(
        "standard".to_string(),
        vec![FeeTier {
            below_gross_cents: None,
            rate_bps: 2_000,
        }],
    );
    world
        .mint_stack(&seller, &sku, 1, meta.seed_price_cents, "test", None, None)
        .expect("seller stack");
    // 88% of FVM passes the edge cap (92.5%) but is above fee-adjusted net
    // proceeds at a 20% seller fee, so it must be rejected.
    let fee_blocked = (meta.seed_price_cents * 88 / 100).max(1);
    let order = seller_order(&mut world, &seller, &sku, fee_blocked, None);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    for _ in 0..26 {
        world.advance_ticks(1);
    }
    assert_eq!(
        bot_specialist_units(&world, &unboxer.actor_id, &sku),
        0,
        "high seller fee must make the ask unprofitable"
    );
    world
        .cancel_order(&seller, &order, world.world_time_ms)
        .expect("cancel fee-blocked ask");
    let accepted = (meta.seed_price_cents * 75 / 100).max(1);
    let _ = seller_order(&mut world, &seller, &sku, accepted, None);
    let mut bought = false;
    for _ in 0..26 {
        world.advance_ticks(1);
        if bot_specialist_units(&world, &unboxer.actor_id, &sku) > 0 {
            bought = true;
            break;
        }
    }
    assert!(bought, "deep-discount ask clears fee-aware net proceeds");

    // Scarce supply tier requires an extra tier guard.
    let mut tiered = clean_world();
    let seller2 = tiered
        .create_profile("ScarceSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    tiered.ensure_bots_initialized(T0);
    let unboxer2 = find_bot(&tiered, "unboxer_alchemist");
    isolate_other_bots(&mut tiered, std::slice::from_ref(&unboxer2.id));
    tiered.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = tiered.bots.bots.get_mut(&unboxer2.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut tiered, &unboxer2.actor_id, Wallet::Market, 500_000_000);
    let sku2 = tiered
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            tiered
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker");
    let meta2 = tiered.catalog.sku(&sku2).cloned().expect("meta");
    tiered
        .market
        .supply_tiers
        .insert(sku2.clone(), SupplyTier::Scarce);
    tiered
        .mint_stack(
            &seller2,
            &sku2,
            1,
            meta2.seed_price_cents,
            "test",
            None,
            None,
        )
        .expect("seller stack");
    let scarce_ask = (meta2.seed_price_cents * 91 / 100).max(1);
    let _ = seller_order(&mut tiered, &seller2, &sku2, scarce_ask, None);
    if let Some(bot) = tiered.bots.bots.get_mut(&unboxer2.id) {
        bot.focus_skus = vec![sku2.clone()];
    }
    for _ in 0..26 {
        tiered.advance_ticks(1);
    }
    assert_eq!(
        bot_specialist_units(&tiered, &unboxer2.actor_id, &sku2),
        0,
        "Scarce tier must require a deeper specialist discount"
    );
    assert_bot_finance_invariants(&tiered);
}

#[test]
fn new_deep_paths_respect_promo_caps_for_sniper_and_specialist() {
    let mut world = clean_world();
    let seller = world
        .create_profile("PromoSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let sniper = find_bot(&world, "sniper");
    isolate_other_bots(&mut world, std::slice::from_ref(&sniper.id));
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &sniper.actor_id, Wallet::Market, 500_000_000);
    let unique = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 500)
        .map(|(sku, _)| sku.clone())
        .expect("unique");
    let meta = world.catalog.sku(&unique).cloned().expect("meta");
    let instance = world
        .mint_instance(
            &seller,
            &unique,
            meta.min_float_micro.unwrap_or(0),
            meta.wear.clone(),
            meta.edition.clone(),
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    let _promo = world
        .create_vault_promo(
            &unique,
            "scheduled",
            5_000,
            50,
            world.world_time_ms,
            world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    let fair = instance_value_cents(
        &world,
        world.inventory.instances.get(&instance).expect("instance"),
    );
    let cap = world.promo_aware_max_buy_price(&unique, fair);
    let over_cap_ask = (cap.saturating_add(fair) / 2).max(cap + 1);
    let order = seller_order(
        &mut world,
        &seller,
        &unique,
        over_cap_ask,
        Some(vec![instance.clone()]),
    );
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.focus_skus = vec![unique.clone()];
    }
    for _ in 0..12 {
        world.advance_ticks(1);
    }
    assert_eq!(
        world
            .inventory
            .instances
            .get(&instance)
            .map(|inst| inst.owner_id.clone()),
        Some(seller.clone()),
        "sniper must not buy above promo-aware cap"
    );
    world
        .cancel_order(&seller, &order, world.world_time_ms)
        .expect("cancel over-cap ask");

    // Specialist path: promo-capped sticker ask above cap is rejected.
    let mut spec_world = clean_world();
    let sticker_seller = spec_world
        .create_profile("SpecSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    spec_world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&spec_world, "unboxer_alchemist");
    isolate_other_bots(&mut spec_world, std::slice::from_ref(&unboxer.id));
    spec_world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = spec_world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(
        &mut spec_world,
        &unboxer.actor_id,
        Wallet::Market,
        500_000_000,
    );
    let sticker = spec_world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            spec_world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker");
    let sticker_meta = spec_world.catalog.sku(&sticker).cloned().expect("meta");
    let _promo = spec_world
        .create_vault_promo(
            &sticker,
            "scheduled",
            5_000,
            50,
            spec_world.world_time_ms,
            spec_world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    spec_world
        .mint_stack(
            &sticker_seller,
            &sticker,
            1,
            sticker_meta.seed_price_cents,
            "test",
            None,
            None,
        )
        .expect("seller stack");
    let spec_ask = (sticker_meta.seed_price_cents * 8 / 10).max(1);
    let _ = seller_order(&mut spec_world, &sticker_seller, &sticker, spec_ask, None);
    if let Some(bot) = spec_world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sticker.clone()];
    }
    for _ in 0..26 {
        spec_world.advance_ticks(1);
    }
    assert!(
        !spec_world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == unboxer.actor_id && stack.sku == sticker),
        "specialist must not buy sticker above promo-aware cap"
    );
    assert_bot_finance_invariants(&spec_world);
}

#[test]
fn bots_bounded_with_long_inventory_and_order_book() {
    let mut world = clean_world();
    let _profile = world
        .create_profile("LongBook", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    let unboxer = find_bot(&world, "unboxer_alchemist");
    let keep = vec![collector.id.clone(), unboxer.id.clone()];
    isolate_other_bots(&mut world, &keep);
    world.bots.initialized_tick = Some(u64::MAX);
    for bot_id in [&collector.id, &unboxer.id] {
        if let Some(bot) = world.bots.bots.get_mut(bot_id) {
            bot.weekly_budget_cents = 500_000_000;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
    }
    fund_bot(&mut world, &collector.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &collector.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    let sticker_pool: Vec<String> = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .take(40)
        .cloned()
        .collect();
    assert!(!sticker_pool.is_empty());
    for index in 0..1_500usize {
        let sku = &sticker_pool[index % sticker_pool.len()];
        let meta = world.catalog.sku(sku).cloned().expect("meta");
        world
            .mint_stack(
                &collector.actor_id,
                sku,
                1,
                meta.seed_price_cents.max(1),
                "bot_initial",
                None,
                None,
            )
            .expect("inventory stack");
    }
    let dummy_sku = sticker_pool[0].clone();
    let base_seq = world.market.next_seq;
    for index in 0..2_000u64 {
        let id = format!("ord_long_{index:06}");
        world.market.orders.insert(
            id.clone(),
            Order {
                id,
                owner_id: format!("long_book_owner_{}", index % 8),
                sku: dummy_sku.clone(),
                side: OrderSide::Sell,
                kind: OrderKind::Limit,
                price_cents: Some(9_999_999),
                qty: 1,
                remaining_qty: 1,
                filled_qty: 0,
                filled_notional_cents: 0,
                status: OrderStatus::Open,
                created_at_ms: world.world_time_ms,
                updated_at_ms: world.world_time_ms,
                seq: base_seq.saturating_add(index),
                ladder_id: None,
                iceberg_id: None,
                escrow: OrderEscrow::default(),
                budget_charged_cents: 0,
                budget_week: 0,
            },
        );
    }
    world.market.next_seq = base_seq.saturating_add(2_000);
    world.market.rebuild_book_index();
    let start = Instant::now();
    world.advance_ticks(72);
    let elapsed = start.elapsed();
    println!("long inventory/order-book 72 ticks: {elapsed:?}");
    // Debug builds run this workload in parallel with the rest of bots_deep;
    // contention can push the same ~10-12s isolated run to ~23-28s. Keep a
    // meaningful parallel-aware debug budget while release stays strict.
    let limit_ms = if cfg!(debug_assertions) {
        60_000
    } else {
        3_000
    };
    assert!(
        elapsed.as_millis() < limit_ms,
        "long inventory/order-book bot ticks too slow: {elapsed:?}"
    );
    // Collector bounded duplicate listings and wanted ads remain capped.
    let collector_ads = world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.poster_id == collector.actor_id && ad.status == WantedStatus::Open)
        .count();
    assert!(collector_ads <= 5, "got {collector_ads} collector ads");
    let collector_sells = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id == collector.actor_id
                && order.side == OrderSide::Sell
                && order.status.is_open()
        })
        .count();
    assert!(
        collector_sells <= 24,
        "duplicate disposal must stay bounded, got {collector_sells}"
    );
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let open_orders = world
            .market
            .orders
            .values()
            .filter(|order| order.owner_id == bot.actor_id && order.status.is_open())
            .count();
        assert!(
            open_orders <= 40,
            "{} accumulated unbounded open orders: {open_orders}",
            bot.id
        );
    }
    assert_bot_finance_invariants(&world);
}

#[test]
fn sniper_stack_relist_uses_prorated_basis_for_partial_quantity() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let sniper = find_bot(&world, "sniper");
    isolate_other_bots(&mut world, std::slice::from_ref(&sniper.id));
    world.bots.initialized_tick = Some(u64::MAX);
    let owned_ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == sniper.actor_id)
        .map(|stack| stack.id.clone())
        .collect();
    for id in owned_ids {
        world.inventory.stacks.remove(&id);
    }
    let owned_instances: Vec<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == sniper.actor_id)
        .map(|instance| instance.id.clone())
        .collect();
    for id in owned_instances {
        world.inventory.instances.remove(&id);
    }
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    let sku = world
        .catalog
        .skus_in_category("stickers")
        .first()
        .cloned()
        .expect("sticker");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    let basis = meta.seed_price_cents.saturating_mul(5).max(1);
    world
        .mint_stack(
            &sniper.actor_id,
            &sku,
            5,
            basis,
            "test_duplicate",
            None,
            None,
        )
        .expect("sniper stack");
    let mut listing = None;
    for _ in 0..12 {
        world.advance_ticks(1);
        listing = world
            .market
            .orders
            .values()
            .find(|order| {
                order.owner_id == sniper.actor_id
                    && order.sku == sku
                    && order.side == OrderSide::Sell
                    && order.status != OrderStatus::Cancelled
            })
            .cloned();
        if listing.is_some() {
            break;
        }
    }
    let listing = listing.expect("sniper stack relist");
    assert!((1..=2).contains(&listing.qty));
    let price = listing.price_cents.expect("price");
    let net = price - world.seller_fee_cents(&sniper.actor_id, price);
    let prorated = mul_div_sat(basis, i64::try_from(listing.qty).unwrap_or(1), 5);
    assert!(
        net.saturating_mul(i64::try_from(listing.qty).unwrap_or(1)) >= prorated,
        "sniper partial relist must cover prorated basis"
    );
    assert!(
        price < basis,
        "sniper partial relist must not inherit whole-stack basis"
    );
    assert_bot_finance_invariants(&world);
}
