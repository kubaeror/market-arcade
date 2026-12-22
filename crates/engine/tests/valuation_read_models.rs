//! Parity tests for the precomputed read-model quote helpers used by the
//! server's top-of-book snapshot and vault list keys.

mod common;

use common::market_world;
use domain::enums::Difficulty;
use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};
use engine::valuation::{
    TopOfBookSnapshot, fvm_and_public_book_for_viewer, fvm_and_public_book_for_viewer_with_book,
};
use engine::vault::{sku_quote, vault_list_key};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn insert_order(
    world: &mut World,
    serial: u64,
    sku: &str,
    side: OrderSide,
    price: i64,
    owner: &str,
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
            kind: OrderKind::Limit,
            price_cents: Some(price),
            qty: 5,
            remaining_qty: 5,
            filled_qty: 0,
            filled_notional_cents: 0,
            status: OrderStatus::Open,
            created_at_ms: now.saturating_add(i64::try_from(serial).unwrap_or(i64::MAX)),
            updated_at_ms: now,
            seq: serial,
            ladder_id: None,
            iceberg_id: None,
            escrow: OrderEscrow::default(),
            budget_charged_cents: 0,
            budget_week: 0,
        },
    );
}

fn assert_quote_parity(world: &World, skus: &[String], viewer: Option<&str>) {
    let books = TopOfBookSnapshot::new(&world.market, viewer);
    for sku in skus {
        let scan =
            fvm_and_public_book_for_viewer(&world.market, sku, viewer, &world.rules.valuation)
                .expect("scan quote");
        let indexed = fvm_and_public_book_for_viewer_with_book(
            &world.market,
            sku,
            viewer,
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
    }
}

#[test]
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
    let expected = fvm_and_public_book_for_viewer(
        &world.market,
        sku,
        Some("viewer_a"),
        &world.rules.valuation,
    )
    .expect("scan");
    let actual = fvm_and_public_book_for_viewer_with_book(
        &world.market,
        sku,
        Some("viewer_a"),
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
