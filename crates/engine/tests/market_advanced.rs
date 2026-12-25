//! Ladder, iceberg, basket, Global Tape and candle invariants.

mod common;

use domain::enums::{Difficulty, Venue};
use engine::WorldError;
use engine::market::CandleInterval;
use engine::market::requests::{BasketLegRequest, BasketRequest, LadderRequest, OrderRequest};
use engine::market::state::{IcebergStatus, OrderStatus};
use engine::mib::MibSignal;
use engine::tape::TapeFilter;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STACK: &str = "sticker-34_stack";
const KEY: &str = "key-1385_stack";

fn profile(world: &mut World, name: &str, difficulty: Difficulty) -> String {
    world
        .create_profile(name, difficulty, None, T0)
        .expect("profile")
        .id
}

fn order(kind: &str, side: &str, sku: &str, price: Option<i64>, qty: i64) -> OrderRequest {
    OrderRequest {
        kind: kind.into(),
        side: side.into(),
        sku: sku.into(),
        price_cents: price,
        qty,
        ..OrderRequest::default()
    }
}

fn market(side: &str, sku: &str, qty: i64, confirm: Option<i64>) -> OrderRequest {
    let mut req = order("market", side, sku, None, qty);
    if side == "buy" {
        req.max_price_per_unit_cents = confirm;
    } else {
        req.min_price_per_unit_cents = confirm;
    }
    req
}

#[test]
fn ladder_preview_children_escrow_and_cancel() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 20, 0, "test", None, None)
        .expect("stack");

    let req = LadderRequest {
        side: "sell".into(),
        sku: STACK.into(),
        total_qty: 6,
        start_price_cents: Some(1000),
        end_price_cents: Some(1200),
        steps: 3,
        distribution: "equal".into(),
        ..LadderRequest::default()
    };
    let preview = world.preview_ladder(&alice, &req).expect("preview");
    assert_eq!(preview.children.len(), 3);
    assert_eq!(preview.children[0].price_cents, 1000);
    assert_eq!(preview.children[1].price_cents, 1100);
    assert_eq!(preview.children[2].price_cents, 1200);
    assert_eq!(
        preview.children.iter().map(|c| c.qty).collect::<Vec<_>>(),
        vec![2, 2, 2]
    );
    assert_eq!(preview.total_gross_cents, 6_600);
    assert_eq!(preview.total_escrow_required_units, 6);
    assert_eq!(preview.total_escrow_required_cents, 0);

    let created = world.create_ladder(&alice, &req, T0).expect("ladder");
    assert_eq!(created.ladder.status, "open");
    assert_eq!(created.ladder.children.len(), 3);
    assert_eq!(created.orders.len(), 3);
    assert_eq!(world.available_units(&alice, STACK, true), 14);
    let book = world.order_book(STACK, None, 20).expect("book");
    assert_eq!(book.asks.len(), 3);
    assert_eq!(book.asks[0].price_cents, 1000);
    assert_eq!(book.asks[0].qty, 2);
    assert_eq!(book.asks[0].order_count, 1);

    let cancelled = world
        .cancel_ladder(&alice, &created.ladder.id, T0)
        .expect("cancel");
    assert_eq!(cancelled.cancelled_orders, 3);
    assert_eq!(cancelled.released_units, 6);
    assert_eq!(cancelled.ladder.status, "cancelled");
    assert_eq!(world.available_units(&alice, STACK, true), 20);
    assert!(
        world
            .order_book(STACK, None, 20)
            .expect("book")
            .asks
            .is_empty()
    );
    // Idempotent ladder cancel.
    let again = world
        .cancel_ladder(&alice, &created.ladder.id, T0)
        .expect("idempotent");
    assert_eq!(again.cancelled_orders, 0);

    // Buy ladder escrows the summed child notional and returns it on cancel.
    let buy_req = LadderRequest {
        side: "buy".into(),
        sku: STACK.into(),
        total_qty: 2,
        start_price_cents: Some(500),
        end_price_cents: Some(600),
        steps: 2,
        distribution: "equal".into(),
        ..LadderRequest::default()
    };
    let before = world.profile(&bob).expect("bob").balances.market_cents;
    let buy_created = world.create_ladder(&bob, &buy_req, T0).expect("buy ladder");
    let bob_profile = world.profile(&bob).expect("bob");
    assert_eq!(bob_profile.escrow.market_cents, 1100);
    assert_eq!(bob_profile.balances.market_cents, before - 1100);
    assert_eq!(buy_created.orders.len(), 2);
    let cancelled_buy = world
        .cancel_ladder(&bob, &buy_created.ladder.id, T0)
        .expect("cancel buy");
    assert_eq!(cancelled_buy.cancelled_orders, 2);
    assert_eq!(cancelled_buy.released_cents, 1100);
    let bob_profile = world.profile(&bob).expect("bob");
    assert_eq!(bob_profile.escrow.market_cents, 0);
    assert_eq!(bob_profile.balances.market_cents, before);
}

