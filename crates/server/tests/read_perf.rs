//! Read-model microbenchmarks (ignored by default). Run with:
//!
//! ```sh
//! cargo test -p server --test read_perf -- --ignored --nocapture
//! cargo test --release -p server --test read_perf -- --ignored --nocapture
//! ```
//!
//! Boots the real router against a 4,108-SKU world with 180 open limit
//! orders, warms each route, then reports average wall time and response
//! bytes across repeated requests.

mod common;

use std::time::Instant;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{get_raw, test_app};
use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};
use http_body_util::BodyExt;
use server::state::AppState;
use tower::ServiceExt;

const ITERATIONS: usize = 5;

async fn seed_book(state: &AppState) {
    let mut world = state.world.lock().await;
    let base_ms = world.world_time_ms;
    let skus: Vec<String> = state
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.stackable)
        .map(|sku| sku.id.clone())
        .chain(
            state
                .catalog
                .skus
                .iter()
                .filter(|sku| !sku.stackable)
                .map(|sku| sku.id.clone()),
        )
        .take(60)
        .collect();
    let mut serial = 1u64;
    for (index, sku) in skus.iter().enumerate() {
        for side_index in 0..3u64 {
            let side_index_usize = usize::try_from(side_index).unwrap_or(0);
            let side_offset = i64::try_from(side_index).unwrap_or(0);
            let side = if (index + side_index_usize).is_multiple_of(2) {
                OrderSide::Buy
            } else {
                OrderSide::Sell
            };
            let seed_price = world
                .market
                .seed(sku)
                .map_or(1_000, |seed| seed.seed_price_cents);
            let price = match side {
                OrderSide::Buy => seed_price
                    .saturating_sub(1 + side_offset.saturating_mul(2))
                    .max(1),
                OrderSide::Sell => seed_price
                    .saturating_add(1 + side_offset.saturating_mul(2))
                    .max(1),
            };
            let id = format!("ord_perf_{serial:08}");
            world.market.orders.insert(
                id.clone(),
                Order {
                    id,
                    owner_id: format!("bot_perf_{}", serial % 7),
                    sku: sku.clone(),
                    side,
                    kind: OrderKind::Limit,
                    price_cents: Some(price),
                    qty: 10,
                    remaining_qty: 10,
                    filled_qty: 0,
                    filled_notional_cents: 0,
                    status: OrderStatus::Open,
                    created_at_ms: base_ms.saturating_add(
                        i64::try_from(serial)
                            .unwrap_or(i64::MAX)
                            .saturating_mul(1_000),
                    ),
                    updated_at_ms: base_ms,
                    seq: serial,
                    ladder_id: None,
                    iceberg_id: None,
                    escrow: OrderEscrow::default(),
                    budget_charged_cents: 0,
                    budget_week: 0,
                },
            );
            serial += 1;
        }
    }
    world.market.rebuild_book_index();
    assert!(world.market.orders.len() >= 180);
    let tick_ms = world.rules.tick_ms.max(1);
    let tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
    let now_ms = world.world_time_ms;
    let movers: Vec<String> = skus.iter().take(4).cloned().collect();
    let closes = [1_300_i64, 1_200, 700, 800];
    for (sku, close) in movers.iter().zip(closes) {
        let market = world.market.ensure_state(sku).expect("market state");
        market.last_price_cents = Some(close);
        market.candles = vec![engine::market::Candle {
            tick,
            start_ms: now_ms,
            open_cents: 1_000,
            high_cents: 1_000.max(close),
            low_cents: 1_000.min(close),
            close_cents: close,
            volume_qty: 5,
            volume_gross_cents: close.saturating_mul(5),
            trades: 1,
        }];
    }
}

