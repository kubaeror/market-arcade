//! Parity tests for the precomputed read-model quote helpers used by the
//! server's top-of-book snapshot and vault list keys.

mod common;

use common::market_world;
use domain::enums::Difficulty;
use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};
use engine::valuation::{
    TopOfBookSnapshot, fvm_and_public_book_for_viewer_derived,
    fvm_and_public_book_for_viewer_with_book_derived,
};
use engine::vault::{sku_quote, vault_list_key};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

#[allow(clippy::too_many_arguments)]
fn insert_order_full(
    world: &mut World,
    serial: u64,
    sku: &str,
    side: OrderSide,
    price: i64,
    owner: &str,
    kind: OrderKind,
    status: OrderStatus,
    remaining_qty: u64,
    ladder_id: Option<&str>,
    iceberg_id: Option<&str>,
) {
    let id = format!("ord_test_{serial:08}");
    let now = world.world_time_ms;
    world.market.orders.insert(
        id.clone(),
        Order {
            id,
            owner_id: owner.to_string(),
            sku: sku.to_string(),
            side,
            kind,
            price_cents: Some(price),
            qty: 5,
            remaining_qty,
            filled_qty: 5u64.saturating_sub(remaining_qty),
            filled_notional_cents: 0,
            status,
            created_at_ms: now.saturating_add(i64::try_from(serial).unwrap_or(i64::MAX)),
            updated_at_ms: now,
            seq: serial,
            ladder_id: ladder_id.map(str::to_string),
            iceberg_id: iceberg_id.map(str::to_string),
            escrow: OrderEscrow::default(),
            budget_charged_cents: 0,
            budget_week: 0,
        },
    );
    world.market.rebuild_book_index();
}

fn insert_order(
    world: &mut World,
    serial: u64,
    sku: &str,
    side: OrderSide,
    price: i64,
    owner: &str,
) {
    insert_order_full(
        world,
        serial,
        sku,
        side,
        price,
        owner,
        OrderKind::Limit,
        OrderStatus::Open,
        5,
        None,
        None,
    );
}