#[test]
fn ladder_distribution_validation() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 20, 0, "test", None, None)
        .expect("stack");
    let base = LadderRequest {
        side: "sell".into(),
        sku: STACK.into(),
        total_qty: 5,
        start_price_cents: Some(100),
        end_price_cents: Some(300),
        steps: 3,
        distribution: "manual".into(),
        quantities: Some(vec![1, 2, 2]),
        ..LadderRequest::default()
    };
    let manual_preview = world.preview_ladder(&alice, &base).expect("manual preview");
    assert_eq!(
        manual_preview
            .children
            .iter()
            .map(|c| c.qty)
            .collect::<Vec<_>>(),
        vec![1, 2, 2]
    );
    let mut bad_manual = base.clone();
    bad_manual.quantities = Some(vec![1, 1, 1]);
    assert!(matches!(
        world.preview_ladder(&alice, &bad_manual),
        Err(WorldError::InvalidLadder(_))
    ));
    let linear = LadderRequest {
        distribution: "linear".into(),
        quantities: None,
        total_qty: 9,
        steps: 3,
        ..base.clone()
    };
    let linear_preview = world.preview_ladder(&alice, &linear).expect("linear");
    assert_eq!(
        linear_preview.children.iter().map(|c| c.qty).sum::<u64>(),
        9
    );
    assert!(
        linear_preview
            .children
            .windows(2)
            .all(|w| w[0].qty < w[1].qty)
    );
    let exp = LadderRequest {
        distribution: "exponential".into(),
        ..linear
    };
    let exp_preview = world.preview_ladder(&alice, &exp).expect("exp");
    assert_eq!(exp_preview.children.iter().map(|c| c.qty).sum::<u64>(), 9);
    let mut bad_dist = base.clone();
    bad_dist.distribution = "random".into();
    assert!(matches!(
        world.preview_ladder(&alice, &bad_dist),
        Err(WorldError::InvalidDistribution(_))
    ));
    let mut bad_steps = base;
    bad_steps.steps = 1;
    assert!(matches!(
        world.preview_ladder(&alice, &bad_steps),
        Err(WorldError::InvalidLadder(_))
    ));
}

