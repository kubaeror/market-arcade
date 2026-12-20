//! Sequential ladder preview and creation cash/escrow invariants (fix round 1).

mod common;

use domain::enums::Difficulty;
use engine::WorldError;
use engine::market::OrderBookView;
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::market::state::OrderStatus;
use engine::tape::TapeFilter;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STACK: &str = "sticker-34_stack";

fn profile(world: &mut World, name: &str, difficulty: Difficulty) -> String {
    world
        .create_profile(name, difficulty, None, T0)
        .expect("profile")
        .id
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

fn ladder(
    side: &str,
    total_qty: i64,
    start_price: i64,
    end_price: i64,
    steps: i64,
    distribution: &str,
    quantities: Option<Vec<i64>>,
) -> LadderRequest {
    LadderRequest {
        side: side.into(),
        sku: STACK.into(),
        total_qty,
        start_price_cents: Some(start_price),
        end_price_cents: Some(end_price),
        steps,
        distribution: distribution.into(),
        quantities,
        ..LadderRequest::default()
    }
}

fn book(world: &World) -> OrderBookView {
    world.order_book(STACK, None, 20).expect("book")
}

#[test]
fn crossing_buy_ladder_preview_matches_creation_and_uses_price_improvement() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 10, 0, "test", None, None)
        .expect("stack");
    let ask = world
        .place_order(&alice, &limit("sell", 100, 2), T0)
        .expect("ask");
    // Sum of limit notionals is 10000 + 30000 = 40000 > Bob's 35000 balance,
    // but both steps cross the resting 100-cent ask and only cost 200 total.
    let req = ladder("buy", 2, 10_000, 30_000, 2, "manual", Some(vec![1, 1]));
    let preview = world.preview_ladder(&bob, &req).expect("preview");
    assert_eq!(preview.children.len(), 2);
    assert_eq!(preview.children[0].immediate_fill_qty, 1);
    assert_eq!(preview.children[0].escrow_required_cents, 100);
    assert_eq!(preview.children[1].immediate_fill_qty, 1);
    assert_eq!(preview.children[1].escrow_required_cents, 100);
    assert_eq!(preview.total_escrow_required_cents, 200);
    assert_eq!(preview.total_fee_cents, 0);
    assert_eq!(preview.total_escrow_required_units, 0);

    let before = world.profile(&bob).expect("bob").balances.market_cents;
    let created = world
        .create_ladder(&bob, &req, T0)
        .expect("affordable price-improved crossing ladder");
    assert_eq!(created.orders.len(), 2);
    assert!(
        created
            .orders
            .iter()
            .all(|order| order.status == OrderStatus::Filled && order.remaining_qty == 0)
    );
    assert_eq!(created.trades.len(), 2);
    assert_eq!(
        created
            .trades
            .iter()
            .map(|trade| trade.unit_price_cents)
            .collect::<Vec<_>>(),
        vec![100, 100]
    );
    assert_eq!(created.trades.iter().map(|trade| trade.qty).sum::<u64>(), 2);
    let after = world.profile(&bob).expect("bob").balances.market_cents;
    assert_eq!(before - after, preview.total_escrow_required_cents);
    assert_eq!(world.profile(&bob).expect("bob").escrow.market_cents, 0);
    assert_eq!(
        world.order_view_by_id(&ask.order.id).expect("ask").status,
        OrderStatus::Filled
    );
    assert_eq!(world.tape_query(&TapeFilter::default()).total, 2);
}

#[test]
fn crossing_buy_ladder_preview_reflects_consumed_liquidity_and_resting_escrow() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 10, 0, "test", None, None)
        .expect("stack");
    world
        .place_order(&alice, &limit("sell", 100, 1), T0)
        .expect("ask");
    let req = ladder("buy", 2, 5_000, 10_000, 2, "equal", None);
    let preview = world.preview_ladder(&bob, &req).expect("preview");
    assert_eq!(preview.children[0].immediate_fill_qty, 1);
    assert_eq!(preview.children[0].escrow_required_cents, 100);
    // First child consumed the only ask, so the second child rests at 10000.
    assert_eq!(preview.children[1].immediate_fill_qty, 0);
    assert_eq!(preview.children[1].escrow_required_cents, 10_000);
    assert_eq!(preview.total_escrow_required_cents, 10_100);
    assert_eq!(preview.total_fee_cents, 0);

    let before = world.profile(&bob).expect("bob").balances.market_cents;
    let created = world.create_ladder(&bob, &req, T0).expect("ladder");
    assert_eq!(created.orders.len(), 2);
    assert_eq!(created.orders[0].status, OrderStatus::Filled);
    assert_eq!(created.orders[1].status, OrderStatus::Open);
    assert_eq!(created.orders[1].remaining_qty, 1);
    assert_eq!(created.orders[1].escrow_cash_cents, 10_000);
    assert_eq!(created.trades.len(), 1);
    assert_eq!(created.trades[0].unit_price_cents, 100);
    let bob_profile = world.profile(&bob).expect("bob");
    assert_eq!(bob_profile.escrow.market_cents, 10_000);
    assert_eq!(bob_profile.balances.market_cents, before - 10_100);
    assert_eq!(
        before - bob_profile.balances.market_cents,
        preview.total_escrow_required_cents
    );
    let book = book(&world);
    assert_eq!(book.best_bid_cents, Some(10_000));
    assert_eq!(book.bids[0].qty, 1);
    assert!(book.asks.is_empty());
}