fn assert_quote_parity(world: &World, skus: &[String], viewer: Option<&str>) {
    let books = TopOfBookSnapshot::new(&world.market, viewer);
    for sku in skus {
        let derived = world.derived_market_state(sku).expect("derived state");
        let scan = fvm_and_public_book_for_viewer_derived(
            &world.market,
            sku,
            viewer,
            &derived,
            &world.rules.valuation,
        )
        .expect("scan quote");
        let indexed = fvm_and_public_book_for_viewer_with_book_derived(
            &world.market,
            sku,
            viewer,
            &derived,
            &world.rules.valuation,
            &books,
        )
        .expect("indexed quote");
        assert_eq!(
            indexed, scan,
            "top-of-book parity for {sku} viewer={viewer:?}"
        );

        let full = world.quote(sku, viewer).expect("full quote");
        let with_book = world
            .quote_with_book(sku, viewer, &books)
            .expect("quote with book");
        assert_eq!(with_book, full, "quote parity for {sku} viewer={viewer:?}");
        let lite = world
            .quote_lite_with_book(sku, viewer, &books)
            .expect("lite quote");
        assert_eq!(lite.reference_price_cents, full.reference_price_cents);
        assert_eq!(lite.fvm_cents, full.fvm_cents);
        assert_eq!(lite.confidence_bps, full.confidence_bps);
        assert_eq!(lite.best_bid_cents, full.best_bid_cents);
        assert_eq!(lite.best_ask_cents, full.best_ask_cents);
        assert_eq!(lite.mid_cents, full.mid_cents);
        assert_eq!(lite.spread_bps, full.spread_bps);
        assert_eq!(lite.last_price_cents, full.last_price_cents);
        assert_eq!(lite.change_24h_bps, full.change_24h_bps);
        assert_eq!(lite.change_7d_bps, full.change_7d_bps);
        assert_eq!(lite.volume_24h_qty, full.volume_24h_qty);
        assert_eq!(lite.volume_24h_gross_cents, full.volume_24h_gross_cents);
        assert_eq!(lite.high_24h_cents, full.high_24h_cents);
        assert_eq!(lite.low_24h_cents, full.low_24h_cents);
        assert_eq!(lite.volatility_bps, full.volatility_bps);
        assert_eq!(lite.spread_hint_bps, full.spread_hint_bps);
        assert_eq!(lite.mid_offset_bps, full.mid_offset_bps);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn top_of_book_snapshot_and_quotes_match_direct_scans() {
    let (mut world, catalog) = market_world(T0);
    let skus: Vec<String> = catalog
        .skus
        .iter()
        .take(12)
        .map(|sku| sku.id.clone())
        .collect();
    let mut serial = 1u64;
    for (index, sku) in skus.iter().enumerate() {
        let seed = world.market.seed(sku).map_or(1_000, |s| s.seed_price_cents);
        insert_order(&mut world, serial, sku, OrderSide::Buy, seed - 5, "bot_a");
        serial += 1;
        insert_order(
            &mut world,
            serial,
            sku,
            OrderSide::Buy,
            seed - 10,
            "viewer_a",
        );
        serial += 1;
        insert_order(&mut world, serial, sku, OrderSide::Sell, seed + 5, "bot_b");
        serial += 1;
        if index % 3 == 0 {
            insert_order(
                &mut world,
                serial,
                sku,
                OrderSide::Sell,
                seed + 1,
                "viewer_a",
            );
            serial += 1;
        }
    }
    // Ladder children and iceberg tips are resting Limit orders and must be
    // included exactly like the direct scan; Market IOC orders and exhausted
    // remainders must be ignored.
    let ladder_sku = skus[1].clone();
    let ladder_seed = world
        .market
        .seed(&ladder_sku)
        .map_or(1_000, |s| s.seed_price_cents);
    insert_order_full(
        &mut world,
        serial,
        &ladder_sku,
        OrderSide::Buy,
        ladder_seed.saturating_sub(1),
        "bot_ladder",
        OrderKind::Limit,
        OrderStatus::PartiallyFilled,
        3,
        Some("lad_test_1"),
        None,
    );
    serial += 1;
    insert_order_full(
        &mut world,
        serial,
        &ladder_sku,
        OrderSide::Sell,
        ladder_seed + 1,
        "viewer_a",
        OrderKind::Limit,
        OrderStatus::Open,
        2,
        None,
        Some("ice_test_1"),
    );
    serial += 1;
    insert_order_full(
        &mut world,
        serial,
        &ladder_sku,
        OrderSide::Sell,
        ladder_seed.saturating_sub(50).max(1),
        "bot_market",
        OrderKind::Market,
        OrderStatus::Open,
        4,
        None,
        None,
    );
    serial += 1;
    insert_order_full(
        &mut world,
        serial,
        &ladder_sku,
        OrderSide::Buy,
        1,
        "bot_empty",
        OrderKind::Limit,
        OrderStatus::Open,
        0,
        None,
        None,
    );
    serial += 1;
    let (public_bid, public_ask) =
        TopOfBookSnapshot::new(&world.market, None).public_book(&ladder_sku);
    let (scan_bid, scan_ask) = engine::valuation::top_of_book(&world.market, &ladder_sku, None);
    assert_eq!((public_bid, public_ask), (scan_bid, scan_ask));
    assert_eq!(
        public_bid.map(|(price, _)| price),
        Some(ladder_seed.saturating_sub(1))
    );
    assert_eq!(public_ask.map(|(price, _)| price), Some(ladder_seed + 1));

    // Seed a candle so 24h stats/volume fields are populated.
    let tick_ms = world.rules.tick_ms.max(1);
    let tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
    let now = world.world_time_ms;
    let first = skus[0].clone();
    let state = world.market.ensure_state(&first).expect("state");
    state.last_price_cents = Some(state.reference_price_cents + 10);
    state.candles = vec![engine::market::Candle {
        tick,
        start_ms: now,
        open_cents: state.reference_price_cents,
        high_cents: state.reference_price_cents + 20,
        low_cents: state.reference_price_cents - 20,
        close_cents: state.reference_price_cents + 10,
        volume_qty: 7,
        volume_gross_cents: state.reference_price_cents.saturating_mul(7),
        trades: 2,
    }];

    assert_quote_parity(&world, &skus, None);
    assert_quote_parity(&world, &skus, Some("viewer_a"));

    // A snapshot built for a different viewer falls back to a direct scan
    // instead of applying the wrong own-quote exclusion.
    let wrong_viewer_books = TopOfBookSnapshot::new(&world.market, Some("bot_a"));
    let sku = &skus[0];
    let derived = world.derived_market_state(sku).expect("derived state");
    let expected = fvm_and_public_book_for_viewer_derived(
        &world.market,
        sku,
        Some("viewer_a"),
        &derived,
        &world.rules.valuation,
    )
    .expect("scan");
    let actual = fvm_and_public_book_for_viewer_with_book_derived(
        &world.market,
        sku,
        Some("viewer_a"),
        &derived,
        &world.rules.valuation,
        &wrong_viewer_books,
    )
    .expect("fallback");
    assert_eq!(actual, expected);

    // Mutating the book must be reflected by a freshly built snapshot.
    insert_order(&mut world, serial, sku, OrderSide::Sell, 1, "bot_c");
    assert_quote_parity(&world, &skus, None);
    assert_quote_parity(&world, &skus, Some("viewer_a"));
    world.advance_ticks(1);
    assert_quote_parity(&world, &skus, None);
    assert_quote_parity(&world, &skus, Some("viewer_a"));
}

#[test]
fn vault_list_key_matches_sku_quote_fields() {
    let (mut world, catalog) = market_world(T0);
    let owner = Some(
        world
            .create_profile("Maker", Difficulty::Standard, None, world.world_time_ms)
            .expect("profile")
            .id,
    );
    let skus: Vec<String> = catalog
        .skus
        .iter()
        .step_by(41)
        .take(60)
        .map(|sku| sku.id.clone())
        .collect();
    for sku in &skus {
        for viewer in [None, owner.as_deref()] {
            let quote = sku_quote(&world, sku, viewer).expect("sku quote");
            let key = vault_list_key(&world, sku, viewer).expect("list key");
            let reference = world.market_reference_price(sku).expect("reference").max(1);
            assert_eq!(key.reference_price_cents, reference);
            assert_eq!(key.sale_cents, quote.sale_cents);
            assert_eq!(key.buyback_cents, quote.buyback_cents);
            assert_eq!(key.stock_units, quote.stock_units);
            assert_eq!(key.demand_score_bps, quote.demand_score_bps);
            assert_eq!(key.has_promo, quote.promo.is_some());
        }
    }
}
