//! Task T35: account-backed sharded liquidity desks, derived quotes, finite
//! capacity/reservations, atomic settlement, TTL/revision conflicts, legacy
//! retirement and warm-up prints.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::GameConfig;
use domain::enums::{Difficulty, Venue, Wallet};
use engine::economy::money_supply;
use engine::error::WorldError;
use engine::market::requests::OrderRequest;
use engine::market::{
    INDICATIVE_SOURCE, LIQUIDITY_DESK_SOURCE, MARKET_MAKER_ACTOR_ID, OrderSide,
    is_liquidity_quote_id,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

fn enabled_world_with(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = true;
    content.config.simulation.population.bands = [
        ("market_maker", 6_u32),
        ("flipper", 6),
        ("sniper", 3),
        ("collector_fund", 3),
        ("whale", 2),
        ("casual_cohort", 4),
        ("unboxer_alchemist", 3),
        ("analyst", 2),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 512;
    content.config.simulation.population.max_archived = 512;
    configure(&mut content.config);
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

fn enabled_world(seed: u64) -> (World, domain::catalog::Catalog) {
    let (world, catalog, _) = enabled_world_with(seed, |_| {});
    (world, catalog)
}

fn tradable_skus(world: &World) -> Vec<String> {
    let mut skus: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    skus.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    skus.into_iter().map(|(_, sku)| sku).collect()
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

fn stackable_ask_sku(world: &World) -> String {
    tradable_skus(world)
        .into_iter()
        .find(|sku| {
            world.sku_is_stackable(sku)
                && world
                    .liquidity_book(sku)
                    .is_ok_and(|book| book.executable && !book.asks.is_empty())
        })
        .expect("stackable SKU with derived ask liquidity")
}

fn market_order(side: &str, sku: &str, qty: i64, confirm: i64) -> OrderRequest {
    OrderRequest {
        kind: "market".to_string(),
        side: side.to_string(),
        sku: sku.to_string(),
        qty,
        max_price_per_unit_cents: (side == "buy").then_some(confirm),
        min_price_per_unit_cents: (side == "sell").then_some(confirm),
        ..OrderRequest::default()
    }
}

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
    assert!(world.market.orders.len() < tradable.len().max(1) * 2);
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
fn derived_quote_ids_are_lazy_ttl_aware_and_requote_is_idempotent() {
    let (mut world, _) = enabled_world(731);
    let buyer = funded_profile(&mut world, "T35 Buyer");
    let sku = stackable_ask_sku(&world);
    let book = world.liquidity_book(&sku).expect("book");
    let ask = book.asks[0].clone();
    let orders_before = world.market.orders.len();
    let mut request = market_order("buy", &sku, 1, ask.price_cents);
    request.quote_id = Some(ask.quote_id.clone());
    let outcome = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("quote-targeted fill");
    assert_eq!(outcome.trades.len(), 1);
    assert_eq!(outcome.trades[0].unit_price_cents, ask.price_cents);
    assert_eq!(
        outcome.trades[0].maker_order_id.as_deref(),
        Some(ask.quote_id.as_str())
    );
    assert_eq!(outcome.trades[0].seller_id, ask.owner_id);
    // Only the touched desk/SKU mandate is persisted (never the catalog).
    assert!(world.liquidity.mandates.len() <= 8);
    assert!(
        world
            .liquidity
            .mandates
            .values()
            .all(|mandate| mandate.sku == sku && mandate.fill_count == 1)
    );
    let after = world.liquidity_book(&sku).expect("book");
    assert!(
        after.find_quote(&ask.quote_id).is_none(),
        "old quote id must be stale"
    );
    assert_eq!(
        world.market.orders.len(),
        orders_before + 1,
        "only taker market order record"
    );
    let first_ids: Vec<String> = after.levels().map(|l| l.quote_id.clone()).collect();
    let first = world.requote_liquidity(world.world_time_ms);
    assert_eq!(first.updated, 0, "fresh fill mandate is not stale");
    assert!(first.unchanged >= 1);
    let second = world.requote_liquidity(world.world_time_ms);
    assert_eq!(second.updated, 0);
    let second_ids: Vec<String> = world
        .liquidity_book(&sku)
        .expect("book")
        .levels()
        .map(|l| l.quote_id.clone())
        .collect();
    assert_eq!(
        first_ids, second_ids,
        "idempotent requote preserves unchanged ids"
    );
    // Advance beyond TTL without a tick: stale quote ids conflict and requote
    // refreshes only the touched sparse mandate.
    let ttl = world.rules.simulation.liquidity.quote_ttl_ticks.max(1);
    world.world_time_ms +=
        world.rules.tick_ms.max(1) * (i64::try_from(ttl).unwrap_or(i64::MAX) + 1);
    assert!(matches!(
        world.validate_liquidity_quote_id(&sku, OrderSide::Buy, &ask.quote_id),
        Err(WorldError::MarketQuoteStale { .. })
    ));
    let expired = world.requote_liquidity(world.world_time_ms);
    assert!(expired.updated >= 1, "expired mandate must requote");
    let refreshed_ids: Vec<String> = world
        .liquidity_book(&sku)
        .expect("book")
        .levels()
        .map(|l| l.quote_id.clone())
        .collect();
    assert_ne!(
        refreshed_ids, first_ids,
        "TTL expiry changes generation/ids"
    );
}

#[test]
fn stale_expired_and_revision_mismatched_quote_ids_conflict_deterministically() {
    let (mut world, _) = enabled_world(732);
    let buyer = funded_profile(&mut world, "T35 Stale Buyer");
    let sku = stackable_ask_sku(&world);
    let ask = world.liquidity_book(&sku).expect("book").asks[0].clone();
    let mut request = market_order("buy", &sku, 1, ask.price_cents);
    request.quote_id = Some(ask.quote_id.clone());
    world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("initial fill");
    let stale_request = market_order("buy", &sku, 1, ask.price_cents);
    let mut reused = stale_request.clone();
    reused.quote_id = Some(ask.quote_id.clone());
    let err1 = world
        .place_order(&buyer, &reused, world.world_time_ms)
        .expect_err("reused quote id must conflict");
    let err2 = world
        .place_order(&buyer, &reused, world.world_time_ms)
        .expect_err("stale conflict deterministic");
    assert_eq!(err1, err2);
    assert!(
        matches!(err1, WorldError::MarketQuoteStale { ref quote_id, .. } if quote_id == &ask.quote_id)
    );
    assert_eq!(err1.code(), "market_quote_stale");
    assert!(matches!(
        world.preview_order(&buyer, &reused),
        Err(WorldError::MarketQuoteStale { .. })
    ));
    let unknown = OrderRequest {
        quote_id: Some("dq_deadbeefdeadbeef".to_string()),
        ..market_order("buy", &sku, 1, ask.price_cents)
    };
    assert!(matches!(
        world.place_order(&buyer, &unknown, world.world_time_ms),
        Err(WorldError::MarketQuoteStale { .. })
    ));
    let ttl = world.rules.simulation.liquidity.quote_ttl_ticks.max(1);
    world.world_time_ms +=
        world.rules.tick_ms.max(1) * (i64::try_from(ttl).unwrap_or(i64::MAX) + 1);
    let err = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect_err("expired quote id must conflict");
    assert!(matches!(err, WorldError::MarketQuoteStale { .. }));
}

#[test]
fn derived_quote_fills_settle_accounts_inventory_ledger_tape_and_candles() {
    let (mut world, _) = enabled_world(733);
    let buyer = funded_profile(&mut world, "T35 Settlement Buyer");
    let seller = funded_profile(&mut world, "T35 Settlement Seller");
    let sku = stackable_ask_sku(&world);
    let ask = world.liquidity_book(&sku).expect("book").asks[0].clone();
    let desk = ask.owner_id.clone();
    let buyer_cash_before = world.venue_balance(&buyer, Wallet::Market);
    let desk_cash_before = world.venue_balance(&desk, Wallet::Market);
    let tape_before = world.tape.entries.len();
    let live_before = world.supply_ledger_summary().live_units;
    let mut request = market_order("buy", &sku, 1, ask.price_cents);
    request.quote_id = Some(ask.quote_id.clone());
    let outcome = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("ask fill");
    let trade = &outcome.trades[0];
    let gross = ask.price_cents;
    let fee = world.seller_fee_cents(&desk, gross);
    assert_eq!(trade.buyer_id, buyer);
    assert_eq!(trade.seller_id, desk);
    assert_eq!(trade.gross_cents, gross);
    assert_eq!(
        world.venue_balance(&buyer, Wallet::Market),
        buyer_cash_before - gross
    );
    assert_eq!(
        world.venue_balance(&desk, Wallet::Market),
        desk_cash_before + gross - fee
    );
    assert!(world.venue_balance(&desk, Wallet::Market) >= 0);
    assert_eq!(world.tape.entries.len(), tape_before + 1);
    let print = world.tape.entries.last().expect("tape print");
    assert_eq!(print.venue, Venue::Market);
    assert_eq!(print.buyer_id, buyer);
    assert_eq!(print.seller_id, desk);
    assert!(
        world
            .owned_stacks(&buyer)
            .iter()
            .any(|s| s.sku == sku && s.qty == 1)
    );
    assert_eq!(world.supply_ledger_summary().live_units, live_before + 1);
    world
        .validate_supply_ledger()
        .expect("ledger valid after ask fill");
    let state = world.market.skus.get(&sku).expect("traded state touched");
    assert!(state.volume_qty >= 1);
    assert!(!state.candles.is_empty());
    assert_eq!(
        state
            .recent_trades
            .last()
            .and_then(|t| t.maker_order_id.as_deref()),
        Some(ask.quote_id.as_str())
    );
    assert!(world.agent_financials(&desk).is_some());
    // Bid side fill: profile sells owned units into a derived desk bid.
    let bid = world.liquidity_book(&sku).expect("book").bids[0].clone();
    let bid_desk = bid.owner_id.clone();
    world
        .mint_stack(&seller, &sku, 2, 100, "test_seed", None, None)
        .expect("seller seed stack");
    let seller_cash_before = world.venue_balance(&seller, Wallet::Market);
    let bid_desk_cash_before = world.venue_balance(&bid_desk, Wallet::Market);
    let mut sell = market_order("sell", &sku, 1, bid.price_cents);
    sell.quote_id = Some(bid.quote_id.clone());
    let sold = world
        .place_order(&seller, &sell, world.world_time_ms)
        .expect("bid fill");
    let sell_trade = &sold.trades[0];
    let sell_fee = world.seller_fee_cents(&seller, bid.price_cents);
    assert_eq!(sell_trade.buyer_id, bid_desk);
    assert_eq!(sell_trade.seller_id, seller);
    assert_eq!(
        world.venue_balance(&seller, Wallet::Market),
        seller_cash_before + bid.price_cents - sell_fee
    );
    assert_eq!(
        world.venue_balance(&bid_desk, Wallet::Market),
        bid_desk_cash_before - bid.price_cents
    );
    assert!(world.venue_balance(&bid_desk, Wallet::Market) >= 0);
    assert!(
        world
            .owned_stacks(&bid_desk)
            .iter()
            .any(|s| s.sku == sku && s.qty >= 1)
    );
    world
        .validate_supply_ledger()
        .expect("ledger valid after bid fill");
}

#[test]
fn unique_desk_ask_fill_materializes_concrete_deterministic_instance() {
    let (mut world, _) = enabled_world(736);
    let buyer = funded_profile(&mut world, "T35 Unique Buyer");
    let sku = tradable_skus(&world)
        .into_iter()
        .find(|sku| {
            !world.sku_is_stackable(sku)
                && world
                    .liquidity_book(sku)
                    .is_ok_and(|book| book.executable && !book.asks.is_empty())
        })
        .expect("unique SKU with derived asks");
    let ask = world.liquidity_book(&sku).expect("book").asks[0].clone();
    assert_eq!(ask.qty, 1);
    let unique_before = world.supply_float_view(&sku).unique_units;
    let live_before = world.supply_float_view(&sku).live_units;
    let mut request = market_order("buy", &sku, 1, ask.price_cents);
    request.quote_id = Some(ask.quote_id.clone());
    let outcome = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("unique ask fill");
    assert_eq!(outcome.trades.len(), 1);
    assert_eq!(outcome.trades[0].seller_id, ask.owner_id);
    let owned: Vec<_> = world
        .owned_instances(&buyer)
        .into_iter()
        .filter(|instance| instance.sku == sku)
        .collect();
    assert_eq!(owned.len(), 1);
    assert!(owned[0].id.starts_with("inst_"));
    assert!(owned[0].unlock_at_ms.is_some());
    assert_eq!(owned[0].source, "market");
    let view = world.supply_float_view(&sku);
    assert_eq!(view.unique_units, unique_before + 1);
    assert_eq!(view.live_units, live_before + 1);
    world
        .validate_supply_ledger()
        .expect("ledger valid after unique ask fill");
    let mandate = world
        .liquidity
        .mandates
        .values()
        .find(|mandate| mandate.sku == sku && mandate.desk_actor == ask.owner_id)
        .expect("unique desk mandate");
    assert_eq!(mandate.lazy_issued_units, 1);
    assert!(
        world
            .liquidity_book(&sku)
            .expect("book")
            .find_quote(&ask.quote_id)
            .is_none()
    );
}

#[test]
fn self_trade_is_skipped_and_desk_capacity_never_oversells() {
    let (mut world, _) = enabled_world(734);
    let buyer = funded_profile(&mut world, "T35 Self Buyer");
    let sku = stackable_ask_sku(&world);
    let book = world.liquidity_book(&sku).expect("book");
    let ask = book.asks[0].clone();
    let taker_desk = ask.owner_id.clone();
    // A desk buying from itself skips its own ask and fills another desk's ask.
    let mut self_request = market_order(
        "buy",
        &sku,
        1,
        book.asks
            .iter()
            .map(|l| l.price_cents)
            .max()
            .unwrap_or(ask.price_cents)
            + 1,
    );
    self_request.quote_id = None;
    let outcome = world
        .place_order(&taker_desk, &self_request, world.world_time_ms)
        .expect("other desk provides liquidity");
    assert!(!outcome.trades.is_empty());
    for trade in &outcome.trades {
        assert_eq!(trade.buyer_id, taker_desk);
        assert_ne!(trade.seller_id, taker_desk, "self-trade must be skipped");
        assert_ne!(trade.buyer_id, trade.seller_id);
    }
    assert!(
        world
            .tape
            .entries
            .iter()
            .all(|entry| entry.buyer_id != entry.seller_id)
    );
    // Oversized buy is bounded by finite desk lazy capacity, never negative.
    let total_ask_capacity: u64 = book.asks.iter().map(|level| level.qty).sum();
    let huge_qty = i64::try_from(total_ask_capacity + 50).unwrap_or(500);
    let max_price = book.asks.last().map_or(ask.price_cents, |l| l.price_cents) + 100;
    let huge = market_order("buy", &sku, huge_qty, max_price);
    let filled = world
        .place_order(&buyer, &huge, world.world_time_ms)
        .expect("partial liquidity fill");
    let filled_qty: u64 = filled.trades.iter().map(|t| t.qty).sum();
    assert!(filled_qty > 0);
    assert!(filled_qty <= total_ask_capacity);
    for mandate in world.liquidity.mandates.values().filter(|m| m.sku == sku) {
        assert!(mandate.lazy_issued_units <= mandate.lazy_baseline_units.max(1));
    }
    for bot in world
        .bots
        .bots
        .values()
        .filter(|b| b.archetype == "market_maker")
    {
        assert!(world.venue_balance(&bot.actor_id, Wallet::Market) >= 0);
    }
    world
        .validate_supply_ledger()
        .expect("ledger valid after capacity bound");
}

#[test]
fn warm_up_generates_real_market_prints_for_daybreak_and_tide_and_desks() {
    let (mut world, _) = enabled_world(730);
    let daybreak_actor = world
        .firm_actor_id("daybreak_flips")
        .expect("daybreak flips present");
    let tide_actor = world
        .firm_actor_id("tide_market")
        .expect("tide market present");
    world.advance_ticks(144);
    let market_prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.venue == Venue::Market)
        .collect();
    let total_qty: u64 = market_prints.iter().map(|entry| entry.qty).sum();
    assert!(
        !market_prints.is_empty(),
        "warm-up must produce Market prints"
    );
    assert!(total_qty > 0);
    for entry in &market_prints {
        assert_ne!(entry.buyer_id, entry.seller_id, "no fake/self prints");
        assert!(
            world.profile(&entry.buyer_id).is_some()
                || world
                    .bots
                    .bots
                    .values()
                    .any(|bot| bot.actor_id == entry.buyer_id)
                || world.venue_accounts.accounts.contains_key(&entry.buyer_id)
        );
        assert!(
            world.profile(&entry.seller_id).is_some()
                || world
                    .bots
                    .bots
                    .values()
                    .any(|bot| bot.actor_id == entry.seller_id)
                || world.venue_accounts.accounts.contains_key(&entry.seller_id)
        );
    }
    for actor in [&daybreak_actor, &tide_actor] {
        let actor_prints = market_prints
            .iter()
            .filter(|entry| entry.buyer_id == *actor || entry.seller_id == *actor)
            .count();
        assert!(
            actor_prints > 0,
            "firm actor {actor} must have >=1 Market print, got {actor_prints}"
        );
    }
    for firm_id in ["daybreak_flips", "tide_market"] {
        let profile = world
            .agent_public_profile_view(firm_id, world.world_time_ms)
            .expect("public profile");
        assert!(profile.public_stats.prints > 0, "{firm_id} prints");
        assert!(profile.public_stats.volume_cents > 0, "{firm_id} volume");
    }
    // Market makers/daybreak/tide have non-zero rival/accounting stats.
    for actor in [&daybreak_actor, &tide_actor] {
        let fin = world.agent_financials(actor).expect("financials");
        assert!(
            fin.net_worth_cents > 0 && fin.market_cents >= 0 && fin.fees_cents >= 0,
            "actor {actor} financial stats"
        );
    }
    let warm_print_count = market_prints.len();
    let warm_qty = total_qty;
    drop(market_prints);
    world.advance_ticks(1);
    // Static runtime support (see activity checks below) must not leave
    // negative balances or fake ledger drift.
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        assert!(world.venue_balance(&bot.actor_id, Wallet::Market) >= 0);
        assert!(world.venue_balance(&bot.actor_id, Wallet::Vault) >= 0);
    }
    world
        .validate_supply_ledger()
        .expect("ledger valid after warm-up");
    let supply = money_supply(&world);
    assert_eq!(supply.conservation_residual_cents, 0);
    eprintln!(
        "T35 warm-up: {warm_print_count} Market prints, {warm_qty} qty, daybreak/tide prints ok"
    );
}

#[test]
fn snapshot_roundtrip_preserves_liquidity_state_index_and_bounded_size() {
    let (mut world, catalog, content) = enabled_world_with(735, |_| {});
    let buyer = funded_profile(&mut world, "T35 Snapshot Buyer");
    let sku = stackable_ask_sku(&world);
    let ask = world.liquidity_book(&sku).expect("book").asks[0].clone();
    let mut request = market_order("buy", &sku, 1, ask.price_cents);
    request.quote_id = Some(ask.quote_id.clone());
    world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("fill before snapshot");
    let equity_before = world.liquidity.clone();
    let book_before = world.liquidity_book(&sku).expect("book before");
    let orders_before = world.market.orders.len();
    let value = world.to_snapshot_value().expect("snapshot value");
    let snapshot_bytes = serde_json::to_vec(&value).expect("bytes").len();
    let mut loaded = World::from_snapshot_value(value).expect("decode");
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert!(loaded.market.book_index_consistent());
    assert_eq!(loaded.liquidity, equity_before);
    assert_eq!(loaded.market.orders.len(), orders_before);
    let book_after = loaded.liquidity_book(&sku).expect("book after");
    assert_eq!(book_after, book_before);
    assert!(loaded.liquidity.mandates.len() <= 8);
    assert!(
        snapshot_bytes < 32_000_000,
        "snapshot too large: {snapshot_bytes}"
    );
    eprintln!(
        "T35 snapshot: {snapshot_bytes} bytes, orders {}, mandates {}",
        orders_before,
        loaded.liquidity.mandates.len()
    );
}
