//! T34 indexed per-SKU order book tests: consistency, price-time priority,
//! iceberg refills, self-trade/promo guards, hydration rebuild and complexity
//! bounds for large synthetic books.

mod common;

use std::collections::BTreeMap;

use domain::enums::Difficulty;
use engine::market::matching::{SimFill, SimMatch, simulate_match, simulate_match_with_stats};
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::market::state::{
    IcebergStatus, MarketState, Order, OrderEscrow, OrderKind, OrderSide, OrderStatus,
};
use engine::market::{
    BookQueryStats, OrderBookLevel, OrderSource, aggregate_levels, aggregate_levels_with_stats,
    best_bid_ask, level_order_ids, level_owners,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STACK: &str = "sticker-34_stack";

fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

fn mint_stock(world: &mut World, owner: &str, qty: u64) {
    world
        .mint_stack(owner, STACK, qty, 0, "test_stock", None, None)
        .expect("mint stock");
}

fn limit(side: &str, price: i64, qty: i64) -> OrderRequest {
    OrderRequest {
        kind: "limit".into(),
        side: side.into(),
        sku: STACK.into(),
        price_cents: Some(price),
        qty,
        ..OrderRequest::default()
    }
}

fn iceberg(side: &str, price: i64, qty: i64, tip: i64) -> OrderRequest {
    OrderRequest {
        kind: "iceberg".into(),
        side: side.into(),
        sku: STACK.into(),
        price_cents: Some(price),
        qty,
        tip_qty: Some(tip),
        ..OrderRequest::default()
    }
}

fn market(side: &str, qty: i64, confirm: i64) -> OrderRequest {
    let mut request = OrderRequest {
        kind: "market".into(),
        side: side.into(),
        sku: STACK.into(),
        qty,
        ..OrderRequest::default()
    };
    if side == "buy" {
        request.max_price_per_unit_cents = Some(confirm);
    } else {
        request.min_price_per_unit_cents = Some(confirm);
    }
    request
}

fn raw_order(
    id: &str,
    owner: &str,
    sku: &str,
    side: OrderSide,
    price: i64,
    qty: u64,
    seq: u64,
) -> Order {
    Order {
        id: id.to_string(),
        owner_id: owner.to_string(),
        sku: sku.to_string(),
        side,
        kind: OrderKind::Limit,
        price_cents: Some(price),
        qty,
        remaining_qty: qty,
        filled_qty: 0,
        filled_notional_cents: 0,
        status: OrderStatus::Open,
        created_at_ms: T0,
        updated_at_ms: T0,
        seq,
        ladder_id: None,
        iceberg_id: None,
        escrow: OrderEscrow::default(),
        budget_charged_cents: 0,
        budget_week: 0,
    }
}

fn reference_levels(
    market_state: &MarketState,
    sku: &str,
    side: OrderSide,
    viewer: Option<&str>,
    depth: Option<usize>,
) -> Vec<OrderBookLevel> {
    let mut buckets: BTreeMap<i64, (u64, usize, u64)> = BTreeMap::new();
    for order in market_state.orders.values() {
        if order.sku != sku
            || order.side != side
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.kind != OrderKind::Limit
        {
            continue;
        }
        let Some(price) = order.price_cents else {
            continue;
        };
        let entry = buckets.entry(price).or_insert((0, 0, 0));
        entry.0 = entry.0.saturating_add(order.remaining_qty);
        entry.1 += 1;
        if viewer.is_some_and(|owner| order.owner_id == owner) {
            entry.2 = entry.2.saturating_add(order.remaining_qty);
        }
    }
    let levels: Vec<(i64, (u64, usize, u64))> = match side {
        OrderSide::Buy => buckets.into_iter().rev().collect(),
        OrderSide::Sell => buckets.into_iter().collect(),
    };
    let mut cumulative = 0u64;
    levels
        .into_iter()
        .take(depth.unwrap_or(usize::MAX))
        .map(|(price_cents, (qty, order_count, own_qty))| {
            cumulative = cumulative.saturating_add(qty);
            OrderBookLevel {
                price_cents,
                qty,
                order_count,
                cumulative_qty: cumulative,
                own_qty,
                market_maker_qty: 0,
                market_maker_order_count: 0,
            }
        })
        .collect()
}

/// Legacy full-scan matching reference (pre-T34 semantics).
#[allow(clippy::too_many_lines)]
fn reference_simulate(
    market_state: &MarketState,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
) -> SimMatch {
    struct Entry {
        order_id: String,
        owner_id: String,
        price_cents: i64,
        seq: u64,
        remaining_qty: u64,
        iceberg_id: Option<String>,
        hidden_qty: u64,
        tip_qty: u64,
    }
    fn allowed(taker_side: OrderSide, price: i64, limit: Option<i64>) -> bool {
        match (taker_side, limit) {
            (_, None) => true,
            (OrderSide::Buy, Some(max)) => price <= max,
            (OrderSide::Sell, Some(min)) => price >= min,
        }
    }
    let opposite = taker_side.opposite();
    let mut entries = Vec::new();
    let mut skipped_own = false;
    for order in market_state.orders.values() {
        if order.sku != sku
            || order.side != opposite
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.kind != OrderKind::Limit
        {
            continue;
        }
        let Some(price) = order.price_cents else {
            continue;
        };
        if !allowed(taker_side, price, price_limit) {
            continue;
        }
        if order.owner_id == taker_owner {
            skipped_own = true;
            continue;
        }
        let (hidden_qty, tip_qty) = order
            .iceberg_id
            .as_deref()
            .and_then(|id| market_state.icebergs.get(id))
            .filter(|group| group.status == IcebergStatus::Open)
            .map_or((0, 0), |group| (group.hidden_qty, group.tip_qty));
        entries.push(Entry {
            order_id: order.id.clone(),
            owner_id: order.owner_id.clone(),
            price_cents: price,
            seq: order.seq,
            remaining_qty: order.remaining_qty,
            iceberg_id: order.iceberg_id.clone(),
            hidden_qty,
            tip_qty,
        });
    }
    let best_price_cents = entries.iter().fold(None, |best: Option<i64>, entry| {
        Some(match best {
            Some(current)
                if (taker_side == OrderSide::Buy && entry.price_cents < current)
                    || (taker_side == OrderSide::Sell && entry.price_cents > current) =>
            {
                entry.price_cents
            }
            Some(current) => current,
            None => entry.price_cents,
        })
    });
    let max_seq = entries.iter().map(|e| e.seq).max().unwrap_or(0);
    let mut synthetic_seq = max_seq.saturating_add(1).max(market_state.next_seq);
    let mut remaining = qty;
    let mut fills = Vec::new();
    let mut gross_cents = 0i64;
    while remaining > 0 {
        let mut best: Option<usize> = None;
        for (index, entry) in entries.iter().enumerate() {
            if entry.remaining_qty == 0 {
                continue;
            }
            best = Some(match best {
                None => index,
                Some(current_index) => {
                    let current = &entries[current_index];
                    let better_price = match taker_side {
                        OrderSide::Buy => entry.price_cents < current.price_cents,
                        OrderSide::Sell => entry.price_cents > current.price_cents,
                    };
                    if better_price
                        || (entry.price_cents == current.price_cents
                            && (entry.seq < current.seq
                                || (entry.seq == current.seq && entry.order_id < current.order_id)))
                    {
                        index
                    } else {
                        current_index
                    }
                }
            });
        }
        let Some(index) = best else {
            break;
        };
        let fill_qty = remaining.min(entries[index].remaining_qty);
        fills.push(SimFill {
            maker_order_id: entries[index].order_id.clone(),
            maker_owner_id: entries[index].owner_id.clone(),
            price_cents: entries[index].price_cents,
            qty: fill_qty,
        });
        remaining -= fill_qty;
        gross_cents = gross_cents.saturating_add(
            entries[index]
                .price_cents
                .saturating_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX)),
        );
        let entry = &mut entries[index];
        entry.remaining_qty -= fill_qty;
        if entry.remaining_qty == 0 && entry.iceberg_id.is_some() && entry.hidden_qty > 0 {
            let tip = entry.tip_qty.min(entry.hidden_qty);
            entry.hidden_qty -= tip;
            entry.seq = synthetic_seq;
            synthetic_seq = synthetic_seq.saturating_add(1);
            entry.remaining_qty = tip;
        }
    }
    SimMatch {
        filled_qty: qty - remaining,
        remaining_qty: remaining,
        gross_cents,
        best_price_cents,
        fills,
        skipped_own,
    }
}