#[test]
fn iceberg_tip_visibility_refill_priority_escrow_and_cancel() {
    // Priority: tip refill must lose time priority to newer orders at same price.
    let (mut world, _) = common::market_world(T0);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    let bot1 = "bot:ice1";
    let bot2 = "bot:ice2";
    world
        .mint_stack(bot1, STACK, 4, 0, "test", None, None)
        .expect("stack");
    world
        .mint_stack(bot2, STACK, 4, 0, "test", None, None)
        .expect("stack");
    let mut req1 = order("iceberg", "sell", STACK, Some(100), 4);
    req1.tip_qty = Some(1);
    let ice1 = world.place_order(bot1, &req1, T0).expect("ice1");
    let ice2 = world.place_order(bot2, &req1, T0).expect("ice2");
    assert_eq!(ice1.order.remaining_qty, 1);
    assert_eq!(ice1.order.escrow_units, 1);
    assert_eq!(ice1.iceberg.as_ref().expect("ice").hidden_qty, 3);
    let book = world.order_book(STACK, None, 20).expect("book");
    assert_eq!(book.asks.len(), 1);
    assert_eq!(book.asks[0].qty, 2); // two visible tips only

    let buy1 = world
        .place_order(&bob, &market("buy", STACK, 1, Some(100)), T0)
        .expect("buy tip1");
    assert_eq!(buy1.trades.len(), 1);
    assert_eq!(
        buy1.trades[0].maker_order_id.as_deref(),
        Some(ice1.order.id.as_str())
    );
    // ice1 refilled with a new child id and lost priority to ice2.
    let ice1_group = world
        .icebergs_for_owner(bot1)
        .into_iter()
        .next()
        .expect("ice1 group");
    assert_eq!(ice1_group.filled_qty, 1);
    assert_eq!(ice1_group.hidden_qty, 2);
    let new_child = ice1_group.current_order_id.clone().expect("refilled child");
    assert_ne!(new_child, ice1.order.id);
    let buy2 = world
        .place_order(&bob, &market("buy", STACK, 1, Some(100)), T0)
        .expect("buy tip2");
    assert_eq!(
        buy2.trades[0].maker_order_id.as_deref(),
        Some(ice2.order.id.as_str())
    );
}

#[test]
fn iceberg_tip_visibility_escrow_and_cancel() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("stack");
    let mut ice_req = order("iceberg", "sell", STACK, Some(1000), 5);
    ice_req.tip_qty = Some(2);
    let placed = world.place_order(&alice, &ice_req, T0).expect("iceberg");
    let group = placed.iceberg.clone().expect("group");
    assert_eq!(group.total_qty, 5);
    assert_eq!(group.hidden_qty, 3);
    assert_eq!(placed.order.remaining_qty, 2);
    let book = world.order_book(STACK, None, 20).expect("book");
    assert_eq!(book.asks[0].qty, 2);
    assert_eq!(world.available_units(&alice, STACK, true), 0);
    let fill1 = world
        .place_order(&bob, &market("buy", STACK, 2, Some(1000)), T0)
        .expect("fill tip");
    assert_eq!(fill1.trades.len(), 1);
    assert_eq!(fill1.trades[0].qty, 2);
    assert_eq!(world.tape_query(&TapeFilter::default()).total, 1);
    let group = world
        .icebergs_for_owner(&alice)
        .into_iter()
        .next()
        .expect("group");
    assert_eq!(group.filled_qty, 2);
    assert_eq!(group.hidden_qty, 1);
    let current = group.current_order_id.clone().expect("current");
    assert_ne!(current, placed.order.id);
    let book = world.order_book(STACK, None, 20).expect("book");
    assert_eq!(book.asks[0].qty, 2);
    // Partial fill of the refilled tip then cancel whole iceberg.
    let _fill2 = world
        .place_order(&bob, &market("buy", STACK, 1, Some(1000)), T0)
        .expect("fill part");
    assert_eq!(world.tape_query(&TapeFilter::default()).total, 2);
    let cancelled = world
        .cancel_order(&alice, &current, T0)
        .expect("cancel iceberg");
    assert_eq!(cancelled.released_units, 2);
    assert_eq!(
        cancelled.iceberg.as_ref().expect("ice").status,
        IcebergStatus::Cancelled
    );
    assert_eq!(world.available_units(&alice, STACK, true), 2);
    assert!(
        world
            .order_book(STACK, None, 20)
            .expect("book")
            .asks
            .is_empty()
    );
    assert_eq!(world.tape_query(&TapeFilter::default()).total, 2);

    // Buy iceberg locks full total escrow and returns it on cancel.
    let before = world.profile(&bob).expect("bob").balances.market_cents;
    let mut buy_req = order("iceberg", "buy", STACK, Some(500), 5);
    buy_req.tip_qty = Some(2);
    let buy_ice = world.place_order(&bob, &buy_req, T0).expect("buy iceberg");
    let bob_profile = world.profile(&bob).expect("bob");
    assert_eq!(bob_profile.escrow.market_cents, 2500);
    assert_eq!(bob_profile.balances.market_cents, before - 2500);
    assert_eq!(buy_ice.order.escrow_cash_cents, 1000);
    let book = world.order_book(STACK, None, 20).expect("book");
    assert_eq!(book.bids[0].qty, 2);
    let cancelled = world
        .cancel_order(&bob, &buy_ice.order.id, T0)
        .expect("cancel buy ice");
    assert_eq!(cancelled.released_cents, 2500);
    let bob_profile = world.profile(&bob).expect("bob");
    assert_eq!(bob_profile.escrow.market_cents, 0);
    assert_eq!(bob_profile.balances.market_cents, before);
    assert!(
        world
            .order_book(STACK, None, 20)
            .expect("book")
            .bids
            .is_empty()
    );
    assert!(matches!(
        world.place_order(
            &bob,
            &{
                let mut bad = order("iceberg", "sell", STACK, Some(100), 1);
                bad.tip_qty = Some(1);
                bad
            },
            T0
        ),
        Err(WorldError::InvalidIceberg(_))
    ));
}

