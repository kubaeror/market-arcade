//! Market matching, escrow, fees, self-match, IOC and lock invariants.

mod common;

use domain::enums::{Difficulty, LockKind, TradePlatform};
use engine::WorldError;
use engine::market::requests::OrderRequest;
use engine::market::state::OrderStatus;
use engine::market::views::OrderPreview;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STACK: &str = "sticker-34_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";

fn profile(world: &mut World, name: &str, difficulty: Difficulty) -> String {
    world
        .create_profile(name, difficulty, None, T0)
        .expect("profile")
        .id
}

fn limit(side: &str, sku: &str, price: i64, qty: i64, ids: Option<Vec<String>>) -> OrderRequest {
    OrderRequest {
        kind: "limit".into(),
        side: side.into(),
        sku: sku.into(),
        price_cents: Some(price),
        qty,
        instance_ids: ids,
        ..OrderRequest::default()
    }
}

fn market(side: &str, sku: &str, qty: i64, confirm: Option<i64>) -> OrderRequest {
    let mut req = OrderRequest {
        kind: "market".into(),
        side: side.into(),
        sku: sku.into(),
        qty,
        ..OrderRequest::default()
    };
    if side == "buy" {
        req.max_price_per_unit_cents = confirm;
    } else {
        req.min_price_per_unit_cents = confirm;
    }
    req
}

fn balance(world: &World, id: &str) -> (i64, i64) {
    let p = world.profile(id).expect("profile");
    (p.balances.market_cents, p.escrow.market_cents)
}

#[test]
fn matching_price_time_partial_price_improvement_fees_and_locks() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    let i1 = world
        .mint_instance(
            &alice,
            UNIQUE,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "test",
            None,
            None,
        )
        .expect("mint");
    let i2 = world
        .mint_instance(
            &alice,
            UNIQUE,
            200_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "test",
            None,
            None,
        )
        .expect("mint");
    // List two instances at 1000 cents each.
    let sell = world
        .place_order(
            &alice,
            &limit("sell", UNIQUE, 1000, 2, Some(vec![i1.clone(), i2.clone()])),
            T0,
        )
        .expect("sell rests");
    assert_eq!(sell.order.status, OrderStatus::Open);
    assert_eq!(sell.order.remaining_qty, 2);
    assert_eq!(sell.order.escrow_units, 2);
    assert!(sell.trades.is_empty());
    assert!(
        world
            .instance(&i1)
            .is_some_and(|i| i.escrow_order_id.is_some())
    );

    // Bob buys 1 with a limit above the ask: price improvement at resting 1000.
    let preview = world
        .preview_order(&bob, &limit("buy", UNIQUE, 1500, 1, None))
        .expect("preview");
    assert_eq!(preview.best_price_cents, Some(1000));
    assert_eq!(preview.immediate_fill_qty, 1);
    assert_eq!(preview.immediate_gross_cents, 1000);
    assert_eq!(preview.resting_qty, 0);
    assert_eq!(preview.escrow_required_cents, 1000);
    assert_eq!(preview.lock_ms, 1_800_000);
    let buy = world
        .place_order(&bob, &limit("buy", UNIQUE, 1500, 1, None), T0)
        .expect("buy");
    assert_eq!(buy.order.status, OrderStatus::Filled);
    assert_eq!(buy.order.filled_qty, 1);
    assert_eq!(buy.trades.len(), 1);
    assert_eq!(buy.trades[0].unit_price_cents, 1000);
    // Standard fee below $1,000 gross: 5% of 1000 = 50; seller nets 950.
    assert_eq!(buy.trades[0].fee_cents, 50);
    assert_eq!(balance(&world, &bob), (34_000, 0));
    assert_eq!(balance(&world, &alice), (35_950, 0));
    let sell_order = world.order_view_by_id(&sell.order.id).expect("sell view");
    assert_eq!(sell_order.status, OrderStatus::PartiallyFilled);
    assert_eq!(sell_order.remaining_qty, 1);
    assert_eq!(sell_order.escrow_units, 1);
    let bought = world.instance(&i1).expect("instance");
    assert_eq!(bought.owner_id, bob);
    assert_eq!(bought.cost_basis_cents, 1000);
    assert_eq!(bought.unlock_at_ms, Some(T0 + 1_800_000));
    assert_eq!(bought.lock_kind, Some(LockKind::Purchase));
    assert_eq!(bought.escrow_order_id, None);

    // Second instance later fills; seller order ends Filled and book is empty.
    let buy2 = world
        .place_order(&bob, &limit("buy", UNIQUE, 1000, 1, None), T0)
        .expect("buy2");
    assert_eq!(buy2.trades.len(), 1);
    let sell_order = world.order_view_by_id(&sell.order.id).expect("sell view");
    assert_eq!(sell_order.status, OrderStatus::Filled);
    let book = world.order_book(UNIQUE, Some(&bob), 20).expect("book");
    assert!(book.bids.is_empty());
    assert!(book.asks.is_empty());
    assert_eq!(balance(&world, &alice), (36_900, 0));
    assert_eq!(balance(&world, &bob), (33_000, 0));
}