fn assert_index_consistent(world: &World) {
    assert!(
        world.market.book_index_consistent(),
        "market book index diverged from raw orders"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn fifo_cancel_middle_partial_fills_and_depth_views() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice");
    let bob = profile(&mut world, "Bob");
    let carol = profile(&mut world, "Carol");
    for owner in [&alice, &bob, &carol] {
        mint_stock(&mut world, owner, 20);
    }
    let s1 = world
        .place_order(&alice, &limit("sell", 1000, 3), T0)
        .expect("s1")
        .order
        .id;
    let s2 = world
        .place_order(&bob, &limit("sell", 1000, 2), T0)
        .expect("s2")
        .order
        .id;
    let s3 = world
        .place_order(&carol, &limit("sell", 1000, 2), T0)
        .expect("s3")
        .order
        .id;
    let b1 = world
        .place_order(&bob, &limit("buy", 950, 4), T0)
        .expect("b1")
        .order
        .id;
    let b2 = world
        .place_order(&carol, &limit("buy", 990, 1), T0)
        .expect("b2")
        .order
        .id;
    assert_index_consistent(&world);

    let asks = aggregate_levels(
        &world.market,
        STACK,
        OrderSide::Sell,
        Some(&alice),
        Some(10),
    );
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].price_cents, 1000);
    assert_eq!(asks[0].qty, 7);
    assert_eq!(asks[0].order_count, 3);
    assert_eq!(asks[0].own_qty, 3);
    assert_eq!(asks[0].cumulative_qty, 7);
    assert_eq!(
        level_order_ids(&world.market, STACK, OrderSide::Sell, 1000),
        vec![s1.clone(), s2.clone(), s3.clone()]
    );

    let bids = aggregate_levels(&world.market, STACK, OrderSide::Buy, None, Some(10));
    let reference_bids = reference_levels(&world.market, STACK, OrderSide::Buy, None, Some(10));
    assert_eq!(bids, reference_bids);
    assert_eq!(
        bids.iter().map(|l| l.price_cents).collect::<Vec<_>>(),
        vec![990, 950]
    );
    assert_eq!(bids[0].cumulative_qty, 1);
    assert_eq!(bids[1].cumulative_qty, 5);
    assert_eq!(
        best_bid_ask(&world.market, STACK, None),
        (Some(990), Some(1000))
    );

    // Cancel the middle FIFO queue entry.
    world.cancel_order(&bob, &s2, T0).expect("cancel middle");
    assert_index_consistent(&world);
    let asks = aggregate_levels(&world.market, STACK, OrderSide::Sell, None, Some(10));
    assert_eq!(asks[0].qty, 5);
    assert_eq!(asks[0].order_count, 2);

    // Partial fill hits s1 first, leaving its remainder ahead of s3.
    let fill1 = world
        .place_order(&bob, &limit("buy", 1000, 2), T0)
        .expect("partial buy");
    assert_index_consistent(&world);
    assert_eq!(fill1.trades.len(), 1);
    assert_eq!(fill1.trades[0].maker_order_id.as_deref(), Some(s1.as_str()));
    assert_eq!(fill1.trades[0].qty, 2);
    let asks = aggregate_levels(&world.market, STACK, OrderSide::Sell, None, Some(10));
    assert_eq!(asks[0].qty, 3);
    assert_eq!(asks[0].order_count, 2);

    // Next fill completes s1 remainder first then reaches s3.
    let fill2 = world
        .place_order(&bob, &limit("buy", 1000, 2), T0)
        .expect("second buy");
    assert_index_consistent(&world);
    assert_eq!(
        fill2
            .trades
            .iter()
            .map(|t| (t.maker_order_id.clone(), t.qty))
            .collect::<Vec<_>>(),
        vec![(Some(s1.clone()), 1), (Some(s3.clone()), 1)]
    );
    let asks = aggregate_levels(&world.market, STACK, OrderSide::Sell, None, Some(10));
    assert_eq!(asks[0].qty, 1);
    assert_eq!(asks[0].order_count, 1);
    assert_eq!(asks[0].own_qty, 0);

    // Own-order markers and bid depth remain consistent.
    let bids = aggregate_levels(&world.market, STACK, OrderSide::Buy, Some(&bob), Some(10));
    assert_eq!(
        bids,
        reference_levels(&world.market, STACK, OrderSide::Buy, Some(&bob), Some(10))
    );
    assert!(world.market.orders.contains_key(&b1) || world.market.orders[&b1].remaining_qty == 0);
    let _ = b2;
}

