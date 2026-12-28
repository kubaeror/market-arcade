//! Task T38: advanced order types, quote frictions, pegged quotes, fee/rebate
//! conservation, deterministic latency queues and trade-hold profiles.
#![allow(clippy::assert_is_empty, clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::market::requests::OrderRequest;
use engine::market::state::{OrderKind, OrderStatus, TriggerReference};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STACK: &str = "sticker-34_stack";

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

fn market_price(side: &str, sku: &str, qty: i64, confirm: i64) -> OrderRequest {
    let mut req = order("market", side, sku, None, qty);
    if side == "buy" {
        req.max_price_per_unit_cents = Some(confirm);
    } else {
        req.min_price_per_unit_cents = Some(confirm);
    }
    req
}

fn set_last_price(world: &mut World, sku: &str, price: i64) {
    let state = world.market.ensure_state(sku).expect("state");
    state.last_price_cents = Some(price);
}

fn total_stack_units(world: &World, owner: &str, sku: &str) -> u64 {
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == owner && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum()
}

fn enable_advanced(world: &mut World) {
    let p = &mut world.rules.simulation.order_profile;
    p.advanced_orders_enabled = true;
    p.stop_orders_enabled = true;
    p.trailing_stop_enabled = true;
    p.pegged_orders_enabled = true;
}

#[test]
fn defaults_preserve_legacy_orders_fees_and_locks() {
    let (world, _) = common::market_world(T0);
    assert!(!world.rules.simulation.order_profile.advanced_orders_enabled);
    assert_eq!(world.purchase_lock_ms(), 1_800_000);
    assert_eq!(world.rules.purchase_lock_ms, 1_800_000);
}

#[test]
fn disabled_features_reject_advanced_kinds_and_preserve_legacy_fee() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Casual);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("mint");
    for (kind, extra) in [
        ("stop", (Some(1100), None, None)),
        ("stop_limit", (Some(1100), None, None)),
        ("trailing_stop", (None, Some(500), None)),
        ("pegged", (None, None, Some(-100))),
    ] {
        let mut req = order(kind, "buy", STACK, Some(1000), 1);
        if kind == "stop" || kind == "stop_limit" {
            req.trigger_price_cents = extra.0;
        }
        if kind == "trailing_stop" {
            req.trail_offset_bps = extra.1;
        }
        if kind == "pegged" {
            req.peg_offset_bps = extra.2;
        }
        let err = world.preview_order(&bob, &req).unwrap_err();
        assert!(
            matches!(err, WorldError::InvalidOrderKind(_)),
            "{kind}: {err:?}"
        );
    }
    // Legacy fee tier (300 bps seller fee) and 30-minute lock still apply.
    let sell = world
        .place_order(&alice, &order("limit", "sell", STACK, Some(1000), 2), T0)
        .expect("sell rest");
    let before_bob = world.profile(&bob).unwrap().balances.market_cents;
    let before_alice = world.profile(&alice).unwrap().balances.market_cents;
    let buy = world
        .place_order(&bob, &market_price("buy", STACK, 2, 1000), T0)
        .expect("buy");
    assert_eq!(buy.trades.len(), 1);
    let trade = &buy.trades[0];
    assert_eq!(trade.fee_cents, 60); // 3% of 2,000
    assert_eq!(trade.buyer_fee_cents, 0);
    assert_eq!(trade.seller_fee_cents, 60);
    assert_eq!(
        world.profile(&bob).unwrap().balances.market_cents,
        before_bob - 2000
    );
    assert_eq!(
        world.profile(&alice).unwrap().balances.market_cents,
        before_alice + 2000 - 60
    );
    assert_eq!(trade.unlock_at_ms, T0 + 1_800_000);
    assert_eq!(sell.order.kind, OrderKind::Limit);
}