#[test]
fn price_time_priority_and_self_match_skip() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    let bot1 = "bot:maker1";
    let bot2 = "bot:maker2";
    world
        .mint_stack(bot1, STACK, 5, 100, "test", None, None)
        .expect("stack");
    world
        .mint_stack(bot2, STACK, 5, 100, "test", None, None)
        .expect("stack");
    let first = world
        .place_order(bot1, &limit("sell", STACK, 100, 2, None), T0)
        .expect("first ask");
    let second = world
        .place_order(bot2, &limit("sell", STACK, 100, 2, None), T0)
        .expect("second ask");
    let buy = world
        .place_order(&bob, &limit("buy", STACK, 100, 1, None), T0)
        .expect("buy");
    assert_eq!(buy.trades.len(), 1);
    assert_eq!(
        buy.trades[0].maker_order_id.as_deref(),
        Some(first.order.id.as_str())
    );
    assert_eq!(
        world
            .order_view_by_id(&first.order.id)
            .expect("first")
            .remaining_qty,
        1
    );
    assert_eq!(
        world
            .order_view_by_id(&second.order.id)
            .expect("second")
            .remaining_qty,
        2
    );

    // Own resting orders never match themselves.
    world
        .mint_stack(&alice, STACK, 2, 0, "test", None, None)
        .expect("stack");
    let alice_ask = world
        .place_order(&alice, &limit("sell", STACK, 50, 1, None), T0)
        .expect("alice ask");
    let err = world
        .place_order(&alice, &market("buy", STACK, 1, Some(50)), T0)
        .expect_err("self-match market rejected");
    assert_eq!(err, WorldError::SelfMatch);
    // A crossing limit buy skips the own ask and rests instead.
    let alice_bid = world
        .place_order(&alice, &limit("buy", STACK, 55, 1, None), T0)
        .expect("alice bid rests");
    assert_eq!(alice_bid.order.status, OrderStatus::Open);
    assert!(alice_bid.trades.is_empty());
    assert_eq!(
        world
            .order_view_by_id(&alice_ask.order.id)
            .expect("ask")
            .remaining_qty,
        1
    );
    // Book shows the crossed own quotes and marks own quantity for Alice.
    let book = world.order_book(STACK, Some(&alice), 20).expect("book");
    assert_eq!(book.best_ask_cents, Some(50));
    assert_eq!(book.best_bid_cents, Some(55));
    let ask_level = book
        .asks
        .iter()
        .find(|l| l.price_cents == 50)
        .expect("level");
    assert_eq!(ask_level.own_qty, 1);
    assert_eq!(book.own_orders.len(), 2);
}