#[test]
fn iceberg_refill_loses_time_priority_and_restays_visible() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice");
    let bob = profile(&mut world, "Bob");
    let carol = profile(&mut world, "Carol");
    mint_stock(&mut world, &alice, 20);
    mint_stock(&mut world, &bob, 20);
    let iceberg_id = world
        .place_order(&alice, &iceberg("sell", 1000, 5, 2), T0)
        .expect("iceberg")
        .iceberg
        .expect("iceberg view")
        .id;
    let normal_id = world
        .place_order(&bob, &limit("sell", 1000, 3), T0)
        .expect("normal ask")
        .order
        .id;
    let first_child = world.market.icebergs[&iceberg_id]
        .current_order_id
        .clone()
        .expect("tip order");
    assert_index_consistent(&world);

    let book = world.order_book(STACK, None, 20).expect("book");
    assert_eq!(book.asks.len(), 1);
    assert_eq!(book.asks[0].qty, 5, "only visible tips are on the book");
    assert_eq!(book.asks[0].order_count, 2);

    // Buy 4: consumes the 2-unit tip, then the normal order (2 of 3) because
    // the iceberg refill gets a fresh sequence number behind the normal ask.
    let outcome = world
        .place_order(&carol, &market("buy", 4, 1000), T0)
        .expect("buy 4");
    assert_index_consistent(&world);
    let makers: Vec<(Option<String>, u64)> = outcome
        .trades
        .iter()
        .map(|t| (t.maker_order_id.clone(), t.qty))
        .collect();
    assert_eq!(
        makers,
        vec![(Some(first_child.clone()), 2), (Some(normal_id.clone()), 2)]
    );
    let refilled_child = world.market.icebergs[&iceberg_id]
        .current_order_id
        .clone()
        .expect("refilled child");
    assert_ne!(refilled_child, first_child);
    assert_ne!(
        world.market.orders[&refilled_child].seq,
        world.market.orders[&first_child].seq
    );
    assert!(world.market.orders[&refilled_child].seq > world.market.orders[&normal_id].seq);

    // Next buy hits remaining normal ask first, then the refilled tip.
    let outcome2 = world
        .place_order(&carol, &market("buy", 3, 1000), T0)
        .expect("buy 3");
    assert_index_consistent(&world);
    let makers2: Vec<(Option<String>, u64)> = outcome2
        .trades
        .iter()
        .map(|t| (t.maker_order_id.clone(), t.qty))
        .collect();
    assert_eq!(
        makers2,
        vec![(Some(normal_id), 1), (Some(refilled_child), 2)]
    );
    let book = world
        .order_book(STACK, None, 20)
        .expect("book after refill");
    assert_eq!(book.asks[0].qty, 1, "new refill tip of 1 remains visible");
    assert_eq!(book.asks[0].order_count, 1);
    assert_eq!(
        world.market.orders[&world.market.icebergs[&iceberg_id]
            .current_order_id
            .clone()
            .expect("open tip")]
            .remaining_qty,
        1
    );
}

