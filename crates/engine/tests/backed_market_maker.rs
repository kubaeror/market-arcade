//! Bounded ledger-backed Market Maker venue (Phase MM-2) integration tests.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::config::GameConfig;
use domain::enums::{Difficulty, LockKind, LockScope};
use domain::pricebook::{
    APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PriceBook, PriceBookCoverage, PriceBookEntry,
    PriceBookSource, SCHEMA_VERSION, SKINPORT_API_BASE, SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL,
    SourceEndpoint,
};
use engine::auto_buy::AutoBuyRuleRequest;
use engine::market::backed::{
    BACKED_MARKET_MAKER_SOURCE, MARKET_MAKER_ACTOR_ID, MARKET_MAKER_SEED_SOURCE,
    MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS, MarketMakerVenueStatus,
};
use engine::market::{Order, OrderSide};
use engine::vault::{
    CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, Promo, VIRTUAL_STOCK_SKU_THRESHOLD,
    sku_quote,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_000_000_000_000;

struct Fixture {
    catalog: Catalog,
    content: domain::content::ContentBundle,
    world: World,
}

fn repository_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn fixture_with(seed: u64, mutate: impl FnOnce(&mut GameConfig)) -> Fixture {
    let (base_catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog = base_catalog;
    let stack_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "sticker-34_stack")
        .or_else(|| catalog.skus.iter().find(|sku| sku.stackable))
        .cloned()
        .expect("stackable template");
    let unique_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "skin-24736fc09703_fn_normal")
        .or_else(|| {
            catalog
                .skus
                .iter()
                .filter(|sku| !sku.stackable && sku.wear.is_some())
                .min_by_key(|sku| sku.seed_price_cents)
        })
        .cloned()
        .expect("unique template");
    let mut index = 0usize;
    while catalog.skus.len() < VIRTUAL_STOCK_SKU_THRESHOLD + 7 {
        let mut sku = if index.is_multiple_of(2) {
            stack_template.clone()
        } else {
            unique_template.clone()
        };
        sku.id = format!("{}_{index}", sku.id);
        sku.market_hash_name = None;
        catalog.skus.push(sku);
        index += 1;
    }
    mutate(&mut content.config);
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, seed, T0)
        .expect("synthetic large world initializes");
    Fixture {
        catalog,
        content,
        world,
    }
}

fn default_fixture(seed: u64) -> Fixture {
    fixture_with(seed, |_| {})
}

fn full_production_fixture(seed: u64) -> Fixture {
    let catalog_text = std::fs::read_to_string(repository_data_dir().join("catalog.json"))
        .expect("read full catalog");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&repository_data_dir());
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, seed, T0)
        .expect("full production world initializes");
    Fixture {
        catalog,
        content,
        world,
    }
}

fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let profile = world.profile_mut(&id).expect("profile exists");
    profile.balances.market_cents = 1_000_000_000;
    profile.balances.vault_cents = 1_000_000_000;
    id
}

fn mm_open_orders(world: &World) -> Vec<&Order> {
    world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id == MARKET_MAKER_ACTOR_ID
                && order.status.is_open()
                && order.remaining_qty > 0
        })
        .collect()
}

fn mm_best_ask(world: &World, sku: &str) -> Option<i64> {
    mm_open_orders(world)
        .into_iter()
        .filter(|order| order.sku == sku && order.side == OrderSide::Sell)
        .filter_map(|order| order.price_cents)
        .min()
}

fn mm_best_bid(world: &World, sku: &str) -> Option<i64> {
    mm_open_orders(world)
        .into_iter()
        .filter(|order| order.sku == sku && order.side == OrderSide::Buy)
        .filter_map(|order| order.price_cents)
        .max()
}

fn mm_total_cash(world: &World) -> i64 {
    let summary = world.market_maker_summary();
    summary.cash_cents.saturating_add(summary.escrow_cash_cents)
}

fn mm_owned_stack_units(world: &World, sku: &str) -> u64 {
    let free: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum();
    let escrowed: u64 = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id == MARKET_MAKER_ACTOR_ID
                && order.status.is_open()
                && order.side == OrderSide::Sell
        })
        .flat_map(|order| order.escrow.stack_lots.iter())
        .filter(|lot| lot.sku == sku)
        .map(|lot| lot.qty)
        .sum();
    free.saturating_add(escrowed)
}

fn mm_inventory_snapshot(world: &World) -> (BTreeMap<String, u64>, BTreeSet<String>) {
    let mut stack_units = BTreeMap::new();
    for stack in world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID)
    {
        *stack_units.entry(stack.sku.clone()).or_insert(0u64) += stack.qty;
    }
    for order in world.market.orders.values().filter(|order| {
        order.owner_id == MARKET_MAKER_ACTOR_ID
            && order.status.is_open()
            && order.side == OrderSide::Sell
    }) {
        for lot in &order.escrow.stack_lots {
            *stack_units.entry(lot.sku.clone()).or_insert(0u64) += lot.qty;
        }
    }
    let instances = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == MARKET_MAKER_ACTOR_ID)
        .map(|instance| instance.id.clone())
        .collect();
    (stack_units, instances)
}

fn active_sku_with_quotes(fixture: &Fixture, stackable: bool) -> String {
    fixture
        .world
        .market_maker
        .active_skus
        .iter()
        .find(|sku| {
            fixture
                .catalog
                .skus
                .iter()
                .find(|entry| entry.id == **sku)
                .is_some_and(|entry| entry.stackable == stackable)
                && mm_best_ask(&fixture.world, sku).is_some()
                && mm_best_bid(&fixture.world, sku).is_some()
        })
        .cloned()
        .expect("active SKU with two-sided MM quotes")
}

fn assert_mm_invariants(world: &World) {
    world.validate_invariants().expect("world invariants");
    let summary = world.market_maker_summary();
    if !summary.seeded {
        return;
    }
    assert!(summary.enabled);
    assert!(summary.active_skus <= 128);
    assert!(summary.cash_cents >= 0);
    assert!(summary.escrow_cash_cents >= 0);
    assert!(summary.inventory_value_cents >= 0);
    let account = world
        .venue_accounts
        .accounts
        .get(MARKET_MAKER_ACTOR_ID)
        .expect("MM venue account");
    assert_eq!(
        account.market_cents,
        world.actor_cash(MARKET_MAKER_ACTOR_ID)
    );
    assert_eq!(account.vault_cents, 0);
    for order in mm_open_orders(world) {
        assert_eq!(order.owner_id, MARKET_MAKER_ACTOR_ID);
        match order.side {
            OrderSide::Buy => {
                let price = order.price_cents.unwrap_or(0);
                assert_eq!(
                    order.escrow.cash_cents,
                    price.saturating_mul(i64::try_from(order.remaining_qty).unwrap())
                );
            }
            OrderSide::Sell => {
                assert_eq!(order.escrow.units(), order.remaining_qty);
                for id in &order.escrow.instance_ids {
                    let instance = world.inventory.instances.get(id).expect("instance");
                    assert_eq!(instance.owner_id, MARKET_MAKER_ACTOR_ID);
                    assert_eq!(instance.escrow_order_id.as_deref(), Some(order.id.as_str()));
                }
            }
        }
    }
}

fn isolate_promo_schedule(world: &mut World) {
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world
        .rules
        .vault
        .intake
        .initial
        .clearance_candidate_days_of_supply = 1_000_000;
    world.mib.pending.clear();
}

fn mm_record_count(world: &World) -> usize {
    let instances = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == MARKET_MAKER_ACTOR_ID)
        .count();
    let stacks = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID)
        .count();
    let escrow_lots: usize = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id == MARKET_MAKER_ACTOR_ID
                && order.status.is_open()
                && order.side == OrderSide::Sell
        })
        .map(|order| order.escrow.stack_lots.len())
        .sum();
    instances.saturating_add(stacks).saturating_add(escrow_lots)
}

fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            sku,
            qty,
            price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            "test_house_topup",
            None,
            None,
        )
        .expect("mint house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
    let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
}

fn buy_vault_promo_stack(world: &mut World, profile: &str, sku: &str, qty: u64) -> (i64, i64) {
    let quote = sku_quote(world, sku, Some(profile)).expect("stack quote");
    let sale = quote.sale_cents;
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(qty),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX))),
        accept_changed: true,
    };
    let result = world
        .execute_checkout(profile, &request, world.world_time_ms)
        .expect("promo checkout");
    (result.total_cents, sale)
}

fn limit_order(side: &str, sku: &str, price: i64, qty: i64) -> engine::market::OrderRequest {
    engine::market::OrderRequest {
        kind: "limit".to_string(),
        side: side.to_string(),
        sku: sku.to_string(),
        price_cents: Some(price),
        qty,
        ..engine::market::OrderRequest::default()
    }
}

fn live_entry(name: &str, quantity: i64, median: i64) -> PriceBookEntry {
    PriceBookEntry {
        market_hash_name: name.to_string(),
        version: None,
        currency: CURRENCY.to_string(),
        quantity,
        availability: Availability::LiveListing,
        suggested_price_cents: Some(median / 2),
        min_price_cents: Some((median - 100).max(1)),
        median_price_cents: Some(median),
        mean_price_cents: Some(median),
        max_price_cents: Some(median + 100),
        updated_at: "2023-11-14T22:13:20Z".to_string(),
        history: None,
    }
}

