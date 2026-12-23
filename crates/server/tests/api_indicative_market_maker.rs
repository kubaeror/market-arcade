//! Public API exposure of display-only indicative Market Maker depth.

mod common;

use axum::http::{Method, StatusCode, header};
use common::{send_json, test_app};
use serde_json::Value;

const UNIQUE: &str = "skin-91a429af4a60_ft_normal";

async fn get(app: &axum::Router, uri: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

fn assert_indicative_body(indicative: &Value, expected_sku: &str) {
    assert_eq!(indicative["sku"], expected_sku);
    assert_eq!(indicative["executable"], false);
    assert_eq!(indicative["source"], "indicative_market_maker");
    assert!(indicative["mid_cents"].as_i64().unwrap_or(0) > 0);
    let spread = indicative["spread_bps"].as_i64().expect("spread");
    assert!((20..=1_200).contains(&spread));
    assert_eq!(indicative["confidence"], "heuristic");
    assert_eq!(indicative["liquidity_tier"], "medium");
    assert!(indicative["supply_tier"].is_null());
    let levels = indicative["levels"].as_array().expect("levels");
    assert_eq!(levels.len(), 6);
    let bids: Vec<&Value> = levels
        .iter()
        .filter(|level| level["side"] == "bid")
        .collect();
    let asks: Vec<&Value> = levels
        .iter()
        .filter(|level| level["side"] == "ask")
        .collect();
    assert_eq!(bids.len(), 3);
    assert_eq!(asks.len(), 3);
    for (index, level) in bids.iter().enumerate() {
        assert_eq!(level["level"], index + 1);
        assert!(level["price_cents"].as_i64().unwrap_or(0) > 0);
        assert!(level["qty"].as_i64().unwrap_or(0) > 0);
    }
    for (index, level) in asks.iter().enumerate() {
        assert_eq!(level["level"], index + 1);
        assert!(level["price_cents"].as_i64().unwrap_or(0) > 0);
        assert!(level["qty"].as_i64().unwrap_or(0) > 0);
    }
    assert!(
        bids[0]["price_cents"].as_i64() < asks[0]["price_cents"].as_i64(),
        "best bid stays below best ask"
    );
}

#[tokio::test]
async fn detail_book_and_status_expose_display_only_indicative_depth() {
    let (app, state) = test_app(17).await;

    let detail = get(&app, &format!("/api/market/items/{UNIQUE}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    let detail_indicative = detail.json["indicative_book"].clone();
    assert!(
        !detail_indicative.is_null(),
        "detail includes indicative_book"
    );
    assert_indicative_body(&detail_indicative, UNIQUE);
    let etag = detail
        .headers
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("detail ETag")
        .to_string();
    let conditional = send_json(
        &app,
        Method::GET,
        &format!("/api/market/items/{UNIQUE}"),
        &[("if-none-match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(conditional.status, StatusCode::NOT_MODIFIED);

    let book = get(&app, &format!("/api/market/items/{UNIQUE}/book")).await;
    assert_eq!(book.status, StatusCode::OK);
    assert_indicative_body(&book.json["indicative_book"], UNIQUE);
    assert_eq!(
        book.json["indicative_book"], detail_indicative,
        "detail and book derive the same pure indicative depth"
    );

    let status = get(&app, "/api/market-data/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["market_maker"]["enabled"], true);
    assert_eq!(status.json["market_maker"]["indicative_levels"], 3);
    assert_eq!(status.json["market_maker"]["executable"], false);
    assert_eq!(
        status.json["market_maker"]["source"],
        "indicative_market_maker"
    );
    assert_eq!(status.json["market_maker"]["backed"]["enabled"], false);
    assert_eq!(status.json["market_maker"]["backed"]["seeded"], false);
    assert_eq!(status.json["market_maker"]["backed"]["status"], "disabled");
    assert_eq!(
        status.json["market_maker"]["backed"]["source"],
        "backed_market_maker"
    );
    assert_eq!(status.json["market_maker"]["backed"]["active_skus"], 0);
    assert_eq!(status.json["market_maker"]["backed"]["open_orders"], 0);

    // Disabling the section omits the additive field from both surfaces and
    // reports disabled in status without affecting existing book fields.
    {
        let mut world = state.world.lock().await;
        world.rules.market_maker.enabled = false;
    }
    let detail_disabled = get(&app, &format!("/api/market/items/{UNIQUE}")).await;
    assert_eq!(detail_disabled.status, StatusCode::OK);
    assert!(detail_disabled.json.get("indicative_book").is_none());
    assert!(detail_disabled.json["stats"]["reference_price_cents"].is_i64());
    let book_disabled = get(&app, &format!("/api/market/items/{UNIQUE}/book")).await;
    assert_eq!(book_disabled.status, StatusCode::OK);
    assert!(book_disabled.json.get("indicative_book").is_none());
    assert!(book_disabled.json["bids"].is_array());
    let status_disabled = get(&app, "/api/market-data/status").await;
    assert_eq!(status_disabled.json["market_maker"]["enabled"], false);
}

#[tokio::test]
async fn unknown_sku_indicative_reads_still_return_sku_not_found() {
    let (app, _state) = test_app(18).await;
    for uri in [
        "/api/market/items/not-a-sku".to_string(),
        "/api/market/items/not-a-sku/book".to_string(),
    ] {
        let response = get(&app, &uri).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(response.json["error"]["code"], "sku_not_found", "{uri}");
    }
}