#[test]
fn self_trade_skips_own_order_and_continues_to_next_maker() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice");
    let bob = profile(&mut world, "Bob");
    mint_stock(&mut world, &alice, 10);
    mint_stock(&mut world, &bob, 10);
    let own_ask = world
        .place_order(&alice, &limit("sell", 900, 2), T0)
        .expect("own ask")
        .order
        .id;
    let other_ask = world
        .place_order(&bob, &limit("sell", 1000, 3), T0)
        .expect("other ask")
        .order
        .id;
    assert_index_consistent(&world);

    let sim = simulate_match(&world.market, STACK, OrderSide::Buy, &alice, Some(1000), 2);
    let reference = reference_simulate(&world.market, STACK, OrderSide::Buy, &alice, Some(1000), 2);
    assert_eq!(sim, reference);
    assert!(sim.skipped_own);
    assert_eq!(sim.best_price_cents, Some(1000));
    assert_eq!(sim.fills.len(), 1);
    assert_eq!(sim.fills[0].maker_order_id, other_ask);
    assert_eq!(sim.fills[0].maker_owner_id, bob);

    let preview = world
        .preview_order(&alice, &limit("buy", 1000, 2))
        .expect("preview");
    assert!(preview.self_match_skipped);
    assert_eq!(preview.best_price_cents, Some(1000));
    assert_eq!(preview.immediate_fill_qty, 2);
    assert_eq!(preview.immediate_gross_cents, 2000);

    let outcome = world
        .place_order(&alice, &limit("buy", 1000, 2), T0)
        .expect("buy");
    assert_index_consistent(&world);
    assert_eq!(outcome.trades.len(), 1);
    assert_eq!(
        outcome.trades[0].maker_order_id.as_deref(),
        Some(other_ask.as_str())
    );
    assert_eq!(outcome.order.status, OrderStatus::Filled);
    assert_eq!(world.market.orders[&own_ask].remaining_qty, 2);
}

