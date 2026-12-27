//! Reference price (Steam Price), FVM bounds, tape impact direction/caps and
//! event shock invariants.

mod common;

use domain::content::config::ValuationConfig;
use domain::enums::{Difficulty, Venue};
use engine::market::requests::OrderRequest;
use engine::market::state::SkuMarketState;
use engine::mib::MibSignal;
use engine::tape::TapeFilter;
use engine::valuation::{PrintImpact, apply_tape_print, scale_bps, top_of_book};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STACK: &str = "sticker-34_stack";
const KEY: &str = "sticker-356_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";

fn profile(world: &mut World, name: &str, difficulty: Difficulty) -> String {
    world
        .create_profile(name, difficulty, None, T0)
        .expect("profile")
        .id
}

fn order(side: &str, sku: &str, price: i64, qty: i64) -> OrderRequest {
    OrderRequest {
        kind: "limit".into(),
        side: side.into(),
        sku: sku.into(),
        price_cents: Some(price),
        qty,
        ..OrderRequest::default()
    }
}

fn market_buy(sku: &str, qty: i64, max_price: i64) -> OrderRequest {
    OrderRequest {
        kind: "market".into(),
        side: "buy".into(),
        sku: sku.into(),
        qty,
        max_price_per_unit_cents: Some(max_price),
        ..OrderRequest::default()
    }
}

fn market_sell(sku: &str, qty: i64, min_price: i64) -> OrderRequest {
    OrderRequest {
        kind: "market".into(),
        side: "sell".into(),
        sku: sku.into(),
        qty,
        min_price_per_unit_cents: Some(min_price),
        ..OrderRequest::default()
    }
}

#[test]
fn every_public_print_moves_reference_in_trade_direction_and_is_capped() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, STACK, 10, 0, "test", None, None)
        .expect("stack");
    let quote = world.quote(STACK, None).expect("quote");
    assert_eq!(quote.seed_price_cents, 33);
    assert_eq!(quote.reference_price_cents, 33);
    assert_eq!(quote.fvm_cents, 33);
    assert_eq!(quote.last_price_cents, None);
    assert!(quote.change_24h_bps.is_none());

    // Print at reference price still moves (aggressor direction) by >= 1 cent.
    world
        .place_order(&alice, &order("sell", STACK, 33, 1), T0)
        .expect("ask at reference");
    world
        .place_order(&bob, &market_buy(STACK, 1, 33), T0)
        .expect("buy");
    let after = world.quote(STACK, None).expect("quote");
    assert_eq!(after.reference_price_cents, 34);
    assert!(after.fvm_cents >= 33);
    let max_move = scale_bps(33, 300).max(1);
    assert!(after.fvm_cents - 33 <= max_move);

    // Above-reference print pushes up but never beyond per-print cap.
    let before = world.quote(STACK, None).expect("q").reference_price_cents;
    world
        .place_order(&alice, &order("sell", STACK, 500, 1), T0)
        .expect("ask high");
    world
        .place_order(&bob, &market_buy(STACK, 1, 500), T0)
        .expect("buy high");
    let after = world.quote(STACK, None).expect("q");
    assert!(after.reference_price_cents > before);
    let cap = scale_bps(before, 250).max(1);
    assert!(after.reference_price_cents - before <= cap);
    assert!(after.fvm_cents >= before);

    // Large notional print hits the cap instead of jumping to the print price.
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, KEY, 100, 0, "test", None, None)
        .expect("keys");
    let before = world.quote(KEY, None).expect("q").reference_price_cents;
    world
        .place_order(&alice, &order("sell", KEY, 1000, 100), T0)
        .expect("huge ask");
    let fill = world
        .place_order(&bob, &market_buy(KEY, 100, 1000), T0)
        .expect("huge buy");
    assert_eq!(fill.trades.len(), 1);
    assert_eq!(fill.trades[0].gross_cents, 100_000);
    let after = world.quote(KEY, None).expect("q").reference_price_cents;
    let cap = scale_bps(before, 250).max(1);
    assert!(after > before, "reference must move up");
    assert!(
        after - before <= cap,
        "move {} exceeded cap {}",
        after - before,
        cap
    );

    // Downward print hits a resting bid below reference and pushes down, capped.
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    world
        .mint_stack(&alice, KEY, 5, 0, "test", None, None)
        .expect("keys");
    let before = world.quote(KEY, None).expect("q").reference_price_cents;
    let bid = world
        .place_order(&bob, &order("buy", KEY, 10, 1), T0)
        .expect("low bid");
    let sell = world
        .place_order(&alice, &market_sell(KEY, 1, 1), T0)
        .expect("sell into bid");
    assert_eq!(sell.trades.len(), 1);
    assert_eq!(sell.trades[0].unit_price_cents, 10);
    let after = world.quote(KEY, None).expect("q").reference_price_cents;
    let cap = scale_bps(before, 250).max(1);
    assert!(after < before, "reference must move down");
    assert!(before - after <= cap);
    assert_eq!(
        world.order_view_by_id(&bid.order.id).expect("bid").status,
        engine::market::OrderStatus::Filled
    );
}