#[test]
fn stop_limit_triggers_only_on_condition_and_settles_atomically() {
    let (mut world, _) = common::market_world(T0);
    enable_advanced(&mut world);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 10, 0, "test", None, None)
        .expect("mint");
    set_last_price(&mut world, STACK, 1000);

    // Resting ask at the stop-limit price.
    let ask = world
        .place_order(&alice, &order("limit", "sell", STACK, Some(1200), 2), T0)
        .expect("ask");
    assert_eq!(ask.order.remaining_qty, 2);

    let mut stop = order("stop_limit", "buy", STACK, Some(1200), 2);
    stop.trigger_price_cents = Some(1100);
    stop.trigger_on = Some("last".into());
    let bob_before = world.profile(&bob).unwrap().balances.market_cents;
    let alice_before = world.profile(&alice).unwrap().balances.market_cents;
    let placed = world.place_order(&bob, &stop, T0).expect("place stop");
    assert_eq!(placed.order.kind, OrderKind::StopLimit);
    assert_eq!(placed.order.status, OrderStatus::Open);
    assert_eq!(placed.order.trigger_price_cents, Some(1100));
    assert_eq!(placed.order.trigger_reference, Some(TriggerReference::Last));
    assert_eq!(placed.trades.len(), 0);
    // Off-book: stop order does not appear in the public bid book.
    assert!(world.order_book(STACK, None, 20).unwrap().bids.is_empty());
    assert_eq!(
        world.profile(&bob).unwrap().balances.market_cents,
        bob_before - 2400
    );
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 2400);

    // Below trigger: no trigger, escrow intact.
    set_last_price(&mut world, STACK, 1099);
    world.process_advanced_orders_tick(T0);
    assert_eq!(
        world.market.orders[&placed.order.id].status,
        OrderStatus::Open
    );
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 2400);

    // Trigger fires: original marked Triggered, child limit fills against ask.
    set_last_price(&mut world, STACK, 1100);
    world.process_advanced_orders_tick(T0);
    let original = &world.market.orders[&placed.order.id];
    assert_eq!(original.status, OrderStatus::Triggered);
    let meta = &world.market.stop_orders[&placed.order.id];
    assert!(meta.triggered);
    let child_id = meta.activated_order_id.clone().expect("child order");
    let child = &world.market.orders[&child_id];
    assert_eq!(child.status, OrderStatus::Filled);
    assert_eq!(child.side, engine::market::OrderSide::Buy);
    // Advanced profile active: Bob (taker buyer) pays gross 2,400 + 3% buyer
    // fee (72); Alice (maker seller) pays 0 maker fee.
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 0);
    assert_eq!(
        world.profile(&bob).unwrap().balances.market_cents,
        bob_before - 2400 - 72
    );
    assert_eq!(total_stack_units(&world, &bob, STACK), 2);
    assert_eq!(world.available_units(&alice, STACK, true), 8);
    assert_eq!(
        world.profile(&alice).unwrap().balances.market_cents,
        alice_before + 2400
    );
    // Cancelled stop before trigger returns escrow.
    let mut stop2 = order("stop_limit", "buy", STACK, Some(1000), 1);
    stop2.trigger_price_cents = Some(2000);
    stop2.trigger_on = Some("last".into());
    let before2 = world.profile(&bob).unwrap().balances.market_cents;
    let placed2 = world.place_order(&bob, &stop2, T0).expect("place stop2");
    let cancelled = world
        .cancel_order(&bob, &placed2.order.id, T0)
        .expect("cancel");
    assert!(cancelled.cancelled);
    assert_eq!(cancelled.released_cents, 1000);
    assert_eq!(world.profile(&bob).unwrap().balances.market_cents, before2);
    // Cancellation clears persisted stop/peg/pending metadata entry.
    assert!(!world.market.stop_orders.contains_key(&placed2.order.id));
}