fn pricebook(entries: Vec<PriceBookEntry>, version: &str, fetched_at: &str) -> PriceBook {
    let mut entries = entries;
    entries.sort_by(|a, b| {
        (a.market_hash_name.as_str(), a.version.as_deref())
            .cmp(&(b.market_hash_name.as_str(), b.version.as_deref()))
    });
    let coverage = PriceBookCoverage::compute(&entries);
    PriceBook {
        schema_version: SCHEMA_VERSION,
        pricebook_version: version.to_string(),
        game: GAME.to_string(),
        app_id: APP_ID,
        currency: CURRENCY.to_string(),
        price_unit: PRICE_UNIT.to_string(),
        fetched_at: fetched_at.to_string(),
        source: PriceBookSource {
            name: "Synthetic backed MM test book".to_string(),
            base_url: SKINPORT_API_BASE.to_string(),
            items: SourceEndpoint {
                url: SKINPORT_ITEMS_URL.to_string(),
                sha256: "1".repeat(64),
                row_count: entries.len() as u64,
            },
            history: SourceEndpoint {
                url: SKINPORT_HISTORY_URL.to_string(),
                sha256: "2".repeat(64),
                row_count: 0,
            },
            snapshot_sha256: "3".repeat(64),
            attribution: "Synthetic fixture for tests.".to_string(),
            caveats: "Test only.".to_string(),
        },
        coverage,
        entries,
    }
}

#[test]
fn curated_world_remains_unchanged_without_mm_actor_inventory_orders_or_state() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("curated world initializes");
    assert!(!world.vault_virtual_stock_enabled());
    assert!(!world.market_maker.seeded);
    assert!(!world.market_maker_summary().enabled);
    assert!(
        !world
            .venue_accounts
            .accounts
            .contains_key(MARKET_MAKER_ACTOR_ID)
    );
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == MARKET_MAKER_ACTOR_ID)
    );
    assert!(
        !world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID)
    );
    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == MARKET_MAKER_ACTOR_ID)
    );
    let value = world.to_snapshot_value().expect("snapshot");
    assert!(value.get("market_maker").is_none());
    world.validate_invariants().expect("invariants");
}

#[test]
fn large_mode_init_seeds_bounded_real_cash_inventory_and_executable_quotes() {
    let fixture = default_fixture(730);
    let world = &fixture.world;
    assert!(world.vault_virtual_stock_enabled());
    let summary = world.market_maker_summary();
    assert!(summary.enabled);
    assert!(summary.seeded);
    assert_eq!(summary.status, MarketMakerVenueStatus::Active);
    assert_eq!(summary.actor_id.as_deref(), Some(MARKET_MAKER_ACTOR_ID));
    assert_eq!(
        summary.active_skus,
        usize::from(world.rules.market_maker.max_active_skus)
    );
    assert_eq!(
        summary.initial_capital_cents,
        world.rules.market_maker.capital_cents
    );
    assert_eq!(
        summary.cash_cents.saturating_add(summary.escrow_cash_cents),
        world.rules.market_maker.capital_cents
    );
    assert!(summary.open_orders > 0);
    assert!(
        summary.open_orders
            <= usize::from(world.rules.market_maker.max_active_skus)
                * usize::from(world.rules.market_maker.levels_per_side)
                * 2
    );
    assert!(summary.inventory_basis_cents >= 0);
    assert!(summary.inventory_basis_cents <= world.rules.market_maker.max_inventory_value_cents);

    let active_set: BTreeSet<&str> = world
        .market_maker
        .active_skus
        .iter()
        .map(String::as_str)
        .collect();
    assert_eq!(active_set.len(), world.market_maker.active_skus.len());
    let mut has_stack = false;
    let mut has_unique_normal = false;
    for sku in &world.market_maker.active_skus {
        let meta = fixture
            .catalog
            .skus
            .iter()
            .find(|entry| entry.id == *sku)
            .expect("catalog sku");
        if meta.stackable {
            has_stack = true;
        } else {
            assert!(matches!(meta.edition.as_deref(), None | Some("normal")));
            has_unique_normal = true;
        }
        assert!(world.market.orders.values().any(|order| {
            order.owner_id == MARKET_MAKER_ACTOR_ID && order.sku == *sku && order.status.is_open()
        }));
    }
    assert!(has_stack && has_unique_normal);

    let (stack_units, unique_ids) = mm_inventory_snapshot(world);
    assert!(!stack_units.is_empty());
    for (sku, units) in &stack_units {
        assert!(
            *units > 0 && *units <= world.rules.market_maker.stack_units,
            "{sku}: {units}"
        );
    }
    assert!(!unique_ids.is_empty());
    for stack in world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID)
    {
        assert!(stack.qty > 0 && stack.qty <= world.rules.market_maker.stack_units);
        assert_eq!(stack.source, MARKET_MAKER_SEED_SOURCE);
        assert!(stack.unlock_at_ms.is_none());
    }
    for order in mm_open_orders(world) {
        for lot in &order.escrow.stack_lots {
            assert_eq!(lot.origin_source, MARKET_MAKER_SEED_SOURCE);
        }
    }
    let mm_instances: Vec<_> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == MARKET_MAKER_ACTOR_ID)
        .collect();
    assert!(!mm_instances.is_empty());
    let mut per_sku = BTreeMap::new();
    for instance in &mm_instances {
        *per_sku.entry(instance.sku.as_str()).or_insert(0u64) += 1;
        assert_eq!(instance.source, MARKET_MAKER_SEED_SOURCE);
        assert!(instance.float_micro >= 0 && instance.float_micro <= 1_000_000);
        assert!(instance.pattern_seed.is_some());
    }
    for count in per_sku.values() {
        assert!(*count <= world.rules.market_maker.unique_units_per_side);
    }

    for order in mm_open_orders(world) {
        let view = engine::market::order_view(order);
        assert_eq!(view.owner_kind, "market_maker");
        assert!(view.is_market_maker);
        assert!(order.price_cents.unwrap_or(0) > 0);
        assert!(order.remaining_qty > 0);
        let book = world.order_book(&order.sku, None, 20).expect("book");
        let levels = match order.side {
            OrderSide::Buy => &book.bids,
            OrderSide::Sell => &book.asks,
        };
        let level = levels
            .iter()
            .find(|level| Some(level.price_cents) == order.price_cents)
            .expect("MM order visible in aggregated book");
        assert!(level.market_maker_qty >= order.remaining_qty);
        assert!(level.market_maker_order_count >= 1);
    }
    assert!(
        mm_open_orders(world)
            .iter()
            .all(|order| order.side != OrderSide::Buy
                || mm_best_ask(world, &order.sku)
                    .is_none_or(|ask| order.price_cents.unwrap_or(0) < ask))
    );
    // All asks are backed by real escrowed inventory; all bids by real cash.
    assert_mm_invariants(world);
    let encoded =
        serde_json::to_vec(&world.to_snapshot_value().expect("snapshot")).expect("encode");
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "backed MM snapshot must stay below 32 MB, got {}",
        encoded.len()
    );
    assert_eq!(
        world.market_maker_summary().status,
        MarketMakerVenueStatus::Active
    );
    let _ = (
        BACKED_MARKET_MAKER_SOURCE,
        MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS,
    );
}

#[test]
fn full_production_catalog_backed_init_is_bounded_compact_and_fast_enough() {
    let started = Instant::now();
    let fixture = full_production_fixture(730);
    let init_ms = started.elapsed().as_millis();
    let world = &fixture.world;
    assert!(world.vault_virtual_stock_enabled());
    let summary = world.market_maker_summary();
    assert!(summary.enabled && summary.seeded);
    assert!(summary.active_skus <= 32);
    assert!(summary.open_orders <= 128);
    let active_orders: BTreeSet<&String> = mm_open_orders(world)
        .iter()
        .map(|order| &order.sku)
        .collect();
    assert!(!active_orders.is_empty());
    assert!(world.market.skus.len() <= summary.active_skus + 64);
    assert!(world.inventory.instances.len() + world.inventory.stacks.len() < 1_000);
    assert_mm_invariants(world);
    let encoded =
        serde_json::to_vec(&world.to_snapshot_value().expect("snapshot")).expect("encode");
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "full production snapshot must stay under 32 MB, got {}",
        encoded.len()
    );
    let mut world = world.clone();
    let tick_started = Instant::now();
    world.advance_ticks(4);
    let tick_ms = tick_started.elapsed().as_millis();
    eprintln!(
        "backed MM full production: init_ms={init_ms} snap_bytes={} tick4_ms={tick_ms}",
        encoded.len()
    );
    assert!(
        tick_ms < 30_000,
        "4 ticks should stay bounded, took {tick_ms}ms"
    );
    assert_mm_invariants(&world);
}