#[test]
fn crossing_sell_ladder_preview_is_sequential_across_bids() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 2, 0, "test", None, None)
        .expect("stack");
    let bid1 = world
        .place_order(&bob, &limit("buy", 150, 1), T0)
        .expect("bid1");
    let bid2 = world
        .place_order(&bob, &limit("buy", 120, 1), T0)
        .expect("bid2");
    let req = ladder("sell", 2, 100, 110, 2, "equal", None);
    let preview = world.preview_ladder(&alice, &req).expect("preview");
    assert_eq!(preview.children[0].immediate_fill_qty, 1);
    assert_eq!(preview.children[0].fee_cents, 8); // 5% of 150 = 7.5 -> 8
    // Second step sees bid1 consumed and fills bid2 at 120, not bid1 again.
    assert_eq!(preview.children[1].immediate_fill_qty, 1);
    assert_eq!(preview.children[1].fee_cents, 6); // 5% of 120 = 6
    assert_eq!(preview.total_fee_cents, 14);
    assert_eq!(preview.total_escrow_required_cents, 0);
    assert_eq!(preview.total_escrow_required_units, 2);

    let before = world.profile(&alice).expect("alice").balances.market_cents;
    let created = world.create_ladder(&alice, &req, T0).expect("ladder");
    assert_eq!(created.orders.len(), 2);
    assert!(
        created
            .orders
            .iter()
            .all(|order| order.status == OrderStatus::Filled)
    );
    assert_eq!(created.trades.len(), 2);
    assert_eq!(
        created
            .trades
            .iter()
            .map(|trade| trade.unit_price_cents)
            .collect::<Vec<_>>(),
        vec![150, 120]
    );
    let actual_fees: i64 = created.trades.iter().map(|trade| trade.fee_cents).sum();
    assert_eq!(actual_fees, preview.total_fee_cents);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.market_cents,
        before + 150 - 8 + 120 - 6
    );
    let bob_profile = world.profile(&bob).expect("bob");
    assert_eq!(bob_profile.escrow.market_cents, 0);
    assert_eq!(bob_profile.balances.market_cents, 35_000 - 270);
    assert_eq!(
        world.order_view_by_id(&bid1.order.id).expect("bid1").status,
        OrderStatus::Filled
    );
    assert_eq!(
        world.order_view_by_id(&bid2.order.id).expect("bid2").status,
        OrderStatus::Filled
    );
}

#[test]
fn non_crossing_buy_ladder_unchanged_and_insufficient_funds_reports_total() {
    let (mut world, _) = common::market_world(T0);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    let req = ladder("buy", 2, 500, 600, 2, "equal", None);
    let preview = world.preview_ladder(&bob, &req).expect("preview");
    assert_eq!(preview.children[0].escrow_required_cents, 500);
    assert_eq!(preview.children[1].escrow_required_cents, 600);
    assert_eq!(preview.total_escrow_required_cents, 1_100);
    let before = world.profile(&bob).expect("bob").balances.market_cents;
    let created = world
        .create_ladder(&bob, &req, T0)
        .expect("non-crossing ladder");
    assert!(
        created
            .orders
            .iter()
            .all(|order| order.status == OrderStatus::Open)
    );
    let bob_profile = world.profile(&bob).expect("bob");
    assert_eq!(bob_profile.escrow.market_cents, 1_100);
    assert_eq!(bob_profile.balances.market_cents, before - 1_100);
    assert_eq!(
        before - bob_profile.balances.market_cents,
        preview.total_escrow_required_cents
    );
    let book = book(&world);
    assert_eq!(book.bids.len(), 2);
    assert_eq!(book.bids[0].price_cents, 600);
    assert_eq!(book.bids[1].price_cents, 500);

    let (mut poor_world, _) = common::market_world(T0);
    let poor = profile(&mut poor_world, "Poor", Difficulty::Standard);
    let huge = ladder("buy", 2, 30_000, 40_000, 2, "equal", None);
    let preview = poor_world
        .preview_ladder(&poor, &huge)
        .expect("preview still computes");
    assert_eq!(preview.total_escrow_required_cents, 70_000);
    let err = poor_world
        .create_ladder(&poor, &huge, T0)
        .expect_err("insufficient funds");
    match err {
        WorldError::InsufficientFunds {
            required_cents,
            available_cents,
        } => {
            assert_eq!(required_cents, preview.total_escrow_required_cents);
            assert_eq!(available_cents, 35_000);
        }
        other => panic!("unexpected error: {other}"),
    }
    assert!(poor_world.market.orders.is_empty());
    assert!(poor_world.market.ladders.is_empty());
    let poor_profile = poor_world.profile(&poor).expect("poor");
    assert_eq!(poor_profile.balances.market_cents, 35_000);
    assert_eq!(poor_profile.escrow.market_cents, 0);
}