#[test]
fn plain_stop_market_triggers_and_respects_slippage_bound() {
    let (mut world, _) = common::market_world(T0);
    enable_advanced(&mut world);
    let alice = profile(&mut world, "Alice", Difficulty::Casual);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("mint");
    set_last_price(&mut world, STACK, 1000);
    let ask = world
        .place_order(&alice, &order("limit", "sell", STACK, Some(1150), 1), T0)
        .expect("ask");
    let bob_before = world.profile(&bob).unwrap().balances.market_cents;
    let mut stop = order("stop", "buy", STACK, None, 1);
    stop.trigger_price_cents = Some(1100);
    stop.trigger_on = Some("last".into());
    let placed = world.place_order(&bob, &stop, T0).expect("stop");
    assert_eq!(placed.order.kind, OrderKind::Stop);
    assert_eq!(placed.order.price_cents, Some(1210)); // 10% slippage cap
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 1210);
    set_last_price(&mut world, STACK, 1099);
    world.process_advanced_orders_tick(T0);
    assert_eq!(
        world.market.orders[&placed.order.id].status,
        OrderStatus::Open
    );
    set_last_price(&mut world, STACK, 1100);
    world.process_advanced_orders_tick(T0);
    assert_eq!(
        world.market.orders[&placed.order.id].status,
        OrderStatus::Triggered
    );
    let child_id = world.market.stop_orders[&placed.order.id]
        .activated_order_id
        .clone()
        .expect("activated child");
    assert_eq!(world.market.orders[&child_id].status, OrderStatus::Filled);
    assert_eq!(
        world.market.orders[&ask.order.id].status,
        OrderStatus::Filled
    );
    // Fill at 1,150 (inside 1,210 cap) + 3% taker buyer fee (35 half-up).
    assert_eq!(
        world.profile(&bob).unwrap().balances.market_cents,
        bob_before - 1150 - 35
    );
    assert_eq!(total_stack_units(&world, &bob, STACK), 1);
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 0);
}