#[test]
fn automated_promo_guards_are_preserved_by_index_matching() {
    // Scenario A: an automated taker buy skips a resting sell escrow that
    // carries promo-purchased units and fills the next normal ask.
    let (mut world, _) = common::market_world(T0);
    let seller = profile(&mut world, "Promo Seller");
    let normal_seller = profile(&mut world, "Normal Seller");
    let venue = "bot_test_automated_buyer".to_string();
    engine::economy::ensure_funded_venue_seed_account(&mut world, &venue, T0).expect("venue");
    mint_stock(&mut world, &seller, 5);
    mint_stock(&mut world, &normal_seller, 5);
    {
        let world_ptr = &mut world;
        for stack in world_ptr.inventory.stacks.values_mut() {
            if stack.owner_id == seller && stack.sku == STACK {
                stack.promo_purchase = true;
            }
        }
    }
    let promo_ask = world
        .place_order(&seller, &limit("sell", 900, 2), T0)
        .expect("promo ask")
        .order
        .id;
    let normal_ask = world
        .place_order(&normal_seller, &limit("sell", 1000, 2), T0)
        .expect("normal ask")
        .order
        .id;
    assert_index_consistent(&world);
    let aggressive = world
        .place_order(&venue, &limit("buy", 1000, 2), T0)
        .expect("automated buy");
    assert_index_consistent(&world);
    assert_eq!(aggressive.trades.len(), 1);
    assert_eq!(
        aggressive.trades[0].maker_order_id.as_deref(),
        Some(normal_ask.as_str())
    );
    assert_eq!(aggressive.trades[0].unit_price_cents, 1000);
    assert_eq!(world.market.orders[&promo_ask].remaining_qty, 2);

    // Scenario B: a promo-tagged taker sell does not fill an automated resting
    // bid even though it crosses on price; the sell rests.
    let (mut world2, _) = common::market_world(T0);
    let seller2 = profile(&mut world2, "Promo Taker");
    let venue2 = "bot_test_automated_maker".to_string();
    engine::economy::ensure_funded_venue_seed_account(&mut world2, &venue2, T0).expect("venue2");
    mint_stock(&mut world2, &seller2, 5);
    for stack in world2.inventory.stacks.values_mut() {
        if stack.owner_id == seller2 && stack.sku == STACK {
            stack.promo_purchase = true;
        }
    }
    let auto_bid = world2
        .place_order(&venue2, &limit("buy", 1000, 2), T0)
        .expect("auto bid")
        .order
        .id;
    assert_index_consistent(&world2);
    let promo_sell = world2
        .place_order(&seller2, &limit("sell", 1000, 2), T0)
        .expect("promo sell");
    assert_index_consistent(&world2);
    assert!(
        promo_sell.trades.is_empty(),
        "automated bid must skip promo taker"
    );
    assert_eq!(promo_sell.order.status, OrderStatus::Open);
    assert_eq!(world2.market.orders[&auto_bid].remaining_qty, 2);
    let asks = aggregate_levels(&world2.market, STACK, OrderSide::Sell, None, Some(5));
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].qty, 2);
}