#[test]
fn player_buy_and_sell_hit_mm_quotes_with_real_wallet_item_tape_fee_accounting() {
    let mut fixture = default_fixture(731);
    let profile = funded_profile(&mut fixture.world, "MM Counterparty");
    let sku = active_sku_with_quotes(&fixture, true);
    let world = &mut fixture.world;
    let ask = mm_best_ask(world, &sku).expect("MM ask");
    let mm_cash_before = mm_total_cash(world);
    let mm_stack_qty_before = mm_owned_stack_units(world, &sku);
    let profile_cash_before = world.profile(&profile).unwrap().balances.market_cents;
    let tape_before = world.tape.entries.len();
    let buy_request = engine::market::OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: sku.clone(),
        price_cents: Some(ask),
        qty: 2,
        ..engine::market::OrderRequest::default()
    };
    let buy = world
        .place_order(&profile, &buy_request, world.world_time_ms)
        .expect("player buy hits MM ask");
    assert_eq!(buy.trades.len(), 1);
    let trade = &buy.trades[0];
    assert_eq!(trade.buyer_id, profile);
    assert_eq!(trade.seller_id, MARKET_MAKER_ACTOR_ID);
    assert_eq!(trade.qty, 2);
    assert_eq!(trade.unit_price_cents, ask);
    assert_eq!(trade.gross_cents, ask * 2);
    let expected_fee = world.seller_fee_cents(MARKET_MAKER_ACTOR_ID, trade.gross_cents);
    assert!(expected_fee > 0);
    assert_eq!(trade.fee_cents, expected_fee);
    assert_eq!(world.tape.entries.len(), tape_before + 1);
    let entry = world.tape.entries.last().unwrap();
    assert_eq!(entry.buyer_id, profile);
    assert_eq!(entry.seller_id, MARKET_MAKER_ACTOR_ID);
    assert_eq!(entry.fee_cents, expected_fee);
    assert_eq!(
        world.profile(&profile).unwrap().balances.market_cents,
        profile_cash_before - ask * 2
    );
    assert_eq!(
        mm_total_cash(world),
        mm_cash_before + ask * 2 - expected_fee
    );
    let mm_stack_qty_after = mm_owned_stack_units(world, &sku);
    assert_eq!(mm_stack_qty_after, mm_stack_qty_before - 2);
    let bought_stack = world
        .owned_stacks(&profile)
        .into_iter()
        .find(|stack| stack.sku == sku)
        .expect("player receives stack");
    assert_eq!(bought_stack.qty, 2);
    assert_eq!(bought_stack.source, "market");
    assert_eq!(
        bought_stack.unlock_at_ms,
        Some(world.purchase_unlock_at_ms())
    );
    let state = world.market.skus.get(&sku).expect("sku state");
    assert_eq!(state.last_price_cents, Some(ask));
    assert_eq!(state.volume_qty, 2);
    assert!(world.market_maker.last_requote_tick > 0);
    assert!(
        mm_open_orders(world)
            .iter()
            .all(|order| order.escrow.cash_cents >= 0)
    );
    assert_mm_invariants(world);

    // Sell into the MM bid with an unlocked stack.
    world
        .mint_stack(&profile, &sku, 1, 10, "test", None, None)
        .expect("mint unlocked test stack");
    let bid = mm_best_bid(world, &sku).expect("MM bid after requote");
    let mm_cash_before_sell = mm_total_cash(world);
    let mm_units_before_sell = mm_owned_stack_units(world, &sku);
    let profile_cash_before_sell = world.profile(&profile).unwrap().balances.market_cents;
    let sell_request = engine::market::OrderRequest {
        kind: "limit".to_string(),
        side: "sell".to_string(),
        sku: sku.clone(),
        price_cents: Some(bid),
        qty: 1,
        ..engine::market::OrderRequest::default()
    };
    let sell = world
        .place_order(&profile, &sell_request, world.world_time_ms)
        .expect("player sell hits MM bid");
    assert_eq!(sell.trades.len(), 1);
    let sell_trade = &sell.trades[0];
    assert_eq!(sell_trade.buyer_id, MARKET_MAKER_ACTOR_ID);
    assert_eq!(sell_trade.seller_id, profile);
    let profile_fee = world.seller_fee_cents(&profile, sell_trade.gross_cents);
    assert_eq!(sell_trade.fee_cents, profile_fee);
    assert_eq!(
        world.tape.entries.last().unwrap().buyer_id,
        MARKET_MAKER_ACTOR_ID
    );
    assert_eq!(
        world.profile(&profile).unwrap().balances.market_cents,
        profile_cash_before_sell + bid - profile_fee
    );
    assert_eq!(mm_total_cash(world), mm_cash_before_sell - bid);
    let mm_owned_qty_after = mm_owned_stack_units(world, &sku);
    assert_eq!(mm_owned_qty_after, mm_units_before_sell + 1);
    assert_mm_invariants(world);
}

#[test]
fn player_buy_of_unique_ask_transfers_real_instance_with_trade_lock() {
    let mut fixture = default_fixture(732);
    let profile = funded_profile(&mut fixture.world, "Unique Buyer");
    let sku = active_sku_with_quotes(&fixture, false);
    let world = &mut fixture.world;
    let ask = mm_best_ask(world, &sku).expect("MM unique ask");
    let mm_instances_before = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == MARKET_MAKER_ACTOR_ID && instance.sku == sku)
        .count();
    let request = engine::market::OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: sku.clone(),
        price_cents: Some(ask),
        qty: 1,
        ..engine::market::OrderRequest::default()
    };
    let outcome = world
        .place_order(&profile, &request, world.world_time_ms)
        .expect("buy unique from MM");
    assert_eq!(outcome.trades.len(), 1);
    let entry = world.tape.entries.last().unwrap();
    assert_eq!(entry.seller_id, MARKET_MAKER_ACTOR_ID);
    let bought = world
        .owned_instances(&profile)
        .into_iter()
        .find(|instance| instance.sku == sku)
        .expect("player unique instance");
    assert_eq!(bought.owner_id, profile);
    assert_eq!(bought.source, "market");
    assert!(bought.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    let mm_instances_after = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == MARKET_MAKER_ACTOR_ID && instance.sku == sku)
        .count();
    assert_eq!(mm_instances_after, mm_instances_before - 1);
    assert_mm_invariants(world);
}

#[test]
fn auto_buy_fill_against_mm_ask_raises_requote_pending_and_forces_requote() {
    let mut fixture = fixture_with(752, |config| {
        config.market_maker.requote_interval_ticks = 5;
        config.market_maker.quote_ttl_ticks = 50;
        config.market_maker.levels_per_side = 1;
        config.market_maker.max_active_skus = 4;
    });
    let buyer = funded_profile(&mut fixture.world, "Auto-buy Sniper");
    let sku = active_sku_with_quotes(&fixture, true);
    let world = &mut fixture.world;
    // Isolate from bots so only the auto-buy fill can touch MM quotes.
    world.bots.initialized = true;
    world.bots.bots.clear();
    let ask = mm_best_ask(world, &sku).expect("MM ask");
    let quote_ids_before = world.market_maker.quote_order_ids.clone();
    let last_requote_before = world.market_maker.last_requote_tick;
    assert!(!world.market_maker.requote_pending);
    world
        .create_auto_buy_rule(
            &buyer,
            &AutoBuyRuleRequest {
                label: "MM ask sniper".into(),
                enabled: true,
                sku: Some(sku),
                max_unit_price_cents: ask,
                budget_cents: ask,
                total_qty: 1,
                max_qty_per_fill: 1,
                ..AutoBuyRuleRequest::default()
            },
        )
        .expect("create rule");

    world.advance_ticks(1);
    let rules = world.auto_buy_rules(&buyer).expect("rules");
    assert_eq!(rules.len(), 1);
    assert_eq!(
        rules[0].rule.filled_qty, 1,
        "auto-buy fills against the backed MM ask"
    );
    assert_eq!(rules[0].rule.trigger_count, 1);
    // The auto-buy hook runs after the MM requote inside the tick, so the
    // post-trade hook arms a deferred requote instead of repricing mid-tick.
    assert!(
        world.market_maker.requote_pending,
        "fill touching the MM must raise requote_pending"
    );
    assert_eq!(
        world.market_maker.quote_order_ids, quote_ids_before,
        "quotes stay untouched until the next tick"
    );

    // The next tick honors requote_pending immediately despite interval 5
    // and the long TTL, replacing the MM quotes instead of waiting.
    world.advance_ticks(1);
    assert!(!world.market_maker.requote_pending);
    assert_ne!(
        world.market_maker.quote_order_ids, quote_ids_before,
        "MM requotes on the next tick after an auto-buy fill"
    );
    assert!(world.market_maker.last_requote_tick > last_requote_before);
    assert_mm_invariants(world);
}

#[test]
fn requote_ticks_cancel_replace_deterministically_and_respect_interval_and_ttl() {
    let mut first = default_fixture(733);
    let mut second = default_fixture(733);
    assert_eq!(
        first.world.to_snapshot_value().expect("snapshot"),
        second.world.to_snapshot_value().expect("snapshot"),
        "init deterministic"
    );
    let old_ids: Vec<String> = first.world.market_maker.quote_order_ids.clone();
    assert!(!old_ids.is_empty());
    let old_prices: Vec<(i64, OrderSide)> = mm_open_orders(&first.world)
        .into_iter()
        .map(|order| (order.price_cents.unwrap(), order.side))
        .collect();
    first.world.advance_ticks(1);
    second.world.advance_ticks(1);
    assert_eq!(
        first.world.to_snapshot_value().expect("snapshot"),
        second.world.to_snapshot_value().expect("snapshot"),
        "tick requote deterministic"
    );
    let new_ids = first.world.market_maker.quote_order_ids.clone();
    assert!(!new_ids.is_empty());
    assert!(new_ids.iter().all(|id| !old_ids.contains(id)));
    for old_id in &old_ids {
        let order = first
            .world
            .market
            .orders
            .get(old_id)
            .expect("old order retained in history");
        assert!(
            order.status.is_terminal(),
            "old quote must be cancelled/replaced"
        );
    }
    assert!(!mm_open_orders(&first.world).is_empty());
    let _ = old_prices;
    assert_mm_invariants(&first.world);

    // interval > 1: no requote on the first tick, requote on the due tick.
    let mut slow = fixture_with(734, |config| {
        config.market_maker.requote_interval_ticks = 3;
        config.market_maker.quote_ttl_ticks = 6;
        config.market_maker.levels_per_side = 1;
        config.market_maker.max_active_skus = 4;
    });
    let ids_before = slow.world.market_maker.quote_order_ids.clone();
    let last_before = slow.world.market_maker.last_requote_tick;
    slow.world.advance_ticks(1);
    assert_eq!(slow.world.market_maker.quote_order_ids, ids_before);
    assert_eq!(slow.world.market_maker.last_requote_tick, last_before);
    slow.world.advance_ticks(3);
    assert_ne!(slow.world.market_maker.quote_order_ids, ids_before);
    assert!(slow.world.market_maker.last_requote_tick > last_before);
    assert_mm_invariants(&slow.world);

    // TTL shorter than the requote interval forces an early refresh (stale
    // quotes never outlive their TTL).
    let mut ttl = fixture_with(741, |config| {
        config.market_maker.requote_interval_ticks = 5;
        config.market_maker.quote_ttl_ticks = 2;
        config.market_maker.levels_per_side = 1;
        config.market_maker.max_active_skus = 4;
    });
    let ids_before = ttl.world.market_maker.quote_order_ids.clone();
    ttl.world.advance_ticks(1);
    assert_eq!(ttl.world.market_maker.quote_order_ids, ids_before);
    ttl.world.advance_ticks(1);
    assert_ne!(ttl.world.market_maker.quote_order_ids, ids_before);
    assert_mm_invariants(&ttl.world);
}

