//! Public API exposure of the bounded backed Market Maker venue in a full
//! production catalog world.

mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::{send_json, test_config};
use persistence::MemoryWorldStore;
use serde_json::Value;
use server::app::build_router;
use server::bootstrap::{bootstrap_with_store, default_data_dir};

async fn get(app: &axum::Router, uri: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
async fn full_world_status_and_book_expose_backed_mm_summary_and_executable_quotes() {
    let mut config = test_config(41);
    config.data_dir = default_data_dir();
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("full production world boots");
    let (active_sku, expected_orders) = {
        let world = state.world.lock().await;
        let summary = world.market_maker_summary();
        assert!(summary.enabled);
        assert!(summary.seeded);
        assert_eq!(summary.active_skus, 32);
        assert!(summary.open_orders > 0);
        assert!(summary.cash_cents > 0);
        assert_eq!(summary.reserve_cents, 5_000_000);
        assert!(summary.cash_cents >= summary.reserve_cents);
        assert!(summary.inventory_value_cents > 0);
        assert_eq!(summary.actor_id.as_deref(), Some("market_maker_core"));
        world.validate_invariants().expect("invariants");
        let sku = world
            .market_maker
            .active_skus
            .first()
            .cloned()
            .expect("active sku");
        (sku, summary.open_orders)
    };
    let app = build_router(state);

    let status = get(&app, "/api/market-data/status").await;
    assert_eq!(status.status, StatusCode::OK);
    let mm = &status.json["market_maker"];
    assert_eq!(mm["enabled"], true);
    assert_eq!(mm["executable"], false);
    let backed = &mm["backed"];
    assert_eq!(backed["enabled"], true);
    assert_eq!(backed["seeded"], true);
    assert_eq!(backed["source"], "backed_market_maker");
    assert_eq!(backed["actor_id"], "market_maker_core");
    assert_eq!(backed["status"], "active");
    assert_eq!(backed["active_skus"], 32);
    assert_eq!(backed["open_orders"], expected_orders);
    assert!(backed["cash_cents"].as_i64().unwrap_or(0) >= 5_000_000);
    assert!(backed["escrow_cash_cents"].as_i64().unwrap_or(-1) >= 0);
    assert!(backed["inventory_value_cents"].as_i64().unwrap_or(0) > 0);
    assert!(backed["exposure_cents"].as_i64().unwrap_or(0) > 0);
    assert!(backed["drawdown_bps"].as_i64().unwrap_or(-1) >= 0);
    assert_eq!(backed["requote_interval_ticks"], 1);
    assert_eq!(backed["quote_ttl_ticks"], 5);
    assert_eq!(backed["initial_capital_cents"], 50_000_000);
    // No secret-like keys are exposed in the status payload.
    let text = serde_json::to_string(&status.json).expect("status json");
    assert!(!text.contains("token"));
    assert!(!text.contains("secret"));
    assert!(!text.contains("password"));

    let book = get(&app, &format!("/api/market/items/{active_sku}/book")).await;
    assert_eq!(book.status, StatusCode::OK);
    let mm_levels = book.json["bids"]
        .as_array()
        .into_iter()
        .chain(book.json["asks"].as_array())
        .flatten()
        .filter(|level| level["market_maker_qty"].as_u64().unwrap_or(0) > 0)
        .count();
    assert!(
        mm_levels > 0,
        "backed MM quotes visible in public book levels"
    );
    let first_mm = book.json["bids"]
        .as_array()
        .into_iter()
        .chain(book.json["asks"].as_array())
        .flatten()
        .find(|level| level["market_maker_qty"].as_u64().unwrap_or(0) > 0)
        .expect("MM level");
    assert!(first_mm["market_maker_order_count"].as_u64().unwrap_or(0) >= 1);
    assert!(
        first_mm["qty"].as_u64().unwrap_or(0) >= first_mm["market_maker_qty"].as_u64().unwrap_or(0)
    );
    assert_eq!(book.json["indicative_book"]["executable"], false);

    // Detail response includes the same display-only indicative depth while
    // real MM orders remain part of normal book stats.
    let detail = get(&app, &format!("/api/market/items/{active_sku}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["indicative_book"]["executable"], false);
    let quote_stats: &Value = &detail.json["stats"];
    assert!(quote_stats["best_bid_cents"].as_i64().unwrap_or(0) > 0);
    assert!(quote_stats["best_ask_cents"].as_i64().unwrap_or(0) > 0);
}