fn assert_basket_preview(preview: &engine::market::views::BasketPreview) {
    assert_eq!(preview.legs.len(), 3);
    assert!(preview.legs[0].ok);
    assert_eq!(
        preview.legs[0]
            .order_preview
            .as_ref()
            .expect("p")
            .immediate_fill_qty,
        1
    );
    // Same-platform Market sell is unlocked immediately after a Market fill,
    // so the follow-up sell leg is valid too.
    assert!(preview.legs[1].ok);
    assert!(preview.legs[2].ok);
    assert_eq!(preview.failure_count, 0);
    assert!(preview.all_ok);
    assert!(preview.total_estimated_cost_cents > 0);
}

#[test]
fn basket_sequential_results_stop_on_failure_and_cancel_leg() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("stack");
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(100), 1), T0)
        .expect("ask");

    let basket = BasketRequest {
        stop_on_failure: false,
        legs: vec![
            BasketLegRequest {
                kind: "market".into(),
                side: "buy".into(),
                sku: STACK.into(),
                qty: 1,
                max_price_per_unit_cents: Some(100),
                ..BasketLegRequest::default()
            },
            BasketLegRequest {
                kind: "limit".into(),
                side: "sell".into(),
                sku: STACK.into(),
                price_cents: Some(200),
                qty: 1,
                ..BasketLegRequest::default()
            },
            BasketLegRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: STACK.into(),
                price_cents: Some(50),
                qty: 1,
                ..BasketLegRequest::default()
            },
        ],
    };
    let preview = world.preview_basket(&bob, &basket, T0).expect("preview");
    assert_basket_preview(&preview);

    let executed = world.execute_basket(&bob, &basket, T0).expect("execute");
    assert_eq!(executed.executed, 3);
    assert_eq!(executed.failed, 0);
    assert_eq!(executed.skipped, 0);
    assert_eq!(executed.legs[0].status, "executed");
    assert_eq!(executed.legs[0].trades.len(), 1);
    assert_eq!(executed.legs[1].status, "executed");
    assert_eq!(
        executed.legs[1].order.as_ref().expect("sell order").status,
        OrderStatus::Open
    );
    assert_eq!(executed.legs[2].status, "executed");
    let rest_id = executed.legs[2].order.as_ref().expect("order").id.clone();
    assert_eq!(
        executed.legs[2].order.as_ref().expect("order").status,
        OrderStatus::Open
    );
    assert_eq!(world.tape_query(&TapeFilter::default()).total, 1);

    // Stop on failure skips remaining legs; prior legs are not rolled back.
    let stop_basket = BasketRequest {
        stop_on_failure: true,
        legs: vec![
            BasketLegRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: STACK.into(),
                price_cents: Some(0),
                qty: 1,
                ..BasketLegRequest::default()
            },
            BasketLegRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: STACK.into(),
                price_cents: Some(40),
                qty: 1,
                ..BasketLegRequest::default()
            },
        ],
    };
    let preview = world
        .preview_basket(&bob, &stop_basket, T0)
        .expect("preview stop");
    assert!(!preview.legs[0].ok);
    assert!(preview.legs[1].skipped);
    let result = world
        .execute_basket(&bob, &stop_basket, T0)
        .expect("execute stop");
    assert_eq!(result.executed, 0);
    assert_eq!(result.failed, 1);
    assert_eq!(result.skipped, 1);
    assert_eq!(result.legs[1].status, "skipped");
    assert_eq!(
        world.order_view_by_id(&rest_id).expect("rest").status,
        OrderStatus::Open
    );
}