#[test]
fn mm_self_match_is_skipped_while_bots_can_match_mm_quotes() {
    let mut fixture = default_fixture(735);
    let sku = active_sku_with_quotes(&fixture, true);
    let world = &mut fixture.world;
    let ask = mm_best_ask(world, &sku).expect("MM ask");
    let bid = mm_best_bid(world, &sku).expect("MM bid");
    assert!(bid < ask);
    // Same-owner matching simulation skips the venue's own resting orders.
    let sim = engine::market::matching::simulate_match(
        &world.market,
        &sku,
        OrderSide::Sell,
        MARKET_MAKER_ACTOR_ID,
        None,
        1,
    );
    assert!(sim.fills.is_empty());
    assert!(sim.skipped_own);

    // A bot actor can hit the backed MM ask through normal matching.
    world
        .venue_accounts
        .accounts
        .entry("bot_test_backed_mm".to_string())
        .or_insert(engine::venues::ActorVenueAccount {
            market_cents: 1_000_000,
            vault_cents: 0,
        });
    world
        .market
        .actor_cash
        .insert("bot_test_backed_mm".to_string(), 1_000_000);
    let tape_before = world.tape.entries.len();
    let request = engine::market::OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: sku.clone(),
        price_cents: Some(ask),
        qty: 1,
        ..engine::market::OrderRequest::default()
    };
    let outcome = world
        .place_order("bot_test_backed_mm", &request, world.world_time_ms)
        .expect("bot hits MM ask");
    assert_eq!(outcome.trades.len(), 1);
    assert_eq!(outcome.trades[0].buyer_id, "bot_test_backed_mm");
    assert_eq!(outcome.trades[0].seller_id, MARKET_MAKER_ACTOR_ID);
    assert_eq!(world.tape.entries.len(), tape_before + 1);
    assert!(
        !world
            .tape
            .entries
            .iter()
            .any(|entry| entry.buyer_id == entry.seller_id)
    );
    assert_mm_invariants(world);
}

#[test]
fn exposure_caps_drawdown_and_reserve_breakers_pull_quotes_and_expose_status() {
    let capped = fixture_with(736, |config| {
        config.market_maker.max_inventory_value_cents = 2_000;
        config.market_maker.category_exposure_cents = 800;
        config.market_maker.max_active_skus = 8;
        config.market_maker.levels_per_side = 2;
        config.market_maker.capital_cents = 2_000_000;
        config.market_maker.min_reserve_cents = 100_000;
    });
    let world = &capped.world;
    let summary = world.market_maker_summary();
    assert!(summary.enabled && summary.seeded);
    assert!(summary.inventory_basis_cents <= 2_000);
    let mut category_basis: BTreeMap<String, i64> = BTreeMap::new();
    for stack in world.owned_stacks(MARKET_MAKER_ACTOR_ID) {
        let category = capped
            .catalog
            .skus
            .iter()
            .find(|sku| sku.id == stack.sku)
            .map_or("?", |sku| sku.category.as_str());
        *category_basis.entry(category.to_string()).or_insert(0) += stack.cost_basis_total_cents;
    }
    for instance in world.owned_instances(MARKET_MAKER_ACTOR_ID) {
        let category = capped
            .catalog
            .skus
            .iter()
            .find(|sku| sku.id == instance.sku)
            .map_or("?", |sku| sku.category.as_str());
        *category_basis.entry(category.to_string()).or_insert(0) += instance.cost_basis_cents;
    }
    assert!(
        category_basis.values().all(|basis| *basis <= 800),
        "category basis within cap: {category_basis:?}"
    );
    assert!(summary.exposure_cents <= 2_000);
    assert!(
        summary.category_max_exposure_cents <= 800,
        "category exposure including buy escrow within cap: {}",
        summary.category_max_exposure_cents
    );
    assert_mm_invariants(world);

    let mut drawdown = default_fixture(737);
    let capital = drawdown.world.rules.market_maker.capital_cents;
    drawdown
        .world
        .adjust_actor_cash(MARKET_MAKER_ACTOR_ID, -(capital * 2 / 5));
    let ids_before = drawdown.world.market_maker.quote_order_ids.clone();
    drawdown.world.advance_ticks(1);
    let summary = drawdown.world.market_maker_summary();
    assert_eq!(summary.status, MarketMakerVenueStatus::HaltedDrawdown);
    assert!(
        summary.drawdown_bps
            >= i64::try_from(drawdown.world.rules.market_maker.max_drawdown_bps).unwrap()
    );
    assert_eq!(summary.open_orders, 0);
    assert!(mm_open_orders(&drawdown.world).is_empty());
    for id in &ids_before {
        let order = drawdown.world.market.orders.get(id).expect("order history");
        assert!(order.status.is_terminal());
    }
    drawdown.world.advance_ticks(2);
    assert!(mm_open_orders(&drawdown.world).is_empty());
    assert_eq!(
        drawdown.world.market_maker_summary().status,
        MarketMakerVenueStatus::HaltedDrawdown
    );
    assert_mm_invariants(&drawdown.world);

    let mut reserve = fixture_with(738, |config| {
        config.market_maker.min_reserve_cents = 40_000_000;
    });
    let available = reserve.world.actor_cash(MARKET_MAKER_ACTOR_ID);
    reserve
        .world
        .adjust_actor_cash(MARKET_MAKER_ACTOR_ID, -(available - 39_000_000));
    reserve.world.advance_ticks(1);
    let summary = reserve.world.market_maker_summary();
    assert_eq!(summary.status, MarketMakerVenueStatus::ReserveBreach);
    assert!(summary.cash_cents < 40_000_000);
    assert!(mm_open_orders(&reserve.world).is_empty());
    assert_mm_invariants(&reserve.world);
}

#[test]
fn pricebook_rotation_restart_and_catchup_reconcile_without_remint_or_double_escrow() {
    let mut fixture = fixture_with(739, |config| {
        config.market_maker.max_active_skus = 8;
        config.market_maker.levels_per_side = 2;
    });
    let sku = active_sku_with_quotes(&fixture, true);
    let meta = fixture
        .catalog
        .skus
        .iter()
        .find(|entry| entry.id == sku)
        .cloned()
        .expect("active sku meta");
    let name = meta.market_hash_name.expect("market hash name");
    let inventory_before = mm_inventory_snapshot(&fixture.world);
    let inventory_basis_before = fixture.world.market_maker_summary().inventory_basis_cents;
    let ids_before = fixture.world.market_maker.quote_order_ids.clone();
    let old_best_ask = mm_best_ask(&fixture.world, &sku).expect("ask");
    let seed_price = fixture.world.market.seeds[&sku].seed_price_cents.max(1);
    let new_median = (seed_price * 3).max(100);
    let book1 = pricebook(
        vec![live_entry(&name, 10, new_median)],
        "1.0.0",
        "2026-12-22T00:00:00Z",
    );
    let outcome = fixture
        .world
        .apply_pricebook(&book1, &"a".repeat(64))
        .expect("apply pricebook");
    assert!(outcome.is_applied());
    assert_eq!(
        fixture.world.market.seeds[&sku].seed_price_cents,
        new_median
    );
    let inventory_after = mm_inventory_snapshot(&fixture.world);
    assert_eq!(
        inventory_after, inventory_before,
        "no re-mint/duplicate inventory"
    );
    assert_eq!(
        fixture.world.market_maker_summary().inventory_basis_cents,
        inventory_basis_before
    );
    let ids_after = fixture.world.market_maker.quote_order_ids.clone();
    assert_ne!(ids_after, ids_before);
    for id in &ids_before {
        assert!(
            fixture
                .world
                .market
                .orders
                .get(id)
                .expect("old order")
                .status
                .is_terminal()
        );
    }
    let new_best_ask = mm_best_ask(&fixture.world, &sku).expect("new ask");
    assert!(
        new_best_ask > old_best_ask,
        "quote reprices around rotated reference"
    );
    assert_mm_invariants(&fixture.world);

    // Re-applying the same artifact is an unchanged no-op.
    let ids_stable = fixture.world.market_maker.quote_order_ids.clone();
    let unchanged = fixture
        .world
        .apply_pricebook(&book1, &"a".repeat(64))
        .expect("same pricebook");
    assert!(!unchanged.is_applied());
    assert_eq!(fixture.world.market_maker.quote_order_ids, ids_stable);

    // Tier rotation (finite tier 0) keeps inventory/cash and requotes safely.
    let book2 = pricebook(
        vec![live_entry(&name, 1, new_median * 2)],
        "1.0.0",
        "2026-12-23T00:00:00Z",
    );
    let outcome2 = fixture
        .world
        .apply_pricebook(&book2, &"b".repeat(64))
        .expect("apply rotated pricebook");
    assert!(outcome2.is_applied());
    assert_eq!(
        fixture.world.market.seeds[&sku].seed_price_cents,
        new_median * 2
    );
    assert_eq!(mm_inventory_snapshot(&fixture.world), inventory_before);
    assert!(mm_best_ask(&fixture.world, &sku).expect("ask") > new_best_ask);
    assert_mm_invariants(&fixture.world);

    // Snapshot -> decode -> hydrate -> ticks equals original (restart/catch-up).
    let snapshot = fixture.world.to_snapshot_value().expect("snapshot");
    let mut loaded = World::from_snapshot_value(snapshot).expect("decode snapshot");
    loaded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate snapshot");
    assert_eq!(loaded.market_maker, fixture.world.market_maker);
    assert_eq!(
        loaded.market_maker_summary().active_skus,
        fixture.world.market_maker_summary().active_skus
    );
    assert_eq!(
        loaded.market_maker_summary().inventory_basis_cents,
        fixture.world.market_maker_summary().inventory_basis_cents
    );
    assert_eq!(
        loaded.venue_accounts.accounts.get(MARKET_MAKER_ACTOR_ID),
        fixture
            .world
            .venue_accounts
            .accounts
            .get(MARKET_MAKER_ACTOR_ID)
    );
    // Hydration is idempotent and does not duplicate inventory or quotes.
    let once = loaded.clone();
    loaded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate again");
    assert_eq!(loaded, once);
    let mut original = fixture.world.clone();
    original.advance_ticks(2);
    loaded.advance_ticks(2);
    assert_eq!(
        original.to_snapshot_value().expect("original snapshot"),
        loaded.to_snapshot_value().expect("loaded snapshot"),
        "restart/catch-up tick parity"
    );
    assert_mm_invariants(&original);
    let _ = fixture.content;
}