#[test]
fn trailing_stop_updates_extreme_and_fills_within_slippage_bound() {
    let (mut world, _) = common::market_world(T0);
    enable_advanced(&mut world);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("mint");
    set_last_price(&mut world, STACK, 1000);
    // Resting bid at 1,090 (inside the 10% stop slippage floor from 1,200).
    let bid = world
        .place_order(&bob, &order("limit", "buy", STACK, Some(1090), 1), T0)
        .expect("bid");
    assert_eq!(bid.order.status, OrderStatus::Open);

    let mut trail = order("trailing_stop", "sell", STACK, None, 1);
    trail.trail_offset_bps = Some(1000); // 10%
    trail.trigger_on = Some("last".into());
    let placed = world.place_order(&alice, &trail, T0).expect("place trail");
    assert_eq!(placed.order.kind, OrderKind::TrailingStop);
    assert_eq!(world.available_units(&alice, STACK, true), 4);
    assert_eq!(placed.order.trail_extreme_cents, Some(1000));

    // Price rises to 1,200: extreme trails up, no trigger.
    set_last_price(&mut world, STACK, 1200);
    world.process_advanced_orders_tick(T0);
    assert_eq!(
        world.market.stop_orders[&placed.order.id].trail_extreme_cents,
        Some(1200)
    );
    assert_eq!(
        world.market.orders[&placed.order.id].status,
        OrderStatus::Open
    );

    // 1,100 is above threshold (1,080): no trigger.
    set_last_price(&mut world, STACK, 1100);
    world.process_advanced_orders_tick(T0);
    assert_eq!(
        world.market.orders[&placed.order.id].status,
        OrderStatus::Open
    );

    // 1,079 triggers a market sell; it fills the 1,090 bid (>= floor 1,080).
    let alice_before = world.profile(&alice).unwrap().balances.market_cents;
    let bob_units_before = total_stack_units(&world, &bob, STACK);
    set_last_price(&mut world, STACK, 1079);
    world.process_advanced_orders_tick(T0);
    assert_eq!(
        world.market.orders[&placed.order.id].status,
        OrderStatus::Triggered
    );
    let meta = &world.market.stop_orders[&placed.order.id];
    let child_id = meta.activated_order_id.clone().expect("child filled");
    assert_eq!(world.market.orders[&child_id].status, OrderStatus::Filled);
    assert_eq!(world.available_units(&alice, STACK, true), 4);
    assert_eq!(total_stack_units(&world, &bob, STACK), bob_units_before + 1);
    assert_eq!(
        world.market.orders[&bid.order.id].status,
        OrderStatus::Filled
    );
    let gross = world.market.orders[&child_id].filled_notional_cents;
    assert_eq!(gross, 1090);
    // Taker sell fee = 3% of 1,090 = 32.7 half-up = 33.
    let seller_fee = domain::money::mul_div_half_up(gross, 300, 10_000).unwrap();
    assert_eq!(seller_fee, 33);
    assert_eq!(
        world.profile(&alice).unwrap().balances.market_cents,
        alice_before + gross - seller_fee
    );

    // Trailing order cancelled before trigger returns escrowed units.
    let mut trail2 = order("trailing_stop", "sell", STACK, None, 2);
    trail2.trail_offset_bps = Some(1000);
    trail2.trigger_on = Some("last".into());
    let placed2 = world
        .place_order(&alice, &trail2, T0)
        .expect("place trail2");
    assert_eq!(world.available_units(&alice, STACK, true), 2);
    let cancelled = world
        .cancel_order(&alice, &placed2.order.id, T0)
        .expect("cancel");
    assert_eq!(cancelled.released_units, 2);
    assert_eq!(world.available_units(&alice, STACK, true), 4);
    assert!(!world.market.stop_orders.contains_key(&placed2.order.id));

    // Failed stop activation (no bid liquidity) marks the stop triggered and
    // releases escrowed units with no stranded escrow or partial mutation.
    let mut trail3 = order("trailing_stop", "sell", STACK, None, 1);
    trail3.trail_offset_bps = Some(1000);
    trail3.trigger_on = Some("last".into());
    let placed3 = world
        .place_order(&alice, &trail3, T0)
        .expect("place trail3");
    assert_eq!(world.available_units(&alice, STACK, true), 3);
    set_last_price(&mut world, STACK, 800);
    world.process_advanced_orders_tick(T0);
    let triggered = &world.market.orders[&placed3.order.id];
    assert_eq!(triggered.status, OrderStatus::Triggered);
    assert!(triggered.escrow.is_empty());
    assert!(
        world.market.stop_orders[&placed3.order.id]
            .activated_order_id
            .is_none()
    );
    assert_eq!(world.available_units(&alice, STACK, true), 4);
    engine::invariants::assert_world_sampled(&world).expect("failed stop invariants");
}