async fn bench(app: &Router, label: &str, uri: &str) {
    let (status, _headers, bytes) = get_raw(app, uri).await;
    assert_eq!(status, axum::http::StatusCode::OK, "warmup {uri}");
    let start = Instant::now();
    let mut last_len = bytes.len();
    for _ in 0..ITERATIONS {
        let (status, _headers, bytes) = get_raw(app, uri).await;
        assert_eq!(status, axum::http::StatusCode::OK, "{uri}");
        last_len = bytes.len();
    }
    let elapsed = start.elapsed();
    let iterations = f64::from(u32::try_from(ITERATIONS).unwrap_or(1));
    let avg_ms = elapsed.as_secs_f64() * 1_000.0 / iterations;
    println!("read_perf: {label} avg_ms={avg_ms:.2} bytes={last_len}");
}

async fn bench_conditional(app: &Router, label: &str, uri: &str) {
    let (status, headers, bytes) = get_raw(app, uri).await;
    assert_eq!(status, StatusCode::OK, "warmup {uri}");
    let etag = headers
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("etag header")
        .to_string();

    let start_200 = Instant::now();
    let mut last_200_len = bytes.len();
    for _ in 0..ITERATIONS {
        let (status, _headers, bytes) = get_raw(app, uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        last_200_len = bytes.len();
    }
    let elapsed_200 = start_200.elapsed();

    let start_304 = Instant::now();
    for _ in 0..ITERATIONS {
        let request = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .header(header::IF_NONE_MATCH, etag.as_str())
            .body(Body::empty())
            .expect("request builds");
        let response = app.clone().oneshot(request).await.expect("router responds");
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED, "{uri}");
        assert_eq!(
            response
                .headers()
                .get(header::ETAG)
                .and_then(|value| value.to_str().ok()),
            Some(etag.as_str())
        );
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body collects")
            .to_bytes();
        assert!(body.is_empty(), "304 body must be empty");
    }
    let elapsed_304 = start_304.elapsed();

    let iterations = f64::from(u32::try_from(ITERATIONS).unwrap_or(1));
    let avg_200_ms = elapsed_200.as_secs_f64() * 1_000.0 / iterations;
    let avg_304_ms = elapsed_304.as_secs_f64() * 1_000.0 / iterations;
    let speedup = if avg_304_ms > 0.0 {
        avg_200_ms / avg_304_ms
    } else {
        0.0
    };
    println!(
        "read_perf: {label} 200_avg_ms={avg_200_ms:.2} 200_bytes={last_200_len} 304_avg_ms={avg_304_ms:.2} 304_bytes=0 speedup={speedup:.1}x"
    );
}

#[test]
#[ignore = "read-model microbenchmark; run with --ignored --nocapture"]
fn perf_public_read_models_with_open_book() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let (app, state) = test_app(42).await;
        seed_book(&state).await;
        bench(
            &app,
            "market_items_default",
            "/api/market/items?per_page=24",
        )
        .await;
        bench_conditional(
            &app,
            "market_items_conditional",
            "/api/market/items?per_page=24",
        )
        .await;
        bench(
            &app,
            "market_items_search",
            "/api/market/items?search=banana&category=stickers&sort=price_asc&per_page=24",
        )
        .await;
        bench(
            &app,
            "market_items_top_volume",
            "/api/market/items?sort=top_volume&per_page=24",
        )
        .await;
        bench(&app, "market_movers", "/api/market/movers?limit=6").await;
        bench(&app, "vault_items_default", "/api/vault/items?per_page=24").await;
        bench_conditional(
            &app,
            "vault_items_conditional",
            "/api/vault/items?per_page=24",
        )
        .await;
        bench(
            &app,
            "vault_items_price",
            "/api/vault/items?sort=price_asc&per_page=24",
        )
        .await;
        bench(&app, "vault_intake", "/api/vault/intake").await;
        bench(
            &app,
            "market_detail",
            "/api/market/items/skin-24736fc09703_fn_normal",
        )
        .await;
        let lookup_skus: Vec<String> = state
            .catalog
            .skus
            .iter()
            .take(24)
            .map(|sku| sku.id.clone())
            .collect();
        let lookup_uri = format!("/api/catalog/lookup?skus={}", lookup_skus.join(","));
        bench(&app, "catalog_lookup_24", &lookup_uri).await;
    });
}