#[test]
fn backed_venue_never_mints_free_money_or_touches_credit_auctions_and_seeds_once() {
    let mut fixture = default_fixture(740);
    let sku = active_sku_with_quotes(&fixture, true);
    let world = &mut fixture.world;
    let summary = world.market_maker_summary();
    let app = world.rules.market_maker.capital_cents;
    assert_eq!(summary.initial_capital_cents, app);
    assert_eq!(summary.cash_cents + summary.escrow_cash_cents, app);
    assert!(!world.credit.accounts.contains_key(MARKET_MAKER_ACTOR_ID));
    assert!(
        world
            .lots
            .lots
            .values()
            .all(|lot| lot.owner_id != MARKET_MAKER_ACTOR_ID)
    );
    assert!(!world.vault.stock_units.contains_key(MARKET_MAKER_ACTOR_ID));
    // Re-hydration is not a faucet.
    let inventory_count = world.inventory.instances.len() + world.inventory.stacks.len();
    world.hydrate_market_maker().expect("hydrate again");
    world.hydrate_market_maker().expect("hydrate again");
    assert_eq!(
        world.inventory.instances.len() + world.inventory.stacks.len(),
        inventory_count
    );
    assert_eq!(
        world.market_maker_summary().cash_cents + world.market_maker_summary().escrow_cash_cents,
        app
    );
    assert_eq!(world.market_maker_summary().initial_capital_cents, app);

    // Vault buyback quotes never exceed the executable MM ask for active
    // stackables (no buy-from-MM then sell-to-Vault free-money loop).
    let profile = funded_profile(world, "No Free Money");
    for sku in world.market_maker.active_skus.clone() {
        let Some(ask) = mm_best_ask(world, &sku) else {
            continue;
        };
        if !world.sku_is_stackable(&sku) {
            continue;
        }
        let Ok(quote) = sku_quote(world, &sku, Some(&profile)) else {
            continue;
        };
        if let Some(buyback) = quote.buyback_cents {
            assert!(
                buyback <= ask,
                "buyback {buyback} exceeds MM ask {ask} for {sku}"
            );
        }
    }
    // Buying from MM and then selling into the MM bid (the only counterparty)
    // is zero-sum minus fees; MM equity never creates cash and stays finite.
    let ask = mm_best_ask(world, &sku).expect("ask");
    let profile_cash_before = world.profile(&profile).unwrap().balances.market_cents;
    let mm_cash_before = mm_total_cash(world);
    let buy = world
        .place_order(
            &profile,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(ask),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("buy from MM");
    let gross = buy.trades[0].gross_cents;
    let fee = buy.trades[0].fee_cents;
    assert_eq!(
        world.profile(&profile).unwrap().balances.market_cents,
        profile_cash_before - gross
    );
    assert_eq!(mm_total_cash(world), mm_cash_before + gross - fee);
    assert!(world.actor_cash(MARKET_MAKER_ACTOR_ID) >= 0);
    // Backed MM never participates in credit, auctions/lots, Vault buyback or
    // promo-funded external inflows beyond its one-time configured capital.
    world.advance_ticks(2);
    assert!(!world.credit.accounts.contains_key(MARKET_MAKER_ACTOR_ID));
    assert!(
        world
            .venue_accounts
            .accounts
            .get(MARKET_MAKER_ACTOR_ID)
            .is_some_and(|account| account.vault_cents == 0)
    );
    assert!(world.lots.lots.values().all(|lot| {
        lot.owner_id != MARKET_MAKER_ACTOR_ID
            && lot
                .bids
                .iter()
                .all(|bid| bid.bidder_id != MARKET_MAKER_ACTOR_ID)
    }));
    assert!(
        world
            .wanted
            .ads
            .values()
            .all(|ad| ad.poster_id != MARKET_MAKER_ACTOR_ID)
    );
    assert!(world.exchange.offers.values().all(|offer| {
        offer.profile_id != MARKET_MAKER_ACTOR_ID && offer.partner_actor != MARKET_MAKER_ACTOR_ID
    }));
    assert_eq!(world.market_maker_summary().initial_capital_cents, app);
    assert_mm_invariants(world);
}

#[test]
fn backed_disabled_full_world_seeds_no_actor_inventory_orders_or_state() {
    let mut fixture = fixture_with(744, |config| {
        config.market_maker.backed_enabled = false;
        config.market_maker.max_active_skus = 4;
    });
    let world = &fixture.world;
    assert!(world.vault_virtual_stock_enabled());
    let summary = world.market_maker_summary();
    assert!(!summary.enabled);
    assert!(!summary.seeded);
    assert_eq!(summary.status, MarketMakerVenueStatus::Disabled);
    assert_eq!(summary.active_skus, 0);
    assert_eq!(summary.open_orders, 0);
    assert!(
        !world
            .venue_accounts
            .accounts
            .contains_key(MARKET_MAKER_ACTOR_ID)
    );
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == MARKET_MAKER_ACTOR_ID)
    );
    assert!(
        !world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID)
    );
    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == MARKET_MAKER_ACTOR_ID)
    );
    let value = world.to_snapshot_value().expect("snapshot");
    assert!(value.get("market_maker").is_none());
    assert_mm_invariants(world);

    let mut world = fixture.world;
    world.hydrate_market_maker().expect("hydrate no-op");
    world.advance_ticks(2);
    assert!(!world.market_maker.seeded);
    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == MARKET_MAKER_ACTOR_ID)
    );
    assert_mm_invariants(&world);
    let _ = &mut fixture.content;
}

#[test]
fn external_book_clamping_keeps_mm_non_crossing_against_player_orders() {
    let mut fixture = fixture_with(745, |config| {
        config.market_maker.max_active_skus = 4;
        config.market_maker.levels_per_side = 2;
    });
    isolate_promo_schedule(&mut fixture.world);
    let profile = funded_profile(&mut fixture.world, "External Book");
    let sku = active_sku_with_quotes(&fixture, true);
    let world = &mut fixture.world;
    let old_bid = mm_best_bid(world, &sku).expect("MM bid");
    let old_ask = mm_best_ask(world, &sku).expect("MM ask");
    // Resting external orders sitting between/at the current MM levels,
    // placed without crossing the existing opposite side.
    world
        .mint_stack(&profile, &sku, 1, 10, "test", None, None)
        .expect("mint external stack");
    let tape_before = world.tape.entries.len();
    let ask_order = world
        .place_order(
            &profile,
            &limit_order("sell", &sku, old_ask, 1),
            world.world_time_ms,
        )
        .expect("external ask");
    assert!(ask_order.trades.is_empty());
    let bid_order = world
        .place_order(
            &profile,
            &limit_order("buy", &sku, old_bid, 1),
            world.world_time_ms,
        )
        .expect("external bid");
    assert!(bid_order.trades.is_empty());
    assert_eq!(world.tape.entries.len(), tape_before);
    let external_ask_id = ask_order.order.id.clone();
    let external_bid_id = bid_order.order.id.clone();

    // Shock FVM sharply up and down across requotes; MM quotes must stay
    // outside the resting external book without crossing or taking it.
    for fvm in [old_ask.saturating_mul(10).max(1_000), 1] {
        let state = world.market.ensure_state(&sku).expect("state");
        state.fvm_cents = fvm;
        state.fvm_tick_start_cents = fvm;
        world
            .requote_market_maker(world.world_time_ms, true)
            .expect("requote");
        let external_bid = world.market.orders[&external_bid_id].price_cents.unwrap();
        let external_ask = world.market.orders[&external_ask_id].price_cents.unwrap();
        assert!(world.market.orders[&external_bid_id].status.is_open());
        assert!(world.market.orders[&external_ask_id].status.is_open());
        for mm in mm_open_orders(world) {
            if mm.sku != sku {
                continue;
            }
            let price = mm.price_cents.unwrap();
            match mm.side {
                OrderSide::Buy => assert!(
                    price < external_ask,
                    "MM bid {price} crossed external ask {external_ask}"
                ),
                OrderSide::Sell => assert!(
                    price > external_bid,
                    "MM ask {price} crossed external bid {external_bid}"
                ),
            }
        }
        // Also assert no MM order crosses any opposite external order.
        for mm in mm_open_orders(world) {
            let price = mm.price_cents.unwrap();
            for other in world.market.orders.values().filter(|order| {
                order.owner_id != MARKET_MAKER_ACTOR_ID
                    && order.status.is_open()
                    && order.sku == mm.sku
                    && order.side != mm.side
            }) {
                let other_price = other.price_cents.unwrap();
                match mm.side {
                    OrderSide::Buy => assert!(price < other_price),
                    OrderSide::Sell => assert!(price > other_price),
                }
            }
        }
        assert_mm_invariants(world);
    }
    assert_eq!(
        world.tape.entries.len(),
        tape_before,
        "requotes did not trade"
    );
}