#[test]
fn basket_cancel_leg_and_shape_validation() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("stack");
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(100), 1), T0)
        .expect("ask");
    let rest = world
        .place_order(&bob, &order("limit", "buy", STACK, Some(50), 1), T0)
        .expect("rest bid");
    let rest_id = rest.order.id.clone();
    // Cancel leg in a basket releases escrow.
    let escrow_before = world.profile(&bob).expect("bob").escrow.market_cents;
    let cancel_basket = BasketRequest {
        stop_on_failure: true,
        legs: vec![BasketLegRequest {
            kind: "cancel_order".into(),
            order_id: Some(rest_id.clone()),
            ..BasketLegRequest::default()
        }],
    };
    let cancelled = world
        .execute_basket(&bob, &cancel_basket, T0)
        .expect("cancel leg");
    assert_eq!(cancelled.executed, 1);
    assert_eq!(cancelled.legs[0].released_cents, 50);
    assert_eq!(
        cancelled.legs[0].order.as_ref().expect("order").status,
        OrderStatus::Cancelled
    );
    assert_eq!(
        world.profile(&bob).expect("bob").escrow.market_cents,
        escrow_before - 50
    );
    // Basket shape validation.
    let empty = BasketRequest::default();
    assert!(matches!(
        world.execute_basket(&bob, &empty, T0),
        Err(WorldError::InvalidBasket(_))
    ));
}