#[test]
#[allow(clippy::too_many_lines)]
fn ioc_market_orders_partial_slippage_confirm_and_cancel() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Casual);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 10, 0, "test", None, None)
        .expect("stack");
    let ask1 = world
        .place_order(&alice, &limit("sell", STACK, 100, 1, None), T0)
        .expect("ask1");
    let ask2 = world
        .place_order(&alice, &limit("sell", STACK, 120, 1, None), T0)
        .expect("ask2");
    let preview: OrderPreview = world
        .preview_order(&bob, &market("buy", STACK, 2, None))
        .expect("preview");
    assert_eq!(preview.immediate_fill_qty, 2);
    assert_eq!(preview.immediate_gross_cents, 220);
    assert_eq!(preview.average_fill_price_cents, Some(110));
    assert_eq!(preview.worst_fill_price_cents, Some(120));
    assert_eq!(preview.best_price_cents, Some(100));
    assert_eq!(preview.slippage_bps, 1000);
    assert_eq!(preview.confirm_price_cents, Some(120));
    assert_eq!(preview.levels.len(), 2);
    assert_eq!(preview.fee_cents, 0);
    assert_eq!(preview.escrow_required_cents, 220);

    // Missing confirm price is rejected.
    let missing = world
        .place_order(&bob, &market("buy", STACK, 1, None), T0)
        .expect_err("confirm required");
    assert!(matches!(missing, WorldError::InvalidPrice(_)));
    // Confirm below best ask yields no liquidity.
    let none = world
        .place_order(&bob, &market("buy", STACK, 1, Some(90)), T0)
        .expect_err("no liquidity");
    assert_eq!(none, WorldError::NoLiquidity);
    // Partial IOC with cap at first ask: remainder cancelled, no partial debit.
    let partial = world
        .place_order(&bob, &market("buy", STACK, 2, Some(100)), T0)
        .expect("partial IOC");
    assert_eq!(partial.order.status, OrderStatus::Cancelled);
    assert_eq!(partial.order.qty, 2);
    assert_eq!(partial.order.filled_qty, 1);
    assert_eq!(partial.order.remaining_qty, 0);
    assert_eq!(partial.trades.len(), 1);
    assert_eq!(partial.trades[0].unit_price_cents, 100);
    assert_eq!(balance(&world, &bob), (34_900, 0));
    assert_eq!(
        world.order_view_by_id(&ask1.order.id).expect("ask1").status,
        OrderStatus::Filled
    );
    // Second ask still resting; Bob market sells one unit into a bot bid.
    assert_eq!(
        world
            .order_view_by_id(&ask2.order.id)
            .expect("ask2")
            .remaining_qty,
        1
    );

    // A human counterparty bid below the automated retail-ask guard is used
    // here to exercise generic matching/partial-sell behavior.
    let counterparty = profile(&mut world, "Carol", Difficulty::Standard);
    let bid = world
        .place_order(&counterparty, &limit("buy", STACK, 110, 1, None), T0)
        .expect("bid");
    world
        .mint_stack(&bob, STACK, 3, 0, "test", None, None)
        .expect("bob stack");
    let sell_preview = world
        .preview_order(&bob, &market("sell", STACK, 2, Some(100)))
        .expect("sell preview");
    assert_eq!(sell_preview.immediate_fill_qty, 1);
    assert_eq!(sell_preview.immediate_gross_cents, 110);
    assert_eq!(sell_preview.fee_cents, 6); // 5% of 110 = 5.5 -> 6
    assert_eq!(sell_preview.net_proceeds_cents, 104);
    let partial_sell = world
        .place_order(&bob, &market("sell", STACK, 2, Some(100)), T0)
        .expect("partial sell");
    assert_eq!(partial_sell.order.status, OrderStatus::Cancelled);
    assert_eq!(partial_sell.order.filled_qty, 1);
    // Remaining 1 unit of the 2 requested was returned; Bob's earlier
    // Market fill is immediately usable on Market (same platform), so all
    // 3 remaining units are available here while Platform 2 stays locked.
    assert_eq!(
        world.available_units_for(TradePlatform::Market, &bob, STACK, true),
        3
    );
    assert_eq!(world.available_units(&bob, STACK, true), 3);
    assert_eq!(balance(&world, &bob), (34_900 + 104, 0));
    assert_eq!(
        world.order_view_by_id(&bid.order.id).expect("bid").status,
        OrderStatus::Filled
    );

    // Cancel releases remaining buy escrow.
    let rest = world
        .place_order(&bob, &limit("buy", STACK, 80, 2, None), T0)
        .expect("rest bid");
    let after_lock = balance(&world, &bob);
    assert_eq!(after_lock.1, 160);
    let cancelled = world
        .cancel_order(&bob, &rest.order.id, T0)
        .expect("cancel");
    assert_eq!(cancelled.released_cents, 160);
    assert_eq!(balance(&world, &bob), (after_lock.0 + 160, 0));
    assert!(matches!(
        world.cancel_order(&bob, &rest.order.id, T0),
        Err(WorldError::OrderNotOpen)
    ));
    // Foreign order cancellation does not leak existence.
    assert_eq!(
        world
            .cancel_order(&alice, &rest.order.id, T0)
            .expect_err("foreign"),
        WorldError::OrderNotFound
    );
}