#[test]
fn corrupted_mm_invariants_and_stray_or_inactive_orders_are_rejected_and_cleaned() {
    let fixture = fixture_with(746, |config| {
        config.market_maker.max_active_skus = 4;
        config.market_maker.levels_per_side = 1;
    });
    assert_mm_invariants(&fixture.world);

    let mut bad_actor = fixture.world.clone();
    bad_actor.market_maker.actor_id = "evil_mm_actor".to_string();
    let err = bad_actor.validate_invariants().unwrap_err().to_string();
    assert!(err.contains("actor id"), "{err}");

    let mut bad_buy = fixture.world.clone();
    let buy_id = mm_open_orders(&bad_buy)
        .into_iter()
        .find(|order| order.side == OrderSide::Buy)
        .expect("MM buy order")
        .id
        .clone();
    bad_buy
        .market
        .orders
        .get_mut(&buy_id)
        .expect("buy order")
        .escrow
        .cash_cents = 0;
    let err = bad_buy.validate_invariants().unwrap_err().to_string();
    assert!(
        err.contains("cash escrow") || err.contains("fully backed"),
        "{err}"
    );

    let mut bad_sell = fixture.world.clone();
    let sell_id = mm_open_orders(&bad_sell)
        .into_iter()
        .find(|order| order.side == OrderSide::Sell)
        .expect("MM sell order")
        .id
        .clone();
    {
        let order = bad_sell
            .market
            .orders
            .get_mut(&sell_id)
            .expect("sell order");
        order.escrow.instance_ids.clear();
        order.escrow.stack_lots.clear();
    }
    let err = bad_sell.validate_invariants().unwrap_err().to_string();
    assert!(
        err.contains("item escrow") || err.contains("fully backed"),
        "{err}"
    );

    // Inactive venue with resting orders is rejected; the tick cleanup
    // cancels every open/stray MM order and restores invariants.
    let mut inactive = fixture.world.clone();
    inactive.market_maker.status = MarketMakerVenueStatus::HaltedDrawdown;
    let err = inactive.validate_invariants().unwrap_err().to_string();
    assert!(err.contains("while inactive"), "{err}");
    inactive.on_market_maker_tick(inactive.world_time_ms);
    assert!(mm_open_orders(&inactive).is_empty());
    assert_mm_invariants(&inactive);

    // An untracked stray MM order is rejected and hydration cancels it
    // without adopting it or touching tracked quotes.
    let mut stray = fixture.world.clone();
    let template = mm_open_orders(&stray)
        .into_iter()
        .find(|order| order.side == OrderSide::Buy)
        .expect("template")
        .clone();
    let mut extra = template;
    extra.id = "ord_stray_mm".to_string();
    extra.seq = 9_999_999;
    extra.escrow.cash_cents = 0;
    extra.qty = 1;
    extra.remaining_qty = 1;
    extra.status = engine::market::OrderStatus::Open;
    stray.market.orders.insert(extra.id.clone(), extra);
    stray.market.rebuild_book_index();
    let err = stray.validate_invariants().unwrap_err().to_string();
    assert!(err.contains("not tracked"), "{err}");
    let tracked_before = stray.market_maker.quote_order_ids.clone();
    stray.hydrate_market_maker().expect("reconcile hydration");
    assert!(
        stray.market.orders[&"ord_stray_mm".to_string()]
            .status
            .is_terminal()
    );
    assert_eq!(stray.market_maker.quote_order_ids, tracked_before);
    assert_mm_invariants(&stray);
}

#[test]
fn owned_record_caps_stack_merge_and_long_run_fills_stay_bounded_compact() {
    let mut fixture = fixture_with(747, |config| {
        config.market_maker.max_active_skus = 4;
        config.market_maker.levels_per_side = 2;
        config.market_maker.stack_units = 8;
        config.market_maker.unique_units_per_side = 2;
        config.market_maker.capital_cents = 2_000_000_000;
        config.market_maker.min_reserve_cents = 1_000_000;
        config.market_maker.max_inventory_value_cents = 500_000_000;
        config.market_maker.category_exposure_cents = 200_000_000;
    });
    isolate_promo_schedule(&mut fixture.world);
    let profile = funded_profile(&mut fixture.world, "MM Long Run");
    let stack_sku = active_sku_with_quotes(&fixture, true);
    let unique_sku = active_sku_with_quotes(&fixture, false);
    let world = &mut fixture.world;
    let config = world.rules.market_maker.clone();
    let stack_cap = config.stack_units.saturating_mul(2);
    let unique_cap = config.unique_units_per_side.saturating_mul(2);

    let mut stack_fills = 0usize;
    for cycle in 0..80u32 {
        if cycle.is_multiple_of(2) {
            if let Some(ask) = mm_best_ask(world, &stack_sku) {
                let _ = world.place_order(
                    &profile,
                    &limit_order("buy", &stack_sku, ask, 1),
                    world.world_time_ms,
                );
            }
        } else if let Some(bid) = mm_best_bid(world, &stack_sku) {
            world
                .mint_stack(&profile, &stack_sku, 1, 1, "test", None, None)
                .expect("mint normal stack");
            if let Ok(outcome) = world.place_order(
                &profile,
                &limit_order("sell", &stack_sku, bid, 1),
                world.world_time_ms,
            ) && !outcome.trades.is_empty()
            {
                stack_fills += 1;
            }
        }
        if cycle.is_multiple_of(5) {
            world.advance_ticks(1);
        }
        assert!(mm_owned_stack_units(world, &stack_sku) <= stack_cap);
        let unique_owned = world
            .owned_instances(MARKET_MAKER_ACTOR_ID)
            .into_iter()
            .filter(|instance| instance.sku == unique_sku)
            .count();
        assert!(unique_owned <= usize::try_from(unique_cap).unwrap_or(usize::MAX));
        if cycle.is_multiple_of(10) {
            assert_mm_invariants(world);
        }
    }
    assert!(stack_fills > 0);

    // Drive stackable inventory to its cap; once reached no bid may remain.
    for _ in 0..200 {
        if mm_owned_stack_units(world, &stack_sku) >= stack_cap {
            break;
        }
        if let Some(bid) = mm_best_bid(world, &stack_sku) {
            world
                .mint_stack(&profile, &stack_sku, 1, 1, "test", None, None)
                .expect("mint normal stack");
            let _ = world.place_order(
                &profile,
                &limit_order("sell", &stack_sku, bid, 1),
                world.world_time_ms,
            );
        } else {
            world.advance_ticks(1);
        }
    }
    assert_eq!(mm_owned_stack_units(world, &stack_sku), stack_cap);
    world.advance_ticks(1);
    assert!(
        mm_best_bid(world, &stack_sku).is_none(),
        "MM must stop bidding at owned cap"
    );

    // Drive unique inventory to its instance cap; no further bid/instances.
    for _ in 0..50 {
        if world
            .owned_instances(MARKET_MAKER_ACTOR_ID)
            .into_iter()
            .filter(|instance| instance.sku == unique_sku)
            .count()
            >= usize::try_from(unique_cap).unwrap_or(usize::MAX)
        {
            break;
        }
        if let Some(bid) = mm_best_bid(world, &unique_sku) {
            let meta = fixture
                .catalog
                .skus
                .iter()
                .find(|entry| entry.id == unique_sku)
                .expect("unique meta")
                .clone();
            world
                .mint_instance(
                    &profile,
                    &unique_sku,
                    500_000,
                    meta.wear,
                    meta.edition,
                    1,
                    "test",
                    None,
                    None,
                )
                .expect("mint unique");
            let _ = world.place_order(
                &profile,
                &limit_order("sell", &unique_sku, bid, 1),
                world.world_time_ms,
            );
        } else {
            world.advance_ticks(1);
        }
    }
    let unique_owned = world
        .owned_instances(MARKET_MAKER_ACTOR_ID)
        .into_iter()
        .filter(|instance| instance.sku == unique_sku)
        .count();
    assert_eq!(u64::try_from(unique_owned).unwrap_or(u64::MAX), unique_cap);
    world.advance_ticks(1);
    assert!(mm_best_bid(world, &unique_sku).is_none());

    // Repeated cancel/replace requotes consolidate stack lots and never grow
    // the MM record set.
    world
        .requote_market_maker(world.world_time_ms, true)
        .expect("requote");
    let records_settled = mm_record_count(world);
    for _ in 0..40 {
        world
            .requote_market_maker(world.world_time_ms, true)
            .expect("repeat requote");
        assert!(
            mm_record_count(world) <= records_settled,
            "MM records grew from {records_settled} to {}",
            mm_record_count(world)
        );
    }
    let max_records = usize::from(config.max_active_skus)
        * usize::try_from(stack_cap + unique_cap + u64::from(config.levels_per_side) * 4)
            .unwrap_or(0);
    assert!(
        mm_record_count(world) <= max_records,
        "records {} above bound {max_records}",
        mm_record_count(world)
    );
    let value = world.to_snapshot_value().expect("snapshot");
    let encoded = serde_json::to_vec(&value).expect("encode");
    assert!(encoded.len() < 32 * 1024 * 1024);
    assert_mm_invariants(world);
}