#[test]
fn own_bid_cannot_pump_fvm_beyond_bounds_and_own_quote_is_excluded() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Standard);
    let before_report = world.quote(UNIQUE, Some(&alice)).expect("quote");
    assert_eq!(before_report.fvm_cents, 143);
    assert_eq!(before_report.reference_price_cents, 143);
    // Huge lone bid far above the reference.
    let bid = world
        .place_order(&alice, &order("buy", UNIQUE, 10_000, 1), T0)
        .expect("huge bid");
    let max_move = scale_bps(143, 300).max(1);
    let public = world.quote(UNIQUE, None).expect("public quote");
    assert!(public.fvm_cents > 143);
    assert!(
        public.fvm_cents - 143 <= max_move,
        "public fvm jumped {} > {}",
        public.fvm_cents - 143,
        max_move
    );
    assert!(public.fvm_cents < 1000, "fvm must not chase the lone quote");
    let own = world.quote(UNIQUE, Some(&alice)).expect("own quote");
    assert_eq!(own.fvm_cents, 143, "own bid excluded from own FVM mark");
    assert!(own.fvm_cents < public.fvm_cents);
    let book_public = world.order_book(UNIQUE, None, 5).expect("public book");
    let book_own = world.order_book(UNIQUE, Some(&alice), 5).expect("own book");
    assert_eq!(book_public.fvm_cents, public.fvm_cents);
    assert_eq!(book_own.fvm_cents, own.fvm_cents);
    assert!(book_own.fvm_cents < book_public.fvm_cents);
    assert_eq!(book_public.bids[0].own_qty, 0);
    assert_eq!(book_own.bids[0].own_qty, 1);
    // Book shows bid, top-of-book helper excludes it only when asked.
    let (bid_none, _) = top_of_book(&world.market, UNIQUE, None);
    let (bid_excl, _) = top_of_book(&world.market, UNIQUE, Some(&alice));
    assert_eq!(bid_none.map(|pair| pair.0), Some(10_000));
    assert_eq!(bid_excl, None);
    // After tick, canonical FVM moved only within the tick cap.
    world.advance_ticks(1);
    let after_tick = world.quote(UNIQUE, None).expect("public tick");
    assert!(after_tick.fvm_cents - 143 <= max_move);
    let own_after = world.quote(UNIQUE, Some(&alice)).expect("own tick");
    assert!(own_after.fvm_cents <= 143);
    assert_eq!(bid.order.status, engine::market::OrderStatus::Open);
}