#[test]
fn pegged_quote_repositions_within_bounds_and_escrow_conserves() {
    let (mut world, _) = common::market_world(T0);
    let mut profile_cfg = world.rules.simulation.order_profile.clone();
    profile_cfg.advanced_orders_enabled = true;
    profile_cfg.pegged_orders_enabled = true;
    profile_cfg.max_pegged_offset_bps = 500;
    profile_cfg.latency_ticks = 0;
    world.rules.simulation.order_profile = profile_cfg;
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    // Materialize a controlled reference price.
    {
        let state = world.market.ensure_state(STACK).expect("state");
        state.seed_price_cents = 1000;
        state.reference_price_cents = 1000;
        state.reference_anchor_cents = 1000;
        state.fvm_cents = 1000;
        state.fvm_tick_start_cents = 1000;
    }
    let mut req = order("pegged", "buy", STACK, None, 10);
    req.peg_offset_bps = Some(-100); // 1% below reference = 990
    let placed = world.place_order(&bob, &req, T0).expect("peg");
    assert_eq!(placed.order.kind, OrderKind::Limit);
    assert_eq!(placed.order.price_cents, Some(990));
    assert_eq!(placed.order.peg_offset_bps, Some(-100));
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 9900);
    assert_eq!(
        world.order_book(STACK, None, 20).unwrap().bids[0].price_cents,
        990
    );

    // Move the reference up to 1,100 -> peg repositions to 1,089 (within 5%).
    {
        let state = world.market.ensure_state(STACK).expect("state");
        state.reference_price_cents = 1100;
        state.reference_anchor_cents = 1100;
        state.seed_price_cents = 1100;
    }
    world.process_advanced_orders_tick(T0);
    let moved = &world.market.orders[&placed.order.id];
    assert_eq!(moved.price_cents, Some(1089));
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 10_890);
    assert_eq!(
        world.order_book(STACK, None, 20).unwrap().bids[0].price_cents,
        1089
    );
    // Escrow stays exact price*qty.
    assert_eq!(moved.escrow.cash_cents, 10_890);

    // Reference down to 900 -> peg 891; excess escrow released.
    {
        let state = world.market.ensure_state(STACK).expect("state");
        state.reference_price_cents = 900;
        state.reference_anchor_cents = 900;
        state.seed_price_cents = 900;
    }
    world.process_advanced_orders_tick(T0);
    assert_eq!(world.market.orders[&placed.order.id].price_cents, Some(891));
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 8_910);

    // Cancel releases the full remaining escrow.
    let before = world.profile(&bob).unwrap().balances.market_cents;
    let cancelled = world
        .cancel_order(&bob, &placed.order.id, T0)
        .expect("cancel");
    assert_eq!(cancelled.released_cents, 8_910);
    assert_eq!(
        world.profile(&bob).unwrap().balances.market_cents,
        before + 8_910
    );
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 0);
    assert!(!world.market.peg_orders.contains_key(&placed.order.id));

    // Pegged sell repositions off the observed reference while keeping units
    // escrowed, then cancel returns them.
    world
        .mint_stack(&bob, STACK, 2, 0, "test", None, None)
        .expect("mint peg sell");
    let mut sell_peg = order("pegged", "sell", STACK, None, 2);
    sell_peg.peg_offset_bps = Some(100); // 1% above current reference 900 = 909
    let sell_placed = world.place_order(&bob, &sell_peg, T0).expect("pegged sell");
    assert_eq!(sell_placed.order.price_cents, Some(909));
    assert_eq!(world.available_units(&bob, STACK, true), 0);
    {
        let state = world.market.ensure_state(STACK).expect("state");
        state.reference_price_cents = 1200;
        state.reference_anchor_cents = 1200;
        state.seed_price_cents = 1200;
    }
    world.process_advanced_orders_tick(T0);
    assert_eq!(
        world.market.orders[&sell_placed.order.id].price_cents,
        Some(1212)
    );
    assert_eq!(world.available_units(&bob, STACK, true), 0);
    let cancelled_sell = world
        .cancel_order(&bob, &sell_placed.order.id, T0)
        .expect("cancel pegged sell");
    assert_eq!(cancelled_sell.released_units, 2);
    assert_eq!(world.available_units(&bob, STACK, true), 2);
    assert!(!world.market.peg_orders.contains_key(&sell_placed.order.id));
    engine::invariants::assert_world_sampled(&world).expect("peg cancel invariants");
}