#[test]
fn owner_source_levels_are_not_hardcoded_to_legacy_market_maker_actor() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice");
    let desk = "bot_desk_liquidity_account";
    engine::economy::ensure_funded_venue_seed_account(&mut world, desk, T0).expect("desk account");
    mint_stock(&mut world, &alice, 4);
    mint_stock(&mut world, desk, 4);
    world
        .place_order(&alice, &limit("sell", 1000, 2), T0)
        .expect("alice ask");
    let desk_order = world
        .place_order(desk, &limit("sell", 1000, 3), T0)
        .expect("desk ask")
        .order
        .id;
    world
        .market
        .set_book_owner_source(desk, OrderSource::BackedMarketMaker);
    assert_index_consistent(&world);

    let owners = level_owners(&world.market, STACK, OrderSide::Sell, 1000);
    assert_eq!(owners.len(), 2);
    let alice_stats = owners
        .iter()
        .find(|owner| owner.owner_id == alice)
        .expect("alice owner level stats");
    assert_eq!(alice_stats.qty, 2);
    assert_eq!(alice_stats.source, OrderSource::Trader);
    let desk_stats = owners
        .iter()
        .find(|owner| owner.owner_id == desk)
        .expect("desk owner level stats");
    assert_eq!(desk_stats.qty, 3);
    assert_eq!(desk_stats.source, OrderSource::BackedMarketMaker);

    let levels = aggregate_levels(&world.market, STACK, OrderSide::Sell, None, Some(5));
    assert_eq!(levels[0].qty, 5);
    assert_eq!(levels[0].order_count, 2);
    assert_eq!(levels[0].market_maker_qty, 3);
    assert_eq!(levels[0].market_maker_order_count, 1);
    assert!(world.market.orders.contains_key(&desk_order));
}

#[test]
fn hydration_and_rebuild_preserve_index_and_mutations() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice");
    let bob = profile(&mut world, "Bob");
    let carol = profile(&mut world, "Carol");
    mint_stock(&mut world, &alice, 10);
    mint_stock(&mut world, &bob, 10);
    let _ = world
        .place_order(&alice, &limit("sell", 1010, 3), T0)
        .expect("alice ask");
    let bid = world
        .place_order(&bob, &limit("buy", 980, 4), T0)
        .expect("bob bid")
        .order
        .id;
    assert_index_consistent(&world);
    let before_book = world.order_book(STACK, Some(&alice), 10).expect("book");
    let before_sim = simulate_match(&world.market, STACK, OrderSide::Buy, &carol, Some(1100), 2);

    let mut decoded = {
        let snapshot = world.to_snapshot_value().expect("snapshot");
        assert!(
            snapshot
                .get("market")
                .and_then(|market| market.get("book_index"))
                .is_none(),
            "transient book index must not be serialized"
        );
        let decoded = World::from_snapshot_value(snapshot).expect("decode");
        assert_index_consistent(&decoded);
        decoded
    };
    let (catalog_meta, content) = common::load_catalog_and_content(&common::curated_data_dir());
    decoded
        .hydrate_loaded_snapshot(&catalog_meta, &content)
        .expect("hydrate decoded world");
    assert_index_consistent(&decoded);
    let decoded_book = decoded
        .order_book(STACK, Some(&alice), 10)
        .expect("decoded book");
    assert_eq!(decoded_book, before_book);
    let decoded_sim = simulate_match(
        &decoded.market,
        STACK,
        OrderSide::Buy,
        &carol,
        Some(1100),
        2,
    );
    assert_eq!(decoded_sim, before_sim);

    // Mutations on decoded world update the rebuilt index correctly.
    let buy = decoded
        .place_order(&carol, &limit("buy", 1010, 1), T0)
        .expect("decoded buy");
    assert_index_consistent(&decoded);
    assert_eq!(buy.trades.len(), 1);
    decoded
        .cancel_order(&bob, &bid, T0)
        .expect("decoded cancel");
    assert_index_consistent(&decoded);
    let asks = aggregate_levels(&decoded.market, STACK, OrderSide::Sell, None, Some(10));
    assert_eq!(asks[0].qty, 2);

    // Explicit rebuild is idempotent and matches incremental state.
    let expected = decoded.market.book_index_consistent();
    assert!(expected);
    decoded.market.rebuild_book_index();
    assert_index_consistent(&decoded);
    assert_eq!(
        aggregate_levels(&decoded.market, STACK, OrderSide::Sell, None, Some(10)),
        asks
    );
}