#[test]
fn fees_by_difficulty_tier_and_rounding() {
    let (mut world, _) = common::market_world(T0);
    let casual = profile(&mut world, "Casual", Difficulty::Casual);
    let standard = profile(&mut world, "Standard", Difficulty::Standard);
    let hardcore = profile(&mut world, "Hardcore", Difficulty::Hardcore);
    // Fee helper rounding: 99 * 5% = 4.95 -> 5; 99999 * 5% = 4999.95 -> 5000;
    // 100000 * 3% = 3000.
    assert_eq!(world.seller_fee_cents(&standard, 99), 5);
    assert_eq!(world.seller_fee_cents(&standard, 99_999), 5_000);
    assert_eq!(world.seller_fee_cents(&standard, 100_000), 3_000);
    assert_eq!(world.seller_fee_cents(&casual, 99), 3);
    assert_eq!(world.seller_fee_cents(&hardcore, 99), 7);
    assert_eq!(world.seller_fee_cents(&hardcore, 100_000), 4_000);

    // Real fill at 99 cents: buyer pays 99, seller net differs by difficulty.
    for (index, (seller, expected_net)) in [(&casual, 96), (&standard, 94), (&hardcore, 92)]
        .into_iter()
        .enumerate()
    {
        let buyer = profile(&mut world, &format!("Buyer {index}"), Difficulty::Casual);
        world
            .mint_stack(seller, STACK, 1, 0, "test", None, None)
            .expect("stack");
        let ask = world
            .place_order(seller, &limit("sell", STACK, 99, 1, None), T0)
            .expect("ask");
        let before = world.profile(seller).expect("seller").balances.market_cents;
        let fill = world
            .place_order(&buyer, &limit("buy", STACK, 99, 1, None), T0)
            .expect("fill");
        assert_eq!(fill.trades[0].gross_cents, 99);
        assert_eq!(fill.trades[0].fee_cents, 99 - expected_net);
        assert_eq!(
            world.profile(seller).expect("seller").balances.market_cents,
            before + expected_net
        );
        assert_eq!(world.order_view_by_id(&ask.order.id).expect("ask").qty, 1);
    }
}

#[test]
fn validation_errors_and_lock_enforcement() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    let inst = world
        .mint_instance(
            &alice,
            UNIQUE,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "test",
            None,
            None,
        )
        .expect("mint");
    let ask = world
        .place_order(
            &alice,
            &limit("sell", UNIQUE, 1000, 1, Some(vec![inst.clone()])),
            T0,
        )
        .expect("ask");
    let _ = world
        .place_order(&bob, &limit("buy", UNIQUE, 1000, 1, None), T0)
        .expect("buy");

    assert!(matches!(
        world.place_order(&alice, &limit("sell", UNIQUE, 0, 1, None), T0),
        Err(WorldError::InvalidPrice(_))
    ));
    assert!(matches!(
        world.place_order(&alice, &limit("sell", UNIQUE, 10, 0, None), T0),
        Err(WorldError::InvalidQty(_))
    ));
    assert!(matches!(
        world.place_order(&alice, &limit("sell", "missing_sku", 10, 1, None), T0),
        Err(WorldError::InvalidSku(_))
    ));
    assert!(matches!(
        world.place_order(&alice, &limit("hold", UNIQUE, 10, 1, None), T0),
        Err(WorldError::InvalidSide(_))
    ));
    let mut bad_kind = limit("buy", UNIQUE, 10, 1, None);
    bad_kind.kind = "stop".into();
    assert!(matches!(
        world.place_order(&alice, &bad_kind, T0),
        Err(WorldError::InvalidOrderKind(_))
    ));
    let too_expensive = world
        .place_order(&bob, &limit("buy", STACK, 40_000, 1, None), T0)
        .expect_err("insufficient");
    assert!(matches!(
        too_expensive,
        WorldError::InsufficientFunds { .. }
    ));
    // Bob bought UNIQUE on Market: the purchase lock blocks Platform 2 only,
    // so it cannot be sold through a non-Market venue until expiry but can be
    // relisted on Market immediately (same-platform trading is unlocked).
    let locked_for_platform2 = world
        .plan_sell_for(TradePlatform::NonMarket, &bob, UNIQUE, false, 1, None)
        .expect_err("platform2 locked");
    match locked_for_platform2 {
        WorldError::ItemLocked { unlock_at_ms, .. } => assert_eq!(unlock_at_ms, T0 + 1_800_000),
        other => panic!("unexpected error: {other}"),
    }
    world.advance_ticks(5);
    assert!(matches!(
        world.plan_sell_for(TradePlatform::NonMarket, &bob, UNIQUE, false, 1, None),
        Err(WorldError::ItemLocked { .. })
    ));
    let listed = world
        .place_order(&bob, &limit("sell", UNIQUE, 1200, 1, None), T0)
        .expect("market same-platform sell is unlocked immediately");
    assert_eq!(listed.order.status, OrderStatus::Open);
    assert_eq!(ask.order.qty, 1);
    world.advance_ticks(1);
    assert_eq!(
        world.available_units_for(TradePlatform::NonMarket, &bob, UNIQUE, false),
        0,
        "listed instance remains escrowed"
    );
}