#[test]
fn tape_one_print_per_fill_filters_and_pagination() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, STACK, 100, 0, "test", None, None)
        .expect("stack");
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(100), 2), T0)
        .expect("ask");
    let trade1 = world
        .place_order(&bob, &market("buy", STACK, 1, Some(100)), T0)
        .expect("t1");
    let trade2 = world
        .place_order(&bob, &market("buy", STACK, 1, Some(100)), T0)
        .expect("t2");
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(120), 1), T0)
        .expect("ask2");
    let trade3 = world
        .place_order(&bob, &market("buy", STACK, 1, Some(120)), T0)
        .expect("t3");
    assert_eq!(trade1.trades.len(), 1);
    assert_eq!(trade2.trades.len(), 1);
    assert_eq!(trade3.trades.len(), 1);
    let page = world.tape_query(&TapeFilter::default());
    assert_eq!(page.total, 3);
    assert_eq!(page.items.len(), 3);
    assert_eq!(page.items[0].id, 3);
    assert!(
        page.items
            .iter()
            .all(|e| e.venue == Venue::Market && !e.big_print)
    );
    assert_eq!(page.items[0].unit_price_cents, 120);
    assert_eq!(page.items[0].buyer_id, bob);
    assert_eq!(page.items[0].seller_id, alice);
    assert_eq!(page.items[0].fee_cents, 6); // 5% of 120 = 6 exactly

    // Filters: sku, venue, actor, time, pagination.
    let by_sku = world.tape_query(&TapeFilter {
        sku: Some(STACK.into()),
        ..TapeFilter::default()
    });
    assert_eq!(by_sku.total, 3);
    let by_actor = world.tape_query(&TapeFilter {
        actor_id: Some(alice.clone()),
        ..TapeFilter::default()
    });
    assert_eq!(by_actor.total, 3);
    let by_venue = world.tape_query(&TapeFilter {
        venue: Some(Venue::Market),
        ..TapeFilter::default()
    });
    assert_eq!(by_venue.total, 3);
    let by_key = world.tape_query(&TapeFilter {
        sku: Some(KEY.into()),
        ..TapeFilter::default()
    });
    assert_eq!(by_key.total, 0);
    let first_page = world.tape_query(&TapeFilter {
        limit: 2,
        ..TapeFilter::default()
    });
    assert_eq!(
        first_page.items.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![3, 2]
    );
    assert_eq!(first_page.total, 3);
    assert_eq!(first_page.next_cursor, Some(2));
    let next = world.tape_query(&TapeFilter {
        limit: 2,
        before_id: first_page.next_cursor,
        ..TapeFilter::default()
    });
    assert_eq!(next.items.iter().map(|e| e.id).collect::<Vec<_>>(), vec![1]);
    assert_eq!(next.next_cursor, None);
    let future = world.tape_query(&TapeFilter {
        from_ms: Some(T0 + 1),
        ..TapeFilter::default()
    });
    assert_eq!(future.total, 0);
}

#[test]
fn big_print_flag_and_mib_signals() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, STACK, 100, 0, "test", None, None)
        .expect("stack");
    world
        .mint_stack(&alice, STACK, 100, 0, "test", None, None)
        .expect("stack2");
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(1000), 60), T0)
        .expect("big ask");
    let big = world
        .place_order(&bob, &market("buy", STACK, 60, Some(1000)), T0)
        .expect("big trade");
    assert_eq!(big.trades.len(), 1);
    assert!(big.trades[0].big_print);
    let big_page = world.tape_query(&TapeFilter {
        big_only: true,
        ..TapeFilter::default()
    });
    assert_eq!(big_page.total, 1);
    assert_eq!(big_page.items[0].gross_cents, 60_000);
    let signals = world.collect_mib_tick();
    assert!(
        signals.iter().any(
            |s| matches!(s, MibSignal::AttentionSignal { reason, .. } if reason == "big_print")
        )
    );
    assert!(
        signals
            .iter()
            .filter(|s| matches!(s, MibSignal::TapePrint { .. }))
            .count()
            >= 1
    );
    assert!(
        signals
            .iter()
            .any(|s| matches!(s, MibSignal::SupplyChange { .. }))
    );
    assert!(
        signals
            .iter()
            .any(|s| matches!(s, MibSignal::DemandSignal { .. }))
    );
}