fn lcg_next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *state >> 33
}

fn pick_index(value: u64, len: usize) -> usize {
    let len = u64::try_from(len).unwrap_or(1).max(1);
    usize::try_from(value % len).unwrap_or(0)
}

#[test]
#[allow(clippy::too_many_lines)]
fn random_mutation_sequences_match_reference_and_stay_index_consistent() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice");
    let bob = profile(&mut world, "Bob");
    let carol = profile(&mut world, "Carol");
    let owners = [alice.clone(), bob.clone(), carol.clone()];
    for owner in &owners {
        mint_stock(&mut world, owner, 10_000);
    }
    let mut rng = 0x5eed_1234_abcd_9876u64;
    for step in 0..220 {
        let actor = &owners[pick_index(lcg_next(&mut rng), owners.len())];
        let price = 900 + i64::try_from(lcg_next(&mut rng) % 201).unwrap_or(0);
        let qty = 1 + i64::try_from(lcg_next(&mut rng) % 4).unwrap_or(0);
        let action = lcg_next(&mut rng) % 12;
        let result: Result<(), _> = match action {
            0..=2 => world
                .place_order(actor, &limit("buy", price, qty), T0)
                .map(|_| ()),
            3..=5 => world
                .place_order(actor, &limit("sell", price, qty), T0)
                .map(|_| ()),
            6 => world
                .place_order(actor, &market("buy", qty, 1100), T0)
                .map(|_| ()),
            7 => world
                .place_order(actor, &market("sell", qty, 900), T0)
                .map(|_| ()),
            8 => world
                .place_order(actor, &iceberg("sell", price, qty + 2, 1), T0)
                .map(|_| ()),
            10 => world
                .create_ladder(
                    actor,
                    &LadderRequest {
                        side: if lcg_next(&mut rng).is_multiple_of(2) {
                            "buy".into()
                        } else {
                            "sell".into()
                        },
                        sku: STACK.into(),
                        total_qty: 2,
                        start_price_cents: Some(price),
                        end_price_cents: Some(price + 10),
                        steps: 2,
                        distribution: "equal".into(),
                        ..LadderRequest::default()
                    },
                    T0,
                )
                .map(|_| ()),
            _ => {
                let open_ids: Vec<String> = world
                    .market
                    .book_index
                    .open_ids_for_owner(actor)
                    .filter(|id| {
                        world
                            .market
                            .orders
                            .get(*id)
                            .is_some_and(|order| order.status.is_open())
                    })
                    .cloned()
                    .collect();
                if open_ids.is_empty() {
                    world
                        .place_order(actor, &limit("buy", price, qty), T0)
                        .map(|_| ())
                } else {
                    let pick = pick_index(lcg_next(&mut rng), open_ids.len());
                    world.cancel_order(actor, &open_ids[pick], T0).map(|_| ())
                }
            }
        };
        let _ = result;
        assert_index_consistent(&world);
        for side in [OrderSide::Buy, OrderSide::Sell] {
            let actual = aggregate_levels(&world.market, STACK, side, Some(actor), Some(50));
            let expected = reference_levels(&world.market, STACK, side, Some(actor), Some(50));
            assert_eq!(actual, expected, "step {step} side {side:?}");
        }
        let buyer = &owners[pick_index(lcg_next(&mut rng), owners.len())];
        let taker_side = if lcg_next(&mut rng).is_multiple_of(2) {
            OrderSide::Buy
        } else {
            OrderSide::Sell
        };
        let sim_limit = match taker_side {
            OrderSide::Buy => Some(950 + i64::try_from(lcg_next(&mut rng) % 100).unwrap_or(0)),
            OrderSide::Sell => Some(900 + i64::try_from(lcg_next(&mut rng) % 100).unwrap_or(0)),
        };
        let sim_qty = 1 + (lcg_next(&mut rng) % 5);
        let actual = simulate_match(&world.market, STACK, taker_side, buyer, sim_limit, sim_qty);
        let expected =
            reference_simulate(&world.market, STACK, taker_side, buyer, sim_limit, sim_qty);
        assert_eq!(actual, expected, "step {step} taker {taker_side:?}");
        if step % 11 == 0 {
            let request = match taker_side {
                OrderSide::Buy => limit("buy", sim_limit.unwrap_or(1000), 2),
                OrderSide::Sell => limit("sell", sim_limit.unwrap_or(1000), 2),
            };
            if let Ok(preview) = world.preview_order(buyer, &request) {
                let preview_sim =
                    simulate_match(&world.market, STACK, taker_side, buyer, sim_limit, 2);
                assert_eq!(preview.immediate_fill_qty, preview_sim.filled_qty);
                assert_eq!(preview.immediate_gross_cents, preview_sim.gross_cents);
                assert_eq!(preview.best_price_cents, preview_sim.best_price_cents);
                assert_eq!(preview.self_match_skipped, preview_sim.skipped_own);
            }
        }
    }
}