#[test]
fn reference_shock_hook_mib_shock_and_clamping() {
    let (mut world, _) = common::market_world(T0);
    let before = world.quote(STACK, None).expect("q").reference_price_cents;
    let shocked = world
        .apply_reference_shock(STACK, 1_000_000)
        .expect("shock");
    // Clamped to shock_max_bps = 5000 bps = +50%.
    assert_eq!(shocked, scale_bps(before, 15_000).max(1));
    let quote = world.quote(STACK, None).expect("q");
    assert!(quote.fvm_cents <= before + scale_bps(before, 300).max(1));
    let down = world
        .apply_reference_shock(STACK, -1_000_000)
        .expect("down");
    assert!(down >= 1);
    let down2 = world
        .apply_reference_shock(STACK, -1_000_000)
        .expect("down2");
    assert!(down2 >= 1);

    // MIB ExternalFlow shock consumer runs on tick.
    let (mut world, _) = common::market_world(T0);
    let before = world.quote(KEY, None).expect("q").reference_price_cents;
    world.emit_mib(MibSignal::ExternalFlow {
        profile_id: None,
        sku: Some(KEY.into()),
        amount_cents: 0,
        delta_bps: 1_000,
        source: "test".into(),
    });
    world.on_market_tick(T0 + 300_000);
    let after = world.quote(KEY, None).expect("q").reference_price_cents;
    assert!(after > before, "external flow shock must move reference up");
    assert!(
        world.mib.pending.is_empty(),
        "tick collector drains pending MIB"
    );

    // Event hook on unknown SKU is structured.
    assert!(matches!(
        world.apply_reference_shock("missing", 100),
        Err(engine::WorldError::InvalidSku(_))
    ));
}

#[test]
fn valuation_and_ticks_are_deterministic_and_bounded() {
    fn run() -> World {
        let (mut world, _) = common::market_world(T0);
        let alice = profile(&mut world, "Alice", Difficulty::Standard);
        let bob = profile(&mut world, "Bob", Difficulty::Casual);
        world
            .mint_stack(&alice, STACK, 50, 0, "test", None, None)
            .expect("stack");
        world
            .place_order(&alice, &order("sell", STACK, 50, 10), T0)
            .expect("ask");
        world
            .place_order(&bob, &market_buy(STACK, 5, 50), T0)
            .expect("buy");
        world.advance_ticks(288);
        world
            .place_order(&alice, &order("sell", STACK, 80, 5), T0)
            .expect("ask2");
        world
            .place_order(&bob, &market_buy(STACK, 5, 80), T0)
            .expect("buy2");
        world.advance_ticks(12);
        world
    }
    let a = run();
    let b = run();
    assert_eq!(
        a.to_snapshot_value().expect("snapshot"),
        b.to_snapshot_value().expect("snapshot")
    );
    let quote = a.quote(STACK, None).expect("quote");
    assert!(quote.reference_price_cents >= 1);
    assert!(quote.fvm_cents >= 1);
    assert!(quote.confidence_bps > 0 && quote.confidence_bps <= 10_000);
    assert!(quote.spread_bps.is_none());
}

#[test]
fn armory_redemption_peer_reference_pressure_is_lighter_than_minted_sku() {
    let (mut control, _) = common::market_world(T0);
    let (mut world, _) = common::market_world(T0);
    // Isolate the MIB supply shock from bot/event activity.
    control.bots.initialized = true;
    world.bots.initialized = true;
    let mut candidates: Vec<(String, String, i64)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.seed_price_cents >= 500)
        .map(|(sku, meta)| (sku.clone(), meta.category.clone(), meta.seed_price_cents))
        .collect();
    candidates.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    let (own_sku, category, _) = candidates.first().cloned().expect("priced sku");
    let peer_sku = candidates
        .iter()
        .find(|(sku, peer_category, _)| *peer_category == category && *sku != own_sku)
        .map(|(sku, _, _)| sku.clone())
        .expect("same-category peer");
    for current in [&mut world, &mut control] {
        for sku in [own_sku.as_str(), peer_sku.as_str()] {
            let baseline = current
                .derived_market_baseline(sku)
                .expect("derived baseline")
                .reference_cents;
            let state = current.market.ensure_state(sku).expect("market state");
            state.reference_price_cents = baseline;
            state.reference_anchor_cents = baseline;
        }
    }
    let deviation = |current: &World, sku: &str| -> i64 {
        let quote_ref = current
            .quote(sku, None)
            .expect("term quote")
            .reference_price_cents;
        let baseline = current
            .derived_market_baseline(sku)
            .expect("derived baseline")
            .reference_cents;
        quote_ref - baseline
    };
    world.emit_mib(MibSignal::SupplyChange {
        sku: own_sku.clone(),
        delta_qty: 1,
        source: "armory".to_string(),
        related_id: None,
    });
    world.advance_ticks(2);
    control.advance_ticks(2);
    let own_control = deviation(&control, &own_sku);
    let peer_control = deviation(&control, &peer_sku);
    let own_test = deviation(&world, &own_sku);
    let peer_test = deviation(&world, &peer_sku);
    let own_drop = own_control - own_test;
    let peer_drop = peer_control - peer_test;
    assert!(
        own_drop > 0,
        "armory mint must lower own reference residual ({own_control} vs {own_test})"
    );
    assert!(
        peer_drop > 0,
        "armory mint must spill bounded pressure to category peer ({peer_control} vs {peer_test})"
    );
    assert!(
        peer_drop * 3 <= own_drop * 2,
        "armory peer residual drop {peer_drop} must stay below two thirds of minted-SKU drop {own_drop}"
    );
}

