//! Quote coverage, disabled fallback, non-crossing skew and full-catalog sharding.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::Wallet;
use engine::market::{
    INDICATIVE_SOURCE, LIQUIDITY_DESK_SOURCE, MARKET_MAKER_ACTOR_ID, OrderSide,
    is_liquidity_quote_id,
};
use engine::world::initialize_new_world;

use crate::common;

use super::support::{
    T0, enabled_world, enabled_world_with, funded_profile, market_order, tradable_skus,
};

#[test]
fn enabled_world_quotes_cover_every_tradable_sku_with_multiple_owned_desks() {
    let (world, catalog) = enabled_world(730);
    let tradable = tradable_skus(&world);
    assert!(!tradable.is_empty());
    let config = &world.rules.simulation.liquidity;
    let min_desks = usize::from(config.min_desks_per_sku);
    let active_mm_actors: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.actor_id.clone())
        .collect();
    assert!(active_mm_actors.len() >= min_desks);
    let mut reserved_by_owner: BTreeMap<String, i64> = BTreeMap::new();
    for sku in &tradable {
        let book = world.liquidity_book(sku).expect("liquidity book");
        assert!(
            book.executable,
            "{sku} must have executable quoted liquidity"
        );
        assert_eq!(book.source, LIQUIDITY_DESK_SOURCE);
        assert!(!book.bids.is_empty(), "{sku} needs bids");
        assert!(!book.asks.is_empty(), "{sku} needs asks");
        let bid_owners: BTreeSet<&str> = book.bids.iter().map(|l| l.owner_id.as_str()).collect();
        let ask_owners: BTreeSet<&str> = book.asks.iter().map(|l| l.owner_id.as_str()).collect();
        assert!(
            bid_owners.len() >= min_desks,
            "{sku} bid owners {bid_owners:?}"
        );
        assert!(
            ask_owners.len() >= min_desks,
            "{sku} ask owners {ask_owners:?}"
        );
        let best_bid = book.bids[0].price_cents;
        let best_ask = book.asks[0].price_cents;
        assert!(
            best_bid > 0 && best_ask > best_bid,
            "{sku} crossed {best_bid}/{best_ask}"
        );
        for level in book.levels() {
            assert!(level.executable);
            assert!(level.price_cents > 0);
            assert!(level.qty > 0);
            assert_eq!(level.remaining_qty, level.qty);
            assert_eq!(level.source, LIQUIDITY_DESK_SOURCE);
            assert!(is_liquidity_quote_id(&level.quote_id));
            assert!(
                active_mm_actors.contains(&level.owner_id),
                "{sku} anonymous owner"
            );
            assert!(!level.owner_label.trim().is_empty());
            assert_ne!(level.owner_label, level.owner_id);
            assert!(level.expires_tick > level.issued_tick);
            assert_eq!(level.ttl_ticks, config.quote_ttl_ticks);
            match level.side {
                OrderSide::Buy => {
                    assert!(level.reserved_cash_cents > 0);
                    assert_eq!(level.reserved_units, 0);
                    assert_eq!(
                        level.reserved_cash_cents,
                        level
                            .price_cents
                            .saturating_mul(i64::try_from(level.qty).unwrap_or(i64::MAX))
                    );
                    *reserved_by_owner.entry(level.owner_id.clone()).or_insert(0) +=
                        level.reserved_cash_cents;
                }
                OrderSide::Sell => {
                    assert_eq!(level.reserved_cash_cents, 0);
                    assert_eq!(level.reserved_units, level.qty);
                }
            }
        }
    }
    for (owner, reserved) in reserved_by_owner {
        let cash = world.venue_balance(&owner, Wallet::Market).max(0);
        assert!(
            reserved <= cash,
            "desk {owner} overcommitted quote cash {reserved} > {cash}"
        );
    }
    // Determinism + laziness: repeated reads are identical and do not persist
    // state or materialize orders/touched states.
    let sample = tradable[0].clone();
    let before_orders = world.market.orders.len();
    let before_skus = world.market.skus.len();
    let a = world.liquidity_book(&sample).expect("book");
    let b = world.liquidity_book(&sample).expect("book");
    assert_eq!(a, b);
    assert_eq!(world.market.orders.len(), before_orders);
    assert_eq!(world.market.skus.len(), before_skus);
    assert_eq!(
        world.liquidity.mandates.len(),
        0,
        "pure reads create zero mandates"
    );
    assert!(
        world.market.orders.len() <= 256,
        "resting order count must stay under a fixed catalog-independent bound"
    );
    // Non-tradable/excluded SKUs have no executable quote liquidity.
    let non_tradable: Vec<String> = catalog
        .skus
        .iter()
        .filter(|sku| !world.is_sku_tradable(&sku.id))
        .map(|sku| sku.id.clone())
        .take(16)
        .collect();
    for sku in non_tradable {
        let book = world.liquidity_book(&sku).expect("book");
        assert!(!book.executable);
        assert!(book.levels().next().is_none());
    }
    eprintln!(
        "T35 coverage: {} tradable SKUs, {} desks, {} orders, {} mandate entries",
        tradable.len(),
        world.liquidity.desks.len(),
        world.market.orders.len(),
        world.liquidity.mandates.len()
    );
}