#[test]
fn candles_tick_hour_day_aggregation_and_stats() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, STACK, 20, 0, "test", None, None)
        .expect("stack");
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(100), 1), T0)
        .expect("ask1");
    world
        .place_order(&bob, &market("buy", STACK, 1, Some(100)), T0)
        .expect("t1");
    world.advance_ticks(3);
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(120), 2), T0)
        .expect("ask2");
    world
        .place_order(&bob, &market("buy", STACK, 2, Some(120)), T0)
        .expect("t2");
    let five = world
        .candles(STACK, CandleInterval::FiveMinutes, 500)
        .expect("5m");
    assert_eq!(five.len(), 2);
    assert_eq!(five[0].open_cents, 100);
    assert_eq!(five[0].close_cents, 100);
    assert_eq!(five[0].volume_qty, 1);
    assert_eq!(five[1].open_cents, 120);
    assert_eq!(five[1].high_cents, 120);
    assert_eq!(five[1].low_cents, 120);
    assert_eq!(five[1].volume_qty, 2);
    assert_eq!(five[1].volume_gross_cents, 240);
    assert_eq!(five[1].trades, 1);
    let hourly = world
        .candles(STACK, CandleInterval::OneHour, 500)
        .expect("1h");
    assert_eq!(hourly.len(), 1);
    assert_eq!(hourly[0].open_cents, 100);
    assert_eq!(hourly[0].high_cents, 120);
    assert_eq!(hourly[0].low_cents, 100);
    assert_eq!(hourly[0].close_cents, 120);
    assert_eq!(hourly[0].volume_qty, 3);
    assert_eq!(hourly[0].volume_gross_cents, 340);
    assert_eq!(hourly[0].trades, 2);
    world.advance_ticks(12);
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(110), 1), T0)
        .expect("ask3");
    world
        .place_order(&bob, &market("buy", STACK, 1, Some(110)), T0)
        .expect("t3");
    let five = world
        .candles(STACK, CandleInterval::FiveMinutes, 500)
        .expect("5m");
    assert_eq!(five.len(), 3);
    let hourly = world
        .candles(STACK, CandleInterval::OneHour, 500)
        .expect("1h");
    assert_eq!(hourly.len(), 2);
    assert_eq!(hourly[1].open_cents, 110);
    assert_eq!(hourly[1].volume_qty, 1);
    let daily = world
        .candles(STACK, CandleInterval::OneDay, 500)
        .expect("1d");
    assert_eq!(daily.len(), 1);
    assert_eq!(daily[0].open_cents, 100);
    assert_eq!(daily[0].high_cents, 120);
    assert_eq!(daily[0].low_cents, 100);
    assert_eq!(daily[0].close_cents, 110);
    assert_eq!(daily[0].volume_qty, 4);
    assert_eq!(daily[0].volume_gross_cents, 450);
    assert_eq!(daily[0].trades, 3);

    let quote = world.quote(STACK, None).expect("quote");
    assert_eq!(quote.volume_24h_qty, 4);
    assert_eq!(quote.volume_24h_gross_cents, 450);
    assert_eq!(quote.high_24h_cents, Some(120));
    assert_eq!(quote.low_24h_cents, Some(100));
    assert_eq!(quote.change_24h_bps, Some(1000));
    assert_eq!(quote.change_7d_bps, Some(1000));
    assert_eq!(quote.sparkline.len(), 3);
    assert_eq!(quote.sparkline.last(), Some(&110));
    assert_eq!(quote.last_price_cents, Some(110));
    // Limit bounds are respected.
    assert_eq!(
        world
            .candles(STACK, CandleInterval::FiveMinutes, 1)
            .expect("limit")
            .len(),
        1
    );
}

#[test]
fn deterministic_seed_helper_creates_two_sided_liquidity() {
    let (mut world, _) = common::market_world(T0);
    let seeded = world
        .seed_deterministic_liquidity(3, 2, T0)
        .expect("seed helper");
    assert_eq!(seeded, 3);
    let open_orders: Vec<_> = world
        .market
        .orders
        .values()
        .filter(|order| order.status.is_open())
        .collect();
    assert_eq!(open_orders.len(), 6);
    let seeded_skus: Vec<_> = {
        let mut set = std::collections::BTreeSet::new();
        for order in &open_orders {
            set.insert(order.sku.clone());
        }
        set.into_iter().collect()
    };
    for sku in seeded_skus {
        let quote = world.quote(&sku, None).expect("quote");
        assert!(quote.best_bid_cents.is_some());
        assert!(quote.best_ask_cents.is_some());
        assert!(quote.best_bid_cents.unwrap() < quote.best_ask_cents.unwrap());
    }
}