#[test]
fn maker_fee_failure_leaves_resting_buy_untouched_and_preview_includes_fee() {
    let (mut world, _) = common::market_world(T0);
    world.rules.simulation.order_profile.advanced_orders_enabled = true;
    world.rules.simulation.order_profile.maker_fee_bps = 500; // 5%
    world.rules.simulation.order_profile.taker_fee_bps = 300; // 3%
    let seller = profile(&mut world, "Seller", Difficulty::Casual);
    let buyer = profile(&mut world, "Buyer", Difficulty::Casual);
    world
        .mint_stack(&seller, STACK, 5, 0, "test", None, None)
        .expect("mint");

    // Preview includes the resting maker-fee reserve alongside notional.
    let preview = world
        .preview_order(&buyer, &order("limit", "buy", STACK, Some(1000), 1))
        .expect("preview");
    assert_eq!(preview.escrow_required_cents, 1050);

    // Buyer rests a bid at 1,000 (escrow locks notional 1,000).
    let bid = world
        .place_order(&buyer, &order("limit", "buy", STACK, Some(1000), 1), T0)
        .expect("bid");
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 1000);
    // Buyer then transfers all remaining wallet cash away; maker fee (50) now
    // lacks funds when the seller hits the bid. (Conserved profile transfer.)
    let buyer_rest = world.profile(&buyer).unwrap().balances.market_cents;
    engine::economy::post_transfer(
        &mut world,
        &buyer,
        &seller,
        Wallet::Market,
        buyer_rest,
        engine::ledger::LedgerKind::MarketSettlement,
        None,
        "test drain available cash",
        T0,
    )
    .expect("drain buyer available cash");
    assert_eq!(world.profile(&buyer).unwrap().balances.market_cents, 0);
    let seller_before = world.available_units(&seller, STACK, true);
    let failed = world
        .place_order(&seller, &market_price("sell", STACK, 1, 1000), T0)
        .unwrap_err();
    assert!(
        matches!(failed, WorldError::InsufficientFunds { .. }),
        "{failed:?}"
    );
    // Failed taker sell rolls back atomically: maker order/escrow untouched,
    // seller items untouched, no tape print/trade.
    let stored = &world.market.orders[&bid.order.id];
    assert_eq!(stored.status, OrderStatus::Open);
    assert_eq!(stored.remaining_qty, 1);
    assert_eq!(stored.escrow.cash_cents, 1000);
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 1000);
    assert_eq!(world.available_units(&seller, STACK, true), seller_before);
    assert!(world.tape.entries.is_empty());
    engine::invariants::assert_world_sampled(&world).expect("invariants after rejected fill");

    // Funding the fee (conserved transfer back) lets the fill settle cleanly.
    engine::economy::post_transfer(
        &mut world,
        &seller,
        &buyer,
        Wallet::Market,
        50,
        engine::ledger::LedgerKind::MarketSettlement,
        None,
        "test fund fee",
        T0,
    )
    .expect("fund buyer fee");
    let house_before =
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault);
    let filled = world
        .place_order(&seller, &market_price("sell", STACK, 1, 1000), T0)
        .expect("sell into bid");
    assert_eq!(filled.trades.len(), 1);
    assert_eq!(filled.trades[0].buyer_fee_cents, 50);
    assert_eq!(filled.trades[0].seller_fee_cents, 30);
    assert_eq!(
        world.market.orders[&bid.order.id].status,
        OrderStatus::Filled
    );
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 0);
    assert_eq!(world.profile(&buyer).unwrap().balances.market_cents, 0);
    assert_eq!(
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault)
            - house_before,
        80
    );
}