#[test]
fn promo_purchase_sell_to_mm_bid_is_not_profitable_and_normal_sell_fills() {
    let mut fixture = fixture_with(748, |config| {
        config.market_maker.max_active_skus = 4;
        config.market_maker.levels_per_side = 2;
    });
    isolate_promo_schedule(&mut fixture.world);
    let profile = funded_profile(&mut fixture.world, "Promo Arb Probe");
    let sku = active_sku_with_quotes(&fixture, true);
    let world = &mut fixture.world;
    ensure_house_stack(world, &sku, 50);
    let old_bid = mm_best_bid(world, &sku).expect("MM bid");
    let promo = world
        .create_vault_promo(
            &sku,
            "scheduled",
            5_000,
            50,
            world.world_time_ms,
            world.world_time_ms + 10 * 86_400_000,
        )
        .expect("create promo");
    assert_eq!(promo.sku, sku);
    // Promo change re-prices/clamps MM bids below the shareable cap.
    let cap = world.promo_aware_max_buy_price(&sku, old_bid);
    if let Some(new_bid) = mm_best_bid(world, &sku) {
        assert!(new_bid <= cap, "MM bid {new_bid} above promo cap {cap}");
        assert!(new_bid <= old_bid);
    }
    assert_mm_invariants(world);

    let cash_before_buy = world.profile(&profile).unwrap().balances.market_cents
        + world.profile(&profile).unwrap().balances.vault_cents;
    let (promo_cost, promo_sale) = buy_vault_promo_stack(world, &profile, &sku, 1);
    assert!(promo_sale < 10_000);
    assert_eq!(promo_cost, promo_sale);
    let promo_stack = world
        .owned_stacks(&profile)
        .into_iter()
        .find(|stack| stack.sku == sku && stack.promo_purchase)
        .expect("promo-tagged stack")
        .clone();
    assert!(promo_stack.promo_purchase);
    // Unlock the purchase lock.
    world.advance_ticks(6);
    let bid = mm_best_bid(world, &sku).expect("MM bid after promo tick");
    assert!(
        bid <= world.promo_aware_max_buy_price(&sku, bid),
        "MM bid {bid} must respect promo-aware cap"
    );
    let mm_cash_before = mm_total_cash(world);
    let tape_before = world.tape.entries.len();
    let sell = world
        .place_order(
            &profile,
            &limit_order("sell", &sku, bid, 1),
            world.world_time_ms,
        )
        .expect("promo sell into MM bid");
    let promo_trade = sell
        .trades
        .iter()
        .find(|trade| trade.buyer_id == MARKET_MAKER_ACTOR_ID);
    if let Some(trade) = promo_trade {
        assert_eq!(trade.seller_id, profile);
        assert_eq!(trade.unit_price_cents, bid);
        assert!(bid <= cap || bid <= promo_sale);
        let cash_after = world.profile(&profile).unwrap().balances.market_cents
            + world.profile(&profile).unwrap().balances.vault_cents;
        assert!(
            cash_after <= cash_before_buy,
            "promo buy->MM sell must not profit: before {cash_before_buy}, after {cash_after}"
        );
        assert_eq!(mm_total_cash(world), mm_cash_before - bid);
    } else {
        // If the clamped bid is unavailable, ensure no MM cash drained and
        // the stale bid did not cross.
        assert_eq!(mm_total_cash(world), mm_cash_before);
    }
    assert!(world.tape.entries.len() >= tape_before);
    assert_mm_invariants(world);

    // Normal non-promo inventory still sells into the backed MM bid.
    let normal_bid = mm_best_bid(world, &sku).expect("MM bid for normal sell");
    world
        .mint_stack(&profile, &sku, 1, 10, "test", None, None)
        .expect("mint normal stack");
    let before_market = world.profile(&profile).unwrap().balances.market_cents;
    let normal = world
        .place_order(
            &profile,
            &limit_order("sell", &sku, normal_bid, 1),
            world.world_time_ms,
        )
        .expect("normal sell into MM bid");
    assert!(!normal.trades.is_empty(), "normal non-promo sell must fill");
    assert!(
        normal
            .trades
            .iter()
            .all(|trade| trade.buyer_id == MARKET_MAKER_ACTOR_ID)
    );
    assert!(world.profile(&profile).unwrap().balances.market_cents > before_market);
    assert_mm_invariants(world);
}

#[test]
fn stale_overpriced_mm_bid_is_skipped_at_fill_time_for_promo_tagged_lots() {
    let mut fixture = fixture_with(749, |config| {
        config.market_maker.max_active_skus = 4;
        config.market_maker.levels_per_side = 2;
    });
    isolate_promo_schedule(&mut fixture.world);
    let profile = funded_profile(&mut fixture.world, "Stale Promo Guard");
    let sku = active_sku_with_quotes(&fixture, true);
    let world = &mut fixture.world;
    let old_bid = mm_best_bid(world, &sku).expect("MM bid");
    let now = world.world_time_ms;
    // Direct promo insertion bypasses create_vault_promo requote so the old
    // resting MM bid is temporarily above the new promo sale floor.
    world.vault.promos.push(Promo {
        id: "promo_stale_guard".to_string(),
        kind: "scheduled".to_string(),
        sku: sku.clone(),
        discount_bps: 5_000,
        qty_limit: 50,
        qty_sold: 0,
        start_at_ms: now - 1,
        end_at_ms: now + 86_400_000,
        created_at_ms: now,
        campaign_id: None,
        campaign_kind: None,
    });
    assert!(old_bid > world.promo_aware_max_buy_price(&sku, old_bid));
    // Mint an unlocked promo-tagged lot at the profile.
    world
        .mint_stack(&profile, &sku, 1, 10, "test", None, None)
        .expect("mint promo stack");
    let stack = world
        .inventory
        .stacks
        .values_mut()
        .find(|stack| stack.owner_id == profile && stack.sku == sku)
        .expect("profile stack");
    stack.promo_purchase = true;
    let mm_cash_before = mm_total_cash(world);
    let tape_before = world.tape.entries.len();
    let sell = world
        .place_order(
            &profile,
            &limit_order("sell", &sku, old_bid, 1),
            world.world_time_ms,
        )
        .expect("sell against stale MM bid rests/skips");
    assert!(sell.trades.is_empty(), "overpriced MM bid must not fill");
    assert_eq!(world.tape.entries.len(), tape_before);
    assert_eq!(mm_total_cash(world), mm_cash_before);
    assert_mm_invariants(world);

    // A tick requotes MM below the promo cap; normal non-promo inventory on
    // that clamped bid still fills.
    world.advance_ticks(1);
    let clamped_bid = mm_best_bid(world, &sku).expect("clamped MM bid");
    assert!(clamped_bid <= world.promo_aware_max_buy_price(&sku, clamped_bid));
    world
        .mint_stack(&profile, &sku, 1, 10, "test", None, None)
        .expect("mint normal stack");
    let normal = world
        .place_order(
            &profile,
            &limit_order("sell", &sku, clamped_bid, 1),
            world.world_time_ms,
        )
        .expect("normal sell against clamped MM bid");
    assert!(!normal.trades.is_empty(), "normal sell must still fill");
    assert_mm_invariants(world);
}

