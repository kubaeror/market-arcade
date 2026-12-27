//! T35 migration coverage: the legacy `market_maker_core` executable venue is
//! retired from API status and never exposes executable anonymous quotes.

mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::{send_json, test_config};
use persistence::MemoryWorldStore;
use server::app::build_router;
use server::bootstrap::{bootstrap_with_store, default_data_dir};

async fn get(app: &axum::Router, uri: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
async fn full_world_status_reports_retired_legacy_backed_market_maker() {
    let mut config = test_config(41);
    config.data_dir = default_data_dir();
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("full production world boots");
    {
        let world = state.world.lock().await;
        let summary = world.market_maker_summary();
        assert!(!summary.enabled, "legacy backed venue retired");
        assert!(!summary.seeded);
        assert_eq!(summary.actor_id, None);
        assert_eq!(summary.open_orders, 0);
        assert_eq!(summary.active_skus, 0);
        assert!(
            !world
                .market
                .orders
                .values()
                .any(|order| order.owner_id == engine::market::MARKET_MAKER_ACTOR_ID)
        );
        world.validate_invariants().expect("invariants");
    }
    let app = build_router(state);
    let status = get(&app, "/api/market-data/status").await;
    assert_eq!(status.status, StatusCode::OK);
    let backed = &status.json["market_maker"]["backed"];
    assert_eq!(backed["enabled"], false);
    assert_eq!(backed["seeded"], false);
    assert_eq!(backed["status"], "disabled");
    assert_eq!(backed["active_skus"], 0);
    assert_eq!(backed["open_orders"], 0);
    assert!(backed["actor_id"].is_null());
    let text = serde_json::to_string(&status.json).expect("status json");
    assert!(!text.contains("token"));
    assert!(!text.contains("secret"));
}