#[test]
fn maker_taker_fees_and_house_funded_rebate_conserve() {
    let (mut world, _) = common::market_world(T0);
    world.rules.simulation.order_profile.advanced_orders_enabled = true;
    world.rules.simulation.order_profile.maker_fee_bps = 100; // 1%
    world.rules.simulation.order_profile.taker_fee_bps = 300; // 3%
    world.rules.simulation.order_profile.maker_rebate_bps = 50; // 0.5%
    let maker_seller = profile(&mut world, "MakerSeller", Difficulty::Standard);
    let taker_buyer = profile(&mut world, "TakerBuyer", Difficulty::Standard);
    world
        .mint_stack(&maker_seller, STACK, 5, 0, "test", None, None)
        .expect("mint");
    let seller_before = world.profile(&maker_seller).unwrap().balances.market_cents;
    let buyer_before = world.profile(&taker_buyer).unwrap().balances.market_cents;
    let house_before =
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault);

    // Maker rests a sell limit at 1,000 qty 2.
    let rest = world
        .place_order(
            &maker_seller,
            &order("limit", "sell", STACK, Some(1000), 2),
            T0,
        )
        .expect("rest");
    assert_eq!(rest.order.status, OrderStatus::Open);
    // Taker market-buys 2 at 1,000 gross.
    let buy = world
        .place_order(&taker_buyer, &market_price("buy", STACK, 2, 1000), T0)
        .expect("buy");
    let trade = &buy.trades[0];
    assert_eq!(trade.gross_cents, 2000);
    // Buyer (taker) fee 3% = 60; seller (maker) fee 1% = 20; maker rebate
    // 0.5% = 10 funded by collected house fees.
    assert_eq!(trade.buyer_fee_cents, 60);
    assert_eq!(trade.seller_fee_cents, 20);
    assert_eq!(trade.maker_rebate_cents, 10);
    assert_eq!(
        world.profile(&taker_buyer).unwrap().balances.market_cents,
        buyer_before - 2000 - 60
    );
    assert_eq!(
        world.profile(&maker_seller).unwrap().balances.market_cents,
        seller_before + 2000 - 20 + 10
    );
    let house_after =
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault);
    assert_eq!(house_after - house_before, 60 + 20 - 10);
    // Total across buyer+seller+house is unchanged (conservation).
    let total_before = buyer_before + seller_before + house_before;
    let total_after = world.profile(&taker_buyer).unwrap().balances.market_cents
        + world.profile(&maker_seller).unwrap().balances.market_cents
        + house_after;
    assert_eq!(total_after, total_before);
    // Tape records seller fee (legacy `fee_cents`) and attributed sides.
    let tape = world
        .tape
        .entries
        .iter()
        .find(|entry| entry.venue == Venue::Market && entry.sku == STACK)
        .expect("tape print");
    assert_eq!(tape.fee_cents, 20);
}

#[test]
fn deterministic_latency_queue_bounds_activation_and_ttl() {
    let (mut world, _) = common::market_world(T0);
    let mut cfg = world.rules.simulation.order_profile.clone();
    cfg.advanced_orders_enabled = true;
    cfg.latency_ticks = 2;
    cfg.max_latency_ticks = 5;
    cfg.queue_ttl_ticks = 4;
    cfg.max_queue_depth_per_level = 1;
    world.rules.simulation.order_profile = cfg;
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    let baseline_tick = world.market_tick_index();
    let placed = world
        .place_order(&bob, &order("limit", "buy", STACK, Some(900), 1), T0)
        .expect("pending");
    let order_id = placed.order.id.clone();
    assert_eq!(placed.order.kind, OrderKind::PendingLimit);
    assert_eq!(placed.order.pending_until_tick, Some(baseline_tick + 2));
    // Pending order is hidden from the book, escrow is locked.
    assert!(world.order_book(STACK, None, 20).unwrap().bids.is_empty());
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 900);
    // Snapshot round-trip preserves pending metadata.
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let restored = World::from_snapshot_value(snapshot).expect("restore");
    assert_eq!(
        restored.market.orders[&order_id].kind,
        OrderKind::PendingLimit
    );
    assert_eq!(
        restored.market.pending_orders[&order_id].activate_tick,
        baseline_tick + 2
    );
    // Queue depth bound at the same price level.
    let err = world
        .place_order(&bob, &order("limit", "buy", STACK, Some(900), 1), T0)
        .unwrap_err();
    assert!(matches!(err, WorldError::OrderLimit { max: 1 }), "{err:?}");

    // Tick +1: still pending. Tick +2: active and visible in the book.
    world.world_time_ms += world.rules.tick_ms;
    world.process_advanced_orders_tick(world.world_time_ms);
    assert_eq!(world.market.orders[&order_id].kind, OrderKind::PendingLimit);
    assert!(world.order_book(STACK, None, 20).unwrap().bids.is_empty());
    world.world_time_ms += world.rules.tick_ms;
    world.process_advanced_orders_tick(world.world_time_ms);
    assert_eq!(world.market.orders[&order_id].kind, OrderKind::Limit);
    assert_eq!(
        world.order_book(STACK, None, 20).unwrap().bids[0].price_cents,
        900
    );
    assert!(!world.market.pending_orders.contains_key(&order_id));

    // TTL expiry while still pending releases escrow atomically.
    let mut cfg2 = world.rules.simulation.order_profile.clone();
    cfg2.latency_ticks = 3;
    cfg2.max_latency_ticks = 5;
    cfg2.queue_ttl_ticks = 1;
    world.rules.simulation.order_profile = cfg2;
    let before_cash = world.profile(&bob).unwrap().balances.market_cents;
    let expiring = world
        .place_order(&bob, &order("limit", "buy", STACK, Some(800), 1), T0)
        .unwrap();
    let expiring_id = expiring.order.id.clone();
    for _ in 0..2 {
        world.world_time_ms += world.rules.tick_ms;
        world.process_advanced_orders_tick(world.world_time_ms);
    }
    assert_eq!(
        world.market.orders[&expiring_id].status,
        OrderStatus::Cancelled
    );
    assert!(!world.market.pending_orders.contains_key(&expiring_id));
    assert_eq!(
        world.profile(&bob).unwrap().balances.market_cents,
        before_cash
    );
}