#[test]
fn promo_marked_lots_and_instances_skip_mm_bids_after_promo_overhang_and_normal_sells_fill() {
    let mut fixture = fixture_with(750, |config| {
        config.market_maker.max_active_skus = 4;
        config.market_maker.levels_per_side = 2;
        config.promos.promo_overhang_ms = 600_000;
    });
    isolate_promo_schedule(&mut fixture.world);
    let profile = funded_profile(&mut fixture.world, "Post Overhang Seller");
    let normal_profile = funded_profile(&mut fixture.world, "Overhang Normal");
    let stack_sku = active_sku_with_quotes(&fixture, true);
    let unique_sku = active_sku_with_quotes(&fixture, false);
    let world = &mut fixture.world;
    ensure_house_stack(world, &stack_sku, 50);
    let now = world.world_time_ms;
    let _promo = world
        .create_vault_promo(&stack_sku, "clearance", 5_000, 50, now, now + 3_600_000)
        .expect("clearance promo");
    // Buy a multi-unit promo stack (partial sale below exercises proportionally
    // marked stack lots).
    let (promo_cost, _) = buy_vault_promo_stack(world, &profile, &stack_sku, 2);
    let promo_stack = world
        .owned_stacks(&profile)
        .into_iter()
        .find(|stack| stack.sku == stack_sku && stack.promo_purchase)
        .expect("promo stack")
        .clone();
    assert_eq!(promo_stack.qty, 2);
    assert!(promo_stack.promo_purchase);
    // Advance past unlock, promo expiry and the full overhang window.
    let unlock_ticks = 6u64;
    world.advance_ticks(unlock_ticks);
    world.advance_ticks(12);
    let desired = world
        .market_reference_price(&stack_sku)
        .unwrap_or(1_000)
        .max(1_000);
    assert_eq!(
        world.promo_aware_max_buy_price(&stack_sku, desired),
        desired,
        "overhang expired; time-based cap is back to normal"
    );
    let mm_bid = mm_best_bid(world, &stack_sku).expect("normal MM bid after overhang");
    let mm_cash_before = mm_total_cash(world);
    let tape_before = world.tape.entries.len();
    let promo_sell = world
        .place_order(
            &profile,
            &limit_order("sell", &stack_sku, mm_bid, 1),
            world.world_time_ms,
        )
        .expect("promo-marked partial stack sale");
    assert!(
        promo_sell.trades.is_empty(),
        "promo-marked stack must not fill into MM bid after overhang"
    );
    assert_eq!(world.tape.entries.len(), tape_before);
    assert_eq!(mm_total_cash(world), mm_cash_before);
    assert!(
        world
            .owned_stacks(&profile)
            .into_iter()
            .filter(|stack| stack.sku == stack_sku && stack.promo_purchase)
            .map(|stack| stack.qty)
            .sum::<u64>()
            >= 1,
        "promo units retained (no riskless extraction)"
    );
    let _ = promo_cost;
    // Preview parity: previewing the same promo-tagged sale reports no fill.
    let preview = world
        .preview_order(&profile, &limit_order("sell", &stack_sku, mm_bid, 1))
        .expect("promo sell preview");
    assert_eq!(preview.immediate_fill_qty, 0);

    // Normal non-promo lot still sells into the backed MM bid.
    world
        .mint_stack(&normal_profile, &stack_sku, 1, 10, "test", None, None)
        .expect("normal stack");
    let normal = world
        .place_order(
            &normal_profile,
            &limit_order("sell", &stack_sku, mm_bid, 1),
            world.world_time_ms,
        )
        .expect("normal sell");
    assert!(!normal.trades.is_empty(), "normal non-promo sell must fill");
    assert!(
        normal
            .trades
            .iter()
            .all(|trade| trade.buyer_id == MARKET_MAKER_ACTOR_ID)
    );

    // Promo-marked unique instance is likewise skipped against MM bid after
    // overhang; normal unique instance still fills.
    let unique_meta = fixture
        .catalog
        .skus
        .iter()
        .find(|entry| entry.id == unique_sku)
        .expect("unique meta")
        .clone();
    let promo_instance = world
        .mint_instance(
            &profile,
            &unique_sku,
            500_000,
            unique_meta.wear.clone(),
            unique_meta.edition.clone(),
            10,
            "test_promo",
            None,
            None,
        )
        .expect("promo unique");
    if let Some(instance) = world.inventory.instances.get_mut(&promo_instance) {
        instance.promo_purchase = true;
    }
    let unique_bid = mm_best_bid(world, &unique_sku).expect("unique MM bid");
    let tape_before_unique = world.tape.entries.len();
    let unique_promo_sell = world
        .place_order(
            &profile,
            &limit_order("sell", &unique_sku, unique_bid, 1),
            world.world_time_ms,
        )
        .expect("promo unique sell");
    assert!(
        unique_promo_sell.trades.is_empty(),
        "promo-marked unique must skip MM bid"
    );
    assert_eq!(world.tape.entries.len(), tape_before_unique);
    let normal_instance = world
        .mint_instance(
            &normal_profile,
            &unique_sku,
            400_000,
            unique_meta.wear,
            unique_meta.edition,
            10,
            "test_normal",
            None,
            None,
        )
        .expect("normal unique");
    let mut normal_unique_request = limit_order("sell", &unique_sku, unique_bid, 1);
    normal_unique_request.instance_ids = Some(vec![normal_instance]);
    let unique_normal_sell = world
        .place_order(&normal_profile, &normal_unique_request, world.world_time_ms)
        .expect("normal unique sell");
    // The promo-marked order rests at the same bid price and may be picked
    // first as a maker? It is a sell order, so a sell taker matches MM buys;
    // normal unique must match the MM buy and fill.
    assert!(
        !unique_normal_sell.trades.is_empty(),
        "normal unique sell must fill"
    );
    assert_mm_invariants(world);
}

#[test]
fn seed_only_hydration_campaign_promos_defer_mm_requote_without_order_mutation() {
    let mut fixture = fixture_with(751, |config| {
        config.market_maker.max_active_skus = 4;
        config.market_maker.levels_per_side = 1;
    });
    // Simulate a legacy/upgraded snapshot missing hub campaign/promo state:
    // hydration will generate campaigns/promos under `seed_only=true`.
    fixture.world.vault.promo_campaigns.clear();
    fixture.world.vault.promos.clear();
    fixture.world.vault.promo_overhangs.clear();
    fixture.world.world_events.content.promo_campaigns.clear();
    fixture.world.world_events.boom_bootstrapped = false;
    fixture.world.world_events.active_booms.clear();
    let quote_ids_before = fixture.world.market_maker.quote_order_ids.clone();
    let mm_orders_before: Vec<_> = fixture
        .world
        .market
        .orders
        .iter()
        .filter(|(_, order)| order.owner_id == MARKET_MAKER_ACTOR_ID)
        .map(|(id, order)| (id.clone(), order.clone()))
        .collect();
    let mm_stacks_before: Vec<_> = fixture
        .world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID)
        .map(|stack| stack.id.clone())
        .collect();
    let revision_before = fixture.world.revision;

    fixture
        .world
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate legacy/upgraded snapshot");
    assert_eq!(fixture.world.revision, revision_before);
    assert_eq!(
        fixture.world.market_maker.quote_order_ids, quote_ids_before,
        "hydration must not cancel/replace MM quotes"
    );
    let mm_orders_after: Vec<_> = fixture
        .world
        .market
        .orders
        .iter()
        .filter(|(_, order)| order.owner_id == MARKET_MAKER_ACTOR_ID)
        .map(|(id, order)| (id.clone(), order.clone()))
        .collect();
    assert_eq!(mm_orders_after, mm_orders_before, "MM orders unchanged");
    let mm_stacks_after: Vec<_> = fixture
        .world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == MARKET_MAKER_ACTOR_ID)
        .map(|stack| stack.id.clone())
        .collect();
    assert_eq!(mm_stacks_after, mm_stacks_before, "MM stack lots unchanged");
    assert!(
        !fixture.world.vault.promos.is_empty(),
        "hydration actually generated campaign promos"
    );
    assert!(
        fixture.world.market_maker.requote_pending,
        "seed_only promo hook defers requote to first tick"
    );
    // Hydration is idempotent.
    let once = fixture.world.clone();
    fixture
        .world
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate again");
    assert_eq!(fixture.world, once);
    assert_mm_invariants(&fixture.world);

    // Restart from the hydrated snapshot and run catch-up ticks; both must
    // process the pending requote and converge identically.
    let snapshot = fixture.world.to_snapshot_value().expect("snapshot");
    let mut restarted = World::from_snapshot_value(snapshot.clone()).expect("decode");
    restarted
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("restart hydrate");
    assert_eq!(restarted.market_maker.quote_order_ids, quote_ids_before);
    assert!(restarted.market_maker.requote_pending);
    let mut original = fixture.world.clone();
    original.advance_ticks(2);
    restarted.advance_ticks(2);
    assert!(!original.market_maker.requote_pending);
    assert_ne!(original.market_maker.quote_order_ids, quote_ids_before);
    assert_eq!(
        original.to_snapshot_value().expect("original"),
        restarted.to_snapshot_value().expect("restarted"),
        "restart/catch-up parity after deferred promo requote"
    );
    assert_mm_invariants(&original);
}

#[test]
fn market_maker_stack_consolidation_preserves_lock_metadata() {
    let mut fixture = default_fixture(749);
    let world = &mut fixture.world;
    let actor = MARKET_MAKER_ACTOR_ID;
    let sku = fixture
        .catalog
        .skus
        .iter()
        .find(|sku| {
            sku.stackable
                && world.is_sku_tradable(&sku.id)
                && !world.market_maker.active_skus.contains(&sku.id)
        })
        .map(|sku| sku.id.clone())
        .expect("inactive stackable catalog SKU");
    let unlock_a = world.world_time_ms + 600_000;
    let unlock_b = unlock_a + 300_000;
    let source = "test_mm_lock";
    let origin = "test_mm_lock_origin";
    // Two identical-lock stacks should consolidate into one stack while
    // preserving that lock metadata; the third stack has different lock
    // metadata and must stay separate instead of inheriting/clearing locks.
    world
        .mint_stack_with_origin_scoped(
            actor,
            &sku,
            2,
            200,
            source,
            origin,
            Some(unlock_a),
            Some(LockKind::Reward),
            LockScope::NonMarket,
        )
        .expect("first MM stack");
    world
        .mint_stack_with_origin_scoped(
            actor,
            &sku,
            3,
            300,
            source,
            origin,
            Some(unlock_a),
            Some(LockKind::Reward),
            LockScope::NonMarket,
        )
        .expect("second MM stack");
    world
        .mint_stack_with_origin_scoped(
            actor,
            &sku,
            4,
            400,
            source,
            origin,
            Some(unlock_b),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("third MM stack with different lock expiry/kind");
    world
        .requote_market_maker(world.world_time_ms, true)
        .expect("requote consolidates stacks");
    let stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == actor && stack.sku == sku && stack.effective_origin_source() == origin
        })
        .collect();
    assert_eq!(
        stacks.len(),
        2,
        "identical-lock stacks consolidate; different lock metadata stays separate"
    );
    let mut saw_unlock_a = false;
    let mut saw_unlock_b = false;
    for stack in stacks {
        if stack.unlock_at_ms == Some(unlock_a) {
            assert_eq!(stack.qty, 5);
            assert_eq!(stack.lock_kind, Some(LockKind::Reward));
            assert_eq!(stack.lock_scope, LockScope::NonMarket);
            assert_eq!(stack.cost_basis_total_cents, 500);
            saw_unlock_a = true;
        } else {
            assert_eq!(stack.unlock_at_ms, Some(unlock_b));
            assert_eq!(stack.qty, 4);
            assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
            assert_eq!(stack.lock_scope, LockScope::NonMarket);
            assert_eq!(stack.cost_basis_total_cents, 400);
            saw_unlock_b = true;
        }
    }
    assert!(saw_unlock_a && saw_unlock_b);
}