#[test]
fn disabled_world_has_only_non_executable_fallback_and_no_legacy_executable_quotes() {
    let (mut world, catalog) = common::market_world(T0);
    let Some(sku) = tradable_skus(&world).into_iter().next() else {
        panic!("curated world has tradable SKUs");
    };
    let book = world.liquidity_book(&sku).expect("liquidity book");
    assert!(!book.executable);
    assert!(book.levels().next().is_none());
    assert!(!world.liquidity_executable_enabled());
    // Vault house retail/buyback exposes its concrete house account/ledger
    // backing interface for T36 coordination.
    let vault_backing = engine::vault::vault_house_backing(&world, &sku).expect("vault backing");
    assert_eq!(vault_backing.actor_id, engine::vault::HOUSE_RETAIL_ACTOR);
    assert_eq!(
        vault_backing.source,
        engine::vault::VAULT_HOUSE_BACKING_SOURCE
    );
    assert!(!vault_backing.public_label.trim().is_empty());
    assert_eq!(
        vault_backing.retail_sellable,
        world.is_sku_retail_sellable(&sku)
    );
    let summary_backing = world.liquidity_backing_summary();
    assert!(!summary_backing.market_liquidity_enabled);
    assert_eq!(
        summary_backing.vault_house_actor,
        engine::vault::HOUSE_RETAIL_ACTOR
    );
    let summary = world.market_maker_summary();
    assert!(!summary.enabled);
    assert!(!summary.seeded);
    assert_eq!(summary.actor_id, None);
    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == MARKET_MAKER_ACTOR_ID && order.status.is_open())
    );
    let indicative = world
        .indicative_book(&sku)
        .expect("indicative result")
        .expect("disabled-mode non-executable fallback");
    assert!(!indicative.executable);
    assert_eq!(indicative.source, INDICATIVE_SOURCE);
    // Legacy backed executable mode stays retired even for a large catalog
    // with `market_maker.backed_enabled=true`.
    world.rules.market_maker.backed_enabled = true;
    assert!(!world.market_maker_backed_enabled());
    world
        .hydrate_market_maker()
        .expect("legacy migration cleanup");
    assert!(!world.market_maker.seeded);
    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == MARKET_MAKER_ACTOR_ID && order.status.is_open())
    );
    // Population-enabled config validation forbids legacy fallback flags and
    // indicative_book returns no display-only fallback.
    let (enabled, _) = enabled_world(730);
    assert!(enabled.rules.simulation.population.enabled);
    assert!(
        enabled
            .indicative_book(&sku)
            .expect("enabled lookup")
            .is_none()
    );
    let _ = catalog;
}

#[test]
fn derived_book_stays_globally_non_crossing_across_desks_after_skew_fills() {
    let (mut world, _, _) = enabled_world_with(743, |config| {
        config.market_maker.inventory_skew_max_bps = 450;
        config.market_maker.min_spread_bps = 20;
        config.simulation.liquidity.max_quote_units = 100;
        config.simulation.liquidity.levels_per_side = 3;
    });
    let buyer = funded_profile(&mut world, "T35 Skew Buyer");
    let seller = funded_profile(&mut world, "T35 Skew Seller");
    let all_tradable = tradable_skus(&world);
    let candidates: Vec<String> = all_tradable
        .iter()
        .filter(|sku| {
            world.sku_is_stackable(sku)
                && world
                    .liquidity_book(sku)
                    .is_ok_and(|book| book.asks.first().is_some_and(|l| l.qty >= 20))
        })
        .take(3)
        .cloned()
        .collect();
    assert!(!candidates.is_empty());
    for sku in &candidates {
        let book = world.liquidity_book(sku).expect("book");
        let ask = book.asks[0].clone();
        let buy = market_order("buy", sku, 20, ask.price_cents);
        world
            .place_order(&buyer, &buy, world.world_time_ms)
            .expect("skew ask fill");
        let after_buy = world.liquidity_book(sku).expect("book after ask skew");
        assert!(
            after_buy.bids[0].price_cents < after_buy.asks[0].price_cents,
            "{sku} crossed after ask skew: bid {} ask {}",
            after_buy.bids[0].price_cents,
            after_buy.asks[0].price_cents
        );
        world
            .mint_stack(&seller, sku, 20, 10_000, "test_seed", None, None)
            .expect("seller inventory");
        let bid = world.liquidity_book(sku).expect("book").bids[0].clone();
        let sell = market_order("sell", sku, 20, bid.price_cents);
        let sold = world
            .place_order(&seller, &sell, world.world_time_ms)
            .expect("skew bid fill");
        assert!(!sold.trades.is_empty());
        let after = world.liquidity_book(sku).expect("book after skew");
        assert!(
            after.bids[0].price_cents < after.asks[0].price_cents,
            "{sku} crossed after skew fills: bid {} ask {}",
            after.bids[0].price_cents,
            after.asks[0].price_cents
        );
    }
    // Global per-SKU invariant across the full tradable catalog after skew.
    for sku in &all_tradable {
        let book = world.liquidity_book(sku).expect("book");
        assert!(book.executable);
        assert!(
            book.bids[0].price_cents < book.asks[0].price_cents,
            "{sku} crossed: bid {} ask {}",
            book.bids[0].price_cents,
            book.asks[0].price_cents
        );
        for pair in book.bids.windows(2) {
            assert!(pair[0].price_cents >= pair[1].price_cents);
        }
        for pair in book.asks.windows(2) {
            assert!(pair[0].price_cents <= pair[1].price_cents);
        }
    }
    world
        .validate_supply_ledger()
        .expect("ledger valid after skew fills");
}