#[test]
fn trade_hold_profiles_select_matching_durations_across_consumers() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Standard);
    world
        .mint_stack(&alice, STACK, 5, 0, "test", None, None)
        .expect("mint");
    // Default game_30m profile.
    assert_eq!(world.purchase_lock_ms(), 1_800_000);
    let sell_req = order("limit", "sell", STACK, Some(1000), 1);
    let preview = world
        .preview_order(&bob, &order("limit", "buy", STACK, Some(1000), 1))
        .unwrap();
    assert_eq!(preview.trade_hold_profile, "game_30m");
    assert_eq!(preview.lock_ms, 1_800_000);
    world.place_order(&alice, &sell_req, T0).expect("rest");
    let buy = world
        .place_order(&bob, &market_price("buy", STACK, 1, 1000), T0)
        .expect("buy");
    assert_eq!(buy.trades[0].unlock_at_ms, T0 + 1_800_000);

    // Switch to realism_7d: all lock/duration consumers select 7 days.
    let mut profile_cfg = world.rules.simulation.order_profile.clone();
    profile_cfg.trade_hold_profile = "realism_7d".to_string();
    profile_cfg.realism_trade_hold_ms = 604_800_000;
    world.rules.simulation.order_profile = profile_cfg;
    assert_eq!(world.purchase_lock_ms(), 604_800_000);
    world
        .validate_invariants()
        .expect("realism profile snapshot invariants");
    let preview_seven_day = world
        .preview_order(&bob, &order("limit", "buy", STACK, Some(1000), 1))
        .expect("preview 7d");
    assert_eq!(preview_seven_day.trade_hold_profile, "realism_7d");
    assert_eq!(preview_seven_day.lock_ms, 604_800_000);
    world
        .place_order(&alice, &order("limit", "sell", STACK, Some(1000), 1), T0)
        .expect("rest 7d");
    let buy7 = world
        .place_order(&bob, &market_price("buy", STACK, 1, 1000), T0)
        .expect("buy 7d");
    assert_eq!(buy7.trades[0].unlock_at_ms, T0 + 604_800_000);
    // Stack lock applied to buyer reflects 7-day unlock.
    let locked_until = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == bob && stack.sku == STACK)
        .filter_map(|stack| stack.unlock_at_ms)
        .max();
    assert_eq!(locked_until, Some(T0 + 604_800_000));
}
