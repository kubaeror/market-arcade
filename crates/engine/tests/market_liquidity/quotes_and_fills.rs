//! Derived quote TTL/conflicts, fills, capacity bounds and snapshot roundtrip.

use domain::enums::{Venue, Wallet};
use engine::WorldError;
use engine::market::OrderSide;
use engine::market::requests::OrderRequest;
use engine::world::World;

use super::support::{
    enabled_world, enabled_world_with, funded_profile, market_order, stackable_ask_sku,
    tradable_skus,
};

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