#[test]
fn escrow_conservation_and_ledger_on_fill() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("stack");
    let sell = world
        .place_order(&alice, &limit("sell", STACK, 250, 3, None), T0)
        .expect("ask");
    let buy = world
        .place_order(&bob, &limit("buy", STACK, 300, 3, None), T0)
        .expect("bid crosses");
    assert_eq!(
        world
            .order_view_by_id(&sell.order.id)
            .expect("sell")
            .remaining_qty,
        0
    );
    assert_eq!(buy.order.status, OrderStatus::Filled);
    assert_eq!(buy.trades.len(), 1);
    // Bob pays 750 for 3, seller fee 5% = 37.5 -> 38, seller nets 712.
    assert_eq!(buy.trades[0].gross_cents, 750);
    assert_eq!(buy.trades[0].fee_cents, 38);
    assert_eq!(balance(&world, &bob), (35_000 - 750, 0));
    assert_eq!(balance(&world, &alice), (35_000 + 712, 0));
    assert_eq!(
        balance(&world, &bob).0 + balance(&world, &alice).0 + 38,
        70_000
    );
    let fee_entries: Vec<_> = world
        .ledger
        .iter()
        .filter(|entry| {
            entry.kind == engine::LedgerKind::Fee
                && (entry.profile_id == alice || entry.profile_id == bob)
        })
        .collect();
    assert_eq!(fee_entries.len(), 1);
    assert_eq!(fee_entries[0].amount_cents, -38);
    assert_eq!(world.available_units(&bob, STACK, true), 0);
    world.advance_ticks(6);
    assert_eq!(world.available_units(&bob, STACK, true), 3);
    assert_eq!(
        world
            .tape_query(&engine::tape::TapeFilter {
                actor_id: Some(alice.clone()),
                ..Default::default()
            })
            .total,
        1
    );
}

#[test]
fn trade_lock_multiplier_hook_and_retire_cancels_orders() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 1, 0, "test", None, None)
        .expect("stack");
    assert_eq!(world.purchase_lock_ms(), 1_800_000);
    world.active_trade_lock_multiplier_bps = Some(20_000);
    assert_eq!(world.purchase_lock_ms(), 3_600_000);
    let bid = world
        .place_order(&bob, &limit("buy", STACK, 50, 2, None), T0)
        .expect("bid");
    assert_eq!(balance(&world, &bob), (35_000 - 100, 100));
    let sell = world
        .place_order(&alice, &market("sell", STACK, 1, Some(1)), T0)
        .expect("sell into bid");
    assert_eq!(sell.trades.len(), 1);
    let bought_stack = world
        .owned_stacks(&bob)
        .into_iter()
        .next()
        .expect("bought stack")
        .clone();
    assert_eq!(bought_stack.unlock_at_ms, Some(T0 + 3_600_000));
    assert_eq!(
        world
            .order_view_by_id(&bid.order.id)
            .expect("bid")
            .remaining_qty,
        1
    );
    let retired = world.retire_profile(&bob, T0 + 1).expect("retire");
    assert!(retired.retired);
    let view = world.order_view_by_id(&bid.order.id).expect("cancelled");
    assert_eq!(view.status, OrderStatus::Cancelled);
    assert_eq!(balance(&world, &bob), (35_000 - 50, 0));
    assert_eq!(
        world
            .ledger
            .iter()
            .filter(|e| e.kind == engine::LedgerKind::Fee)
            .count(),
        1
    );
}