#[test]
fn full_catalog_default_100_desk_sharding_covers_every_tradable_with_zero_read_state() {
    let (catalog, mut content) = common::load_catalog_and_content(&common::repository_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = true;
    content.config.simulation.population.bands = [
        ("market_maker", 100_u32),
        ("flipper", 1),
        ("sniper", 1),
        ("collector_fund", 1),
        ("whale", 1),
        ("casual_cohort", 1),
        ("unboxer_alchemist", 1),
        ("analyst", 1),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 512;
    content.config.simulation.population.max_archived = 512;
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 745, T0).expect("world");
    assert_eq!(world.liquidity.desks.len(), 100);
    let min_desks = usize::from(world.rules.simulation.liquidity.min_desks_per_sku);
    assert_eq!(min_desks, 2);
    let active_mm: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.actor_id.clone())
        .collect();
    assert_eq!(active_mm.len(), 100);
    let tradable: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .collect();
    let non_tradable: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| !world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .collect();
    assert!(tradable.len() > 30_000, "full production tradable catalog");
    let orders_before = world.market.orders.len();
    let skus_before = world.market.skus.len();
    for sku in &tradable {
        let book = world
            .liquidity_book(sku)
            .unwrap_or_else(|err| panic!("full catalog book {sku}: {err}"));
        assert!(book.executable, "{sku} lacks executable liquidity");
        assert!(!book.bids.is_empty() && !book.asks.is_empty());
        assert!(book.bids[0].price_cents < book.asks[0].price_cents);
        let bid_owners: BTreeSet<&str> = book.bids.iter().map(|l| l.owner_id.as_str()).collect();
        let ask_owners: BTreeSet<&str> = book.asks.iter().map(|l| l.owner_id.as_str()).collect();
        assert!(bid_owners.len() >= min_desks);
        assert!(ask_owners.len() >= min_desks);
        assert!(bid_owners.iter().all(|owner| active_mm.contains(*owner)));
        assert!(ask_owners.iter().all(|owner| active_mm.contains(*owner)));
    }
    for sku in &non_tradable {
        let book = world.liquidity_book(sku).expect("non-tradable book");
        assert!(!book.executable);
        assert!(book.levels().next().is_none());
    }
    assert_eq!(
        world.liquidity.mandates.len(),
        0,
        "pure full-catalog reads must create zero sparse mandates"
    );
    assert_eq!(world.market.orders.len(), orders_before);
    assert!(
        world.market.orders.len() <= 256,
        "resting orders bounded independent of 38k catalog: {}",
        world.market.orders.len()
    );
    assert_eq!(world.market.skus.len(), skus_before);
    let value = world.to_snapshot_value().expect("snapshot value");
    let snapshot_bytes = serde_json::to_vec(&value).expect("snapshot bytes").len();
    assert!(
        snapshot_bytes < 32_000_000,
        "full-scale default 100-desk snapshot exceeds 32MB: {snapshot_bytes}"
    );
    eprintln!(
        "T35 full catalog: {} tradable SKUs, {} non-tradable, 100 desks, {} orders, 0 mandates, snapshot {} bytes",
        tradable.len(),
        non_tradable.len(),
        world.market.orders.len(),
        snapshot_bytes
    );
}