#[test]
fn venue_print_hook_records_tape_candles_and_valuation_for_future_venues() {
    let (mut world, _) = common::market_world(T0);
    let before = world.quote(KEY, None).expect("q").reference_price_cents;
    let entry = world
        .record_venue_print(
            KEY,
            2,
            500,
            1_000,
            domain::enums::Venue::VaultRetail,
            "house:vault",
            "p_0001",
            engine::market::OrderSide::Sell,
            vec!["promo_1".into()],
            0,
            T0,
        )
        .expect("venue print");
    assert_eq!(entry.venue, domain::enums::Venue::VaultRetail);
    assert_eq!(entry.gross_cents, 1_000);
    assert_eq!(entry.related_ids, vec!["promo_1".to_string()]);
    assert_eq!(world.tape_query(&TapeFilter::default()).total, 1);
    let after = world.quote(KEY, None).expect("q");
    assert!(after.reference_price_cents > before);
    assert_eq!(after.last_price_cents, Some(500));
    assert_eq!(after.volume_24h_qty, 2);
    let candles = world
        .candles(KEY, engine::market::CandleInterval::FiveMinutes, 10)
        .expect("candles");
    assert_eq!(candles.len(), 1);
    assert_eq!(candles[0].volume_qty, 2);
}

#[test]
fn vault_buyback_tape_print_uses_buyback_reference_units_and_exact_cap() {
    let config = ValuationConfig::default();
    let apply = |liquidity_tier: &str, unit_price_cents: i64, gross_cents: i64| {
        let mut state = SkuMarketState::seeded(10_000);
        let moved = apply_tape_print(
            &mut state,
            liquidity_tier,
            &PrintImpact {
                venue: Venue::VaultBuyback,
                side: engine::market::OrderSide::Sell,
                unit_price_cents,
                gross_cents,
            },
            &config,
        );
        (state.reference_price_cents, moved)
    };
    // high: 10_000 × 2_500 bps × (12_000 / (10_000 × 8)) = 75 bps-ish exact
    // integer move: ratio 1_500 bps, fraction 375 bps, distance 2_000 → 75.
    assert_eq!(apply("high", 12_000, 12_000), (10_075, 10_075));
    // medium: ratio 3_000 bps, fraction 750 bps, distance 2_000 → 150.
    assert_eq!(apply("medium", 12_000, 12_000), (10_150, 10_150));
    // low: ratio 6_000 bps, fraction 1_500 bps, distance 2_000 → 300 capped
    // at max_print_impact_bps = 250 bps of 10_000 = 250 cents.
    assert_eq!(apply("low", 12_000, 12_000), (10_250, 10_250));
    // Bulk notional also hits the per-print cap, never chases the print price.
    assert_eq!(apply("high", 11_000, 1_100_000), (10_250, 10_250));

    // The same print at a non-buyback venue keeps the original size reference
    // (high 200): ratio 60 bps, fraction 12 bps, distance 2_000 → 2 cents.
    let mut retail_state = SkuMarketState::seeded(10_000);
    let retail_move = apply_tape_print(
        &mut retail_state,
        "high",
        &PrintImpact {
            venue: Venue::VaultRetail,
            side: engine::market::OrderSide::Sell,
            unit_price_cents: 12_000,
            gross_cents: 12_000,
        },
        &config,
    );
    assert_eq!(retail_move, 10_002);
    assert!(retail_move < 10_075);
}