#[test]
fn large_book_queries_visit_only_target_sku_orders() {
    let (mut world, _) = common::market_world(T0);
    let trader = profile(&mut world, "Large Book Trader");
    // 20k unrelated open orders spread across 200 synthetic SKUs.
    for sku_index in 0..200u64 {
        let sku = format!("synthetic_sku_{sku_index:03}");
        for order_index in 0..100u64 {
            let id = format!("ord_big_{sku_index:03}_{order_index:03}");
            let side = if order_index % 2 == 0 {
                OrderSide::Buy
            } else {
                OrderSide::Sell
            };
            let price = 500 + i64::try_from((order_index / 2) % 50).unwrap_or(0);
            let order = raw_order(
                &id,
                &format!("bot_large_{}", order_index % 17),
                &sku,
                side,
                price,
                2,
                sku_index * 1_000 + order_index + 1,
            );
            world.market.orders.insert(id, order);
        }
    }
    // Two target asks and two target bids on STACK.
    for (id, side, price, qty, seq) in [
        ("ord_target_ask_a", OrderSide::Sell, 1000, 4, 900_001),
        ("ord_target_ask_b", OrderSide::Sell, 1010, 5, 900_002),
        ("ord_target_bid_a", OrderSide::Buy, 990, 3, 900_003),
        ("ord_target_bid_b", OrderSide::Buy, 980, 6, 900_004),
    ] {
        world.market.orders.insert(
            id.to_string(),
            raw_order(id, "bot_target", STACK, side, price, qty, seq),
        );
    }
    assert_eq!(world.market.orders.len(), 20_004);
    world.rebuild_market_book_index();
    assert_index_consistent(&world);

    let (sim, sim_stats) =
        simulate_match_with_stats(&world.market, STACK, OrderSide::Buy, "taker", Some(1010), 5);
    assert_eq!(sim_stats.skus_visited, 1);
    assert!(
        sim_stats.orders_visited <= 8,
        "matching touched {} orders",
        sim_stats.orders_visited
    );
    assert!(sim_stats.levels_visited <= 8);
    assert_eq!(sim.filled_qty, 5);
    assert_eq!(sim.fills.len(), 2);
    assert_eq!(sim.fills[0].maker_order_id, "ord_target_ask_a");
    assert_eq!(sim.fills[1].maker_order_id, "ord_target_ask_b");

    let (levels, level_stats) = aggregate_levels_with_stats(
        &world.market,
        STACK,
        OrderSide::Buy,
        Some(&trader),
        Some(10),
    );
    assert_eq!(level_stats.skus_visited, 1);
    assert!(level_stats.orders_visited <= 8);
    assert!(level_stats.levels_visited <= 8);
    assert_eq!(levels.len(), 2);
    assert_eq!(levels[0].price_cents, 990);

    let (preview, preview_stats) = world
        .preview_order_with_stats(&trader, &limit("buy", 1010, 5))
        .expect("preview large book");
    assert_eq!(preview_stats.skus_visited, 1);
    assert!(
        preview_stats.orders_visited <= 16,
        "preview touched {} orders",
        preview_stats.orders_visited
    );
    assert!(preview_stats.levels_visited <= 16);
    assert_eq!(preview.immediate_fill_qty, 5);
    assert_eq!(preview.immediate_gross_cents, 4 * 1000 + 1010);
    let stats: BookQueryStats = preview_stats;
    assert!(stats.total_visits() <= 40);
}
