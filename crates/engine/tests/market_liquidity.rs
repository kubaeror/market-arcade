//! Task T35: account-backed sharded liquidity desks, derived quotes, finite
//! capacity/reservations, atomic settlement, TTL/revision conflicts, legacy
//! retirement and warm-up prints.

#![allow(clippy::too_many_lines)]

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
    for (wallet, field, target, reference) in [
        (
            domain::enums::Wallet::Market,
            "market",
            1_000_000_000_i64,
            "test_market_liquidity_market",
        ),
        (
            domain::enums::Wallet::Vault,
            "vault",
            1_000_000_000_i64,
            "test_market_liquidity_vault",
        ),
    ] {
        let current = world.profile(&id).map_or(0, |profile| {
            if field == "market" {
                profile.balances.market_cents
            } else {
                profile.balances.vault_cents
            }
        });
        if target > current {
            engine::economy::fund_external_contribution(
                world,
                &id,
                wallet,
                target - current,
                engine::economy::ExternalFundingKind::EntrantCapital,
                Some(reference.to_string()),
                "test liquidity profile funding",
                T0,
            )
            .expect("fund test profile");
        }
    }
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
        matches!(err1, WorldError::MarketQuoteStale { ref reason, .. } if reason == "revision_mismatch")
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
        Err(WorldError::MarketQuoteStale { ref reason, .. }) if reason == "unknown_quote"
    ));
    let ttl = world.rules.simulation.liquidity.quote_ttl_ticks.max(1);
    world.world_time_ms +=
        world.rules.tick_ms.max(1) * (i64::try_from(ttl).unwrap_or(i64::MAX) + 1);
    let err = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect_err("expired quote id must conflict");
    assert!(matches!(
        err,
        WorldError::MarketQuoteStale { ref reason, .. } if reason == "expired"
    ));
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
    // Deterministic repeatability across an identical seeded world.
    let (mut twin, _) = enabled_world(736);
    let twin_buyer = funded_profile(&mut twin, "T35 Unique Buyer");
    let twin_sku = tradable_skus(&twin)
        .into_iter()
        .find(|sku| {
            !twin.sku_is_stackable(sku)
                && twin
                    .liquidity_book(sku)
                    .is_ok_and(|book| book.executable && !book.asks.is_empty())
        })
        .expect("twin unique SKU");
    assert_eq!(twin_sku, sku);
    let twin_ask = twin.liquidity_book(&twin_sku).expect("twin book").asks[0].clone();
    assert_eq!(twin_ask, ask);
    let mut twin_request = market_order("buy", &twin_sku, 1, twin_ask.price_cents);
    twin_request.quote_id = Some(twin_ask.quote_id.clone());
    twin.place_order(&twin_buyer, &twin_request, twin.world_time_ms)
        .expect("twin unique fill");
    let twin_owned: Vec<_> = twin
        .owned_instances(&twin_buyer)
        .into_iter()
        .filter(|instance| instance.sku == twin_sku)
        .collect();
    assert_eq!(twin_owned.len(), 1);
    assert_eq!(
        twin_owned[0], owned[0],
        "unique materialization deterministic"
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

fn warm_up_world_counts(world: &World) -> (usize, u64, usize, usize, i64, i64) {
    let daybreak = world
        .firm_actor_id("daybreak_flips")
        .expect("daybreak actor");
    let tide = world.firm_actor_id("tide_market").expect("tide actor");
    let prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.venue == Venue::Market)
        .collect();
    let qty: u64 = prints.iter().map(|entry| entry.qty).sum();
    let daybreak_prints = prints
        .iter()
        .filter(|entry| entry.buyer_id == daybreak || entry.seller_id == daybreak)
        .count();
    let tide_prints = prints
        .iter()
        .filter(|entry| entry.buyer_id == tide || entry.seller_id == tide)
        .count();
    let daybreak_volume: i64 = prints
        .iter()
        .filter(|entry| entry.buyer_id == daybreak || entry.seller_id == daybreak)
        .map(|entry| entry.gross_cents)
        .sum();
    let tide_volume: i64 = prints
        .iter()
        .filter(|entry| entry.buyer_id == tide || entry.seller_id == tide)
        .map(|entry| entry.gross_cents)
        .sum();
    (
        prints.len(),
        qty,
        daybreak_prints,
        tide_prints,
        daybreak_volume,
        tide_volume,
    )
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
    let daybreak_skus: BTreeSet<String> = market_prints
        .iter()
        .filter(|entry| entry.buyer_id == daybreak_actor || entry.seller_id == daybreak_actor)
        .map(|entry| entry.sku.clone())
        .collect();
    let tide_skus: BTreeSet<String> = market_prints
        .iter()
        .filter(|entry| entry.buyer_id == tide_actor || entry.seller_id == tide_actor)
        .map(|entry| entry.sku.clone())
        .collect();
    assert!(!daybreak_skus.is_empty(), "daybreak must trade on Market");
    assert!(!tide_skus.is_empty(), "tide must trade on Market");
    let shared_skus: Vec<String> = daybreak_skus.intersection(&tide_skus).cloned().collect();
    assert!(
        !shared_skus.is_empty(),
        "Daybreak and Tide must trade a shared SKU through real fills"
    );
    let warm_counts = warm_up_world_counts(&world);
    let warm_print_count = market_prints.len();
    let warm_qty = total_qty;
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
    drop(market_prints);
    for firm_id in ["daybreak_flips", "tide_market"] {
        let profile = world
            .agent_public_profile_view(firm_id, world.world_time_ms)
            .expect("public profile");
        assert!(profile.public_stats.prints > 0, "{firm_id} prints");
        assert!(profile.public_stats.volume_cents > 0, "{firm_id} volume");
        let observation = world
            .leagues
            .rival_capital
            .get(firm_id)
            .expect("rival capital ledger observation");
        assert!(
            observation.net_worth_cents > 0 && observation.cash_cents >= 0,
            "{firm_id} rival capital stats"
        );
    }
    // A real player profile print on the same shared SKU populates the
    // shared-SKU rivalry ledger and score for both Daybreak and Tide.
    let trader = world
        .create_profile(
            "T35 Warmup Trader",
            Difficulty::Standard,
            None,
            world.world_time_ms,
        )
        .expect("profile")
        .id;
    let shared_sku = shared_skus
        .iter()
        .min_by_key(|sku| {
            world
                .liquidity_book(sku)
                .ok()
                .and_then(|book| book.asks.first().map(|level| level.price_cents))
                .unwrap_or(i64::MAX)
        })
        .cloned()
        .expect("shared SKU");
    let share_ask = world.liquidity_book(&shared_sku).expect("book").asks[0].clone();
    let trader_cash = world.venue_balance(&trader, Wallet::Market);
    assert!(
        trader_cash >= share_ask.price_cents,
        "starting trader cash covers shared SKU ask"
    );
    let mut share_request = market_order("buy", &shared_sku, 1, share_ask.price_cents);
    share_request.quote_id = Some(share_ask.quote_id.clone());
    world
        .place_order(&trader, &share_request, world.world_time_ms)
        .expect("real shared-SKU profile print");
    for (firm_id, rival_actor) in [
        ("daybreak_flips", &daybreak_actor),
        ("tide_market", &tide_actor),
    ] {
        let ledger = world.compute_rivalry_ledger(&trader, firm_id);
        assert!(
            ledger.shared_skus.contains(&shared_sku),
            "{firm_id} shared SKU ledger includes {shared_sku}"
        );
        assert!(ledger.profile_volume_cents > 0, "{firm_id} profile volume");
        assert!(ledger.rival_volume_cents > 0, "{firm_id} rival volume");
        assert!(
            ledger.rivalry_score != 0 || ledger.rivalry_label != "Even",
            "{firm_id} rivalry score/label populated: {:?}",
            ledger.rivalry_score
        );
        let profile_view = world
            .rival_profile_view(firm_id, world.world_time_ms)
            .expect("rival profile view");
        assert!(
            profile_view.firm.public_prints > 0,
            "{firm_id} rival profile prints"
        );
        let fin = world
            .agent_financials(rival_actor)
            .expect("rival financials");
        assert!(fin.net_worth_cents > 0);
    }
    let (
        repeat_print_count,
        repeat_qty,
        repeat_daybreak,
        repeat_tide,
        repeat_daybreak_volume,
        repeat_tide_volume,
    ) = {
        let (mut repeat, _) = enabled_world(730);
        repeat.advance_ticks(144);
        warm_up_world_counts(&repeat)
    };
    assert_eq!(
        warm_print_count, repeat_print_count,
        "deterministic print count"
    );
    assert_eq!(warm_qty, repeat_qty, "deterministic print volume");
    assert_eq!(warm_counts.2, repeat_daybreak);
    assert_eq!(warm_counts.3, repeat_tide);
    assert_eq!(warm_counts.4, repeat_daybreak_volume);
    assert_eq!(warm_counts.5, repeat_tide_volume);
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
fn preview_and_execution_match_on_frozen_multi_level_multi_desk_ladder() {
    let (mut world, _, _) = enabled_world_with(740, |config| {
        config.simulation.liquidity.max_quote_units = 2;
        config.simulation.liquidity.levels_per_side = 2;
    });
    let buyer = funded_profile(&mut world, "T35 Frozen Ladder Buyer");
    let sku = stackable_ask_sku(&world);
    let book_before = world.liquidity_book(&sku).expect("book");
    let total_ask_units: u64 = book_before.asks.iter().map(|level| level.qty).sum();
    assert!(total_ask_units >= 4);
    let qty = i64::try_from(total_ask_units.saturating_sub(1).min(8)).unwrap_or(3);
    assert!(qty >= 3);
    let max_price = book_before
        .asks
        .iter()
        .map(|level| level.price_cents)
        .max()
        .expect("ask")
        + 10;
    let request = market_order("buy", &sku, qty, max_price);
    let preview = world.preview_order(&buyer, &request).expect("preview");
    assert_eq!(preview.immediate_fill_qty, u64::try_from(qty).unwrap_or(0));
    let preview_levels: BTreeMap<i64, u64> = preview
        .levels
        .iter()
        .map(|level| (level.price_cents, level.qty))
        .collect();
    assert!(preview_levels.len() >= 2, "preview spans multiple levels");
    let outcome = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("execution");
    let mut actual_levels: BTreeMap<i64, u64> = BTreeMap::new();
    let mut sellers = BTreeSet::new();
    let mut makers = BTreeSet::new();
    let mut actual_gross = 0_i64;
    let mut actual_qty = 0_u64;
    for trade in &outcome.trades {
        *actual_levels.entry(trade.unit_price_cents).or_insert(0) += trade.qty;
        actual_gross = actual_gross.saturating_add(trade.gross_cents);
        actual_qty = actual_qty.saturating_add(trade.qty);
        sellers.insert(trade.seller_id.clone());
        if let Some(maker) = &trade.maker_order_id {
            makers.insert(maker.clone());
        }
    }
    assert_eq!(actual_qty, preview.immediate_fill_qty);
    assert_eq!(actual_gross, preview.immediate_gross_cents);
    assert_eq!(
        actual_levels, preview_levels,
        "preview/execution level parity"
    );
    assert!(
        sellers.len() >= 2,
        "fills span multiple independent desk owners"
    );
    assert!(makers.len() >= 2, "fills span multiple quote ids");
    assert!(!world.liquidity.mandates.is_empty());
    assert!(
        world
            .liquidity
            .mandates
            .values()
            .any(|mandate| mandate.inventory_delta_units != 0)
    );
    let book_after = world.liquidity_book(&sku).expect("book after");
    assert_ne!(
        book_after, book_before,
        "fills update mandate skew/generation after batch"
    );
    assert!(!book_after.bids.is_empty() && !book_after.asks.is_empty());
    assert!(
        book_after.bids[0].price_cents < book_after.asks[0].price_cents,
        "global best bid must stay below best ask"
    );
    // A fresh preview after the batch sees the updated frozen book and still
    // matches execution exactly.
    let next_request = market_order(
        "buy",
        &sku,
        1,
        book_after.asks.last().unwrap().price_cents + 10,
    );
    let next_preview = world
        .preview_order(&buyer, &next_request)
        .expect("next preview");
    let next_outcome = world
        .place_order(&buyer, &next_request, world.world_time_ms)
        .expect("next execution");
    let next_gross: i64 = next_outcome
        .trades
        .iter()
        .map(|trade| trade.gross_cents)
        .sum();
    assert_eq!(next_gross, next_preview.immediate_gross_cents);
}

#[test]
fn low_cash_and_failed_multi_level_derived_fills_are_atomic_and_ledger_green() {
    let (mut world, _, _) = enabled_world_with(741, |config| {
        config.simulation.liquidity.max_quote_units = 2;
        config.simulation.liquidity.levels_per_side = 2;
    });
    let buyer = funded_profile(&mut world, "T35 Atomic Buyer");
    let sku = stackable_ask_sku(&world);
    let book = world.liquidity_book(&sku).expect("book");
    let total_ask_units: u64 = book.asks.iter().map(|level| level.qty).sum();
    let qty = i64::try_from(total_ask_units.min(8)).unwrap_or(4);
    let max_price = book.asks.iter().map(|l| l.price_cents).max().unwrap() + 10;
    let request = market_order("buy", &sku, qty, max_price);
    let preview = world.preview_order(&buyer, &request).expect("preview");
    assert!(preview.immediate_gross_cents > 0);
    // Exact-preview cash succeeds atomically and spends exactly the preview gross.
    world
        .profile_mut(&buyer)
        .expect("profile")
        .balances
        .market_cents = preview.immediate_gross_cents;
    let cash_before = world.venue_balance(&buyer, Wallet::Market);
    let live_before = world.supply_ledger_summary().live_units;
    let tape_before = world.tape.entries.len();
    let outcome = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("exact preview cash fill succeeds atomically");
    let spent: i64 = outcome.trades.iter().map(|trade| trade.gross_cents).sum();
    assert_eq!(spent, preview.immediate_gross_cents);
    assert_eq!(world.venue_balance(&buyer, Wallet::Market), 0);
    assert_eq!(cash_before, preview.immediate_gross_cents);
    assert_eq!(world.tape.entries.len(), tape_before + outcome.trades.len());
    assert!(world.supply_ledger_summary().live_units >= live_before);
    world
        .validate_supply_ledger()
        .expect("ledger valid after atomic fill");
    // One cent short fails before any mutation and leaves the entire world
    // value (accounts, inventory, ledger, mandates, orders, tape, stats) equal.
    let (mut blocked, _, _) = enabled_world_with(742, |config| {
        config.simulation.liquidity.max_quote_units = 2;
        config.simulation.liquidity.levels_per_side = 2;
    });
    let blocked_buyer = funded_profile(&mut blocked, "T35 Blocked Buyer");
    let blocked_sku = stackable_ask_sku(&blocked);
    let blocked_book = blocked.liquidity_book(&blocked_sku).expect("book");
    let blocked_qty = i64::try_from(
        blocked_book
            .asks
            .iter()
            .map(|level| level.qty)
            .sum::<u64>()
            .min(8),
    )
    .unwrap_or(4);
    let blocked_max = blocked_book
        .asks
        .iter()
        .map(|l| l.price_cents)
        .max()
        .unwrap()
        + 10;
    let blocked_request = market_order("buy", &blocked_sku, blocked_qty, blocked_max);
    let blocked_preview = blocked
        .preview_order(&blocked_buyer, &blocked_request)
        .expect("preview");
    blocked
        .profile_mut(&blocked_buyer)
        .expect("profile")
        .balances
        .market_cents = blocked_preview.immediate_gross_cents - 1;
    let before = serde_json::to_value(&blocked).expect("world before");
    let ledger_before = blocked.supply_ledger.clone();
    let mandates_before = blocked.liquidity.mandates.clone();
    let orders_before = blocked.market.orders.len();
    let tape_before = blocked.tape.entries.len();
    let err = blocked
        .place_order(&blocked_buyer, &blocked_request, blocked.world_time_ms)
        .expect_err("one cent short must fail");
    assert!(matches!(err, WorldError::InsufficientFunds { .. }));
    assert_eq!(
        serde_json::to_value(&blocked).expect("world after"),
        before,
        "failed derived fill must leave zero mutation"
    );
    assert_eq!(blocked.supply_ledger, ledger_before);
    assert_eq!(blocked.liquidity.mandates, mandates_before);
    assert_eq!(blocked.market.orders.len(), orders_before);
    assert_eq!(blocked.tape.entries.len(), tape_before);
    blocked
        .validate_supply_ledger()
        .expect("ledger valid after failure");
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

fn assert_minimum_desk_coverage(world: &World, skus: &[String], min_desks: usize) {
    let active_mm: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.actor_id.clone())
        .collect();
    for sku in skus {
        let book = world
            .liquidity_book(sku)
            .unwrap_or_else(|err| panic!("book for {sku}: {err}"));
        assert!(book.executable, "{sku} lacks executable liquidity");
        let bid_owners: BTreeSet<&str> = book.bids.iter().map(|l| l.owner_id.as_str()).collect();
        let ask_owners: BTreeSet<&str> = book.asks.iter().map(|l| l.owner_id.as_str()).collect();
        assert!(
            bid_owners.len() >= min_desks,
            "{sku} bid owners {bid_owners:?} below {min_desks}"
        );
        assert!(
            ask_owners.len() >= min_desks,
            "{sku} ask owners {ask_owners:?} below {min_desks}"
        );
        assert!(bid_owners.iter().all(|owner| active_mm.contains(*owner)));
        assert!(ask_owners.iter().all(|owner| active_mm.contains(*owner)));
    }
}

#[test]
fn lifecycle_retire_birth_replenish_bankrupt_split_reassign_desks_and_keep_two_owners() {
    let (mut world, _) = enabled_world(744);
    let min_desks = usize::from(world.rules.simulation.liquidity.min_desks_per_sku);
    let all = tradable_skus(&world);
    let sample: Vec<String> = all
        .iter()
        .enumerate()
        .filter(|(index, _)| index % (all.len() / 128).max(1) == 0)
        .map(|(_, sku)| sku.clone())
        .collect();
    let sku = stackable_ask_sku(&world);
    let buyer = funded_profile(&mut world, "T35 Lifecycle Buyer");
    let ask = world.liquidity_book(&sku).expect("book").asks[0].clone();
    let mut fill_request = market_order("buy", &sku, 1, ask.price_cents);
    fill_request.quote_id = Some(ask.quote_id.clone());
    world
        .place_order(&buyer, &fill_request, world.world_time_ms)
        .expect("seed mandate");
    assert!(
        world
            .liquidity
            .mandates
            .values()
            .any(|mandate| mandate.desk_actor == ask.owner_id)
    );
    let retired_firm = world
        .firm_id_for_actor_alias(&ask.owner_id)
        .expect("desk firm id");
    assert!(world.retire_agent(&retired_firm, world.world_time_ms + 1));
    assert!(
        !world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == ask.owner_id),
        "retired desk removed from roster"
    );
    assert!(
        !world
            .liquidity
            .mandates
            .values()
            .any(|mandate| mandate.desk_actor == ask.owner_id),
        "stale mandate removed for retired desk"
    );
    for mandate in world.liquidity.mandates.values() {
        assert!(
            world
                .liquidity
                .desks
                .iter()
                .any(|desk| desk.actor_id == mandate.desk_actor),
            "mandate references an inactive/removed desk"
        );
    }
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Birth of a new market maker adds a real desk and preserves coverage.
    let born = world
        .birth_agent("market_maker", world.world_time_ms + 2)
        .expect("market maker birth");
    let born_actor = world.firm_actor_id(&born).expect("born market maker actor");
    assert!(
        world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == born_actor)
    );
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Replenish path (birth_agent_with_pool) also rebuilds the roster.
    let generated_mm = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.archetype == "market_maker"
                && bot.id.starts_with("firm_")
                && bot.actor_id != born_actor
        })
        .map(|bot| bot.id.clone())
        .expect("generated market maker");
    assert!(world.retire_agent(&generated_mm, world.world_time_ms + 3));
    let delay = world.rules.simulation.population.replenish_delay_ticks;
    let tick_ms = u64::try_from(world.rules.tick_ms.max(1)).unwrap_or(300_000);
    let due_now = world.world_time_ms.saturating_add(
        i64::try_from(delay.saturating_add(2).saturating_mul(tick_ms)).unwrap_or(0),
    );
    let replenished = world.replenish_population(due_now);
    assert!(replenished >= 1, "replenishment births a replacement desk");
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Bankrupt path also reassigns/rebuilds without stale owners or mandates.
    let bankrupt_firm = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.archetype == "market_maker"
                && bot.id.starts_with("firm_")
                && bot.id != generated_mm
        })
        .map(|bot| bot.id.clone())
        .expect("second generated market maker");
    let bankrupt_actor = world.firm_actor_id(&bankrupt_firm).expect("actor");
    assert!(world.bankrupt_agent(&bankrupt_firm, world.world_time_ms + 4));
    assert!(
        !world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == bankrupt_actor)
    );
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Split-off of a market-maker parent creates a new real desk account.
    let parent_firm = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.id.clone())
        .expect("parent market maker");
    let child = world
        .split_off_agent(&parent_firm, world.world_time_ms + 5)
        .expect("split-off child");
    let child_actor = world.firm_actor_id(&child).expect("child actor");
    assert!(
        world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == child_actor)
    );
    assert_minimum_desk_coverage(&world, &all, min_desks);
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
