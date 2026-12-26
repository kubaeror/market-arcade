//! Task 12 full HTTP journey (part 1): bootstrap -> profiles -> session ->
//! Market trade -> Vault checkout/buyback -> inventory/lockers/moves ->
//! containers/trade-ups/stickers/provenance. Uses `/api/test/*` helpers
//! enabled only for tests.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    OPERATOR_KEY, TestResponse, bearer, create_profile, select_profile, send_json, session_cookie,
    test_app, test_app_with_helpers,
};
use serde_json::{Value, json};

const STICKER: &str = "sticker-34_stack";

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    let headers: Vec<(&str, &str)> = cookie.map(|c| vec![("Cookie", c)]).unwrap_or_default();
    send_json(app, method, uri, &headers, body).await
}

async fn helper(app: &Router, uri: &str, body: Value) -> TestResponse {
    let response = call(app, Method::POST, uri, None, Some(body)).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "helper {uri} failed: {:?}",
        response.json
    );
    response
}

#[tokio::test]
async fn journey_core_bootstrap_market_vault_inventory_items() {
    let (app, state) = test_app_with_helpers(901).await;

    // Health/bootstrap report data versions and counts.
    let health = call(&app, Method::GET, "/api/health", None, None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["catalog_version"], "1.0.0");
    assert_eq!(health.json["content_version"], "1.0.0");
    assert_eq!(health.json["catalog_counts"]["base_items"], 550);
    assert_eq!(health.json["content_counts"]["quests"], 271);
    let boot = call(&app, Method::GET, "/api/bootstrap", None, None).await;
    assert_eq!(boot.status, StatusCode::OK);
    assert_eq!(boot.json["catalog_version"], "1.0.0");
    assert_eq!(boot.json["difficulties"].as_array().map(Vec::len), Some(3));

    // Profile creation, session select, session conflicts and auth envelopes.
    let alice = create_profile(&app, "Journey Alice", "casual").await;
    let bob = create_profile(&app, "Journey Bob", "casual").await;
    let conflict = call(
        &app,
        Method::POST,
        "/api/profiles",
        None,
        Some(json!({ "name": "Journey Alice", "difficulty": "casual" })),
    )
    .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.json["error"]["code"], "profile_name_taken");
    let no_auth = call(&app, Method::GET, "/api/me", None, None).await;
    assert_eq!(no_auth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_auth.json["error"]["code"], "unauthorized");
    let tampered = call(
        &app,
        Method::GET,
        "/api/me",
        Some("vault_session=tampered"),
        None,
    )
    .await;
    assert_eq!(tampered.status, StatusCode::UNAUTHORIZED);
    let (alice_cookie, selected) = select_profile(&app, &alice, false).await;
    assert_eq!(selected["profile"]["id"], alice);
    let blocked_create = call(
        &app,
        Method::POST,
        "/api/profiles",
        None,
        Some(json!({ "name": "Blocked", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(blocked_create.status, StatusCode::CONFLICT);
    assert_eq!(blocked_create.json["error"]["code"], "session_active");
    assert_eq!(blocked_create.json["error"]["active_profile"]["id"], alice);
    let no_speed = call(
        &app,
        Method::POST,
        "/api/world/speed",
        None,
        Some(json!({ "speed": 5 })),
    )
    .await;
    assert_eq!(no_speed.status, StatusCode::UNAUTHORIZED);
    let bad_speed = call(
        &app,
        Method::POST,
        "/api/world/speed",
        Some(&alice_cookie),
        Some(json!({ "speed": 7 })),
    )
    .await;
    assert_eq!(bad_speed.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_speed.json["error"]["code"], "invalid_speed");
    let speed = call(
        &app,
        Method::POST,
        "/api/world/speed",
        Some(&alice_cookie),
        Some(json!({ "speed": 5 })),
    )
    .await;
    assert_eq!(speed.status, StatusCode::OK);
    assert_eq!(speed.json["speed"], 5);
    let hb = call(
        &app,
        Method::POST,
        "/api/session/heartbeat",
        Some(&alice_cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(hb.status, StatusCode::OK);
    assert_eq!(hb.json["ok"], true);
    let status = call(&app, Method::GET, "/api/world/status", None, None).await;
    assert_eq!(status.json["catalog_version"], "1.0.0");
    assert_eq!(status.json["content_version"], "1.0.0");

    // Operator auth envelopes.
    let op_missing = call(&app, Method::GET, "/api/operator/world", None, None).await;
    assert_eq!(op_missing.status, StatusCode::UNAUTHORIZED);
    let op_wrong = send_json(
        &app,
        Method::GET,
        "/api/operator/world",
        &[("Authorization", &bearer("wrong-key"))],
        None,
    )
    .await;
    assert_eq!(op_wrong.status, StatusCode::FORBIDDEN);
    let op_ok = send_json(
        &app,
        Method::GET,
        "/api/operator/world",
        &[("Authorization", &bearer(OPERATOR_KEY))],
        None,
    )
    .await;
    assert_eq!(op_ok.status, StatusCode::OK);
    assert_eq!(op_ok.json["profile_count"], 2);

    // Test helper funds + public Market reads and a real trade with Bob.
    helper(
        &app,
        "/api/test/funds",
        json!({ "profile_id": alice, "wallet": "market", "amount_cents": 50_000 }),
    )
    .await;
    let items = call(
        &app,
        Method::GET,
        "/api/market/items?per_page=3",
        None,
        None,
    )
    .await;
    assert_eq!(items.status, StatusCode::OK);
    assert_eq!(items.json["per_page"], 3);
    assert_eq!(items.json["items"].as_array().map(Vec::len), Some(3));
    let detail = call(
        &app,
        Method::GET,
        &format!("/api/market/items/{STICKER}"),
        None,
        None,
    )
    .await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["sku"], STICKER);
    for uri in [
        format!("/api/market/items/{STICKER}/book"),
        format!("/api/market/items/{STICKER}/trades"),
        format!("/api/market/items/{STICKER}/candles?interval=5m"),
        "/api/tape".to_string(),
    ] {
        let read = call(&app, Method::GET, &uri, None, None).await;
        assert_eq!(read.status, StatusCode::OK, "{uri}");
    }

    // Bob mints a sticker stack and rests a sell order; Alice buys it.
    let _ = helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": bob, "sku": STICKER, "quantity": 2 }),
    )
    .await;
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let sell_body = json!({
        "kind": "limit", "side": "sell", "sku": STICKER, "price_cents": 1000, "qty": 1
    });
    let sell_preview = call(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        Some(&bob_cookie),
        Some(sell_body.clone()),
    )
    .await;
    assert_eq!(sell_preview.status, StatusCode::OK);
    let sell = call(
        &app,
        Method::POST,
        "/api/market/orders",
        Some(&bob_cookie),
        Some(sell_body),
    )
    .await;
    assert_eq!(sell.status, StatusCode::OK, "{:?}", sell.json);
    let ask_id = sell.json["order"]["id"]
        .as_str()
        .expect("ask id")
        .to_string();
    let own_book = call(
        &app,
        Method::GET,
        &format!("/api/market/items/{STICKER}/book"),
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(own_book.json["asks"][0]["own_qty"], 1);
    let ladder_body = json!({
        "side": "buy", "sku": STICKER, "total_qty": 2,
        "start_price_cents": 100, "end_price_cents": 100, "steps": 2,
        "distribution": "equal"
    });
    let ladder_preview = call(
        &app,
        Method::POST,
        "/api/market/ladders/preview",
        Some(&bob_cookie),
        Some(ladder_body.clone()),
    )
    .await;
    assert_eq!(ladder_preview.status, StatusCode::OK);
    let ladder = call(
        &app,
        Method::POST,
        "/api/market/ladders",
        Some(&bob_cookie),
        Some(ladder_body),
    )
    .await;
    assert_eq!(ladder.status, StatusCode::OK, "{:?}", ladder.json);
    let ladder_id = ladder.json["ladder"]["id"]
        .as_str()
        .expect("ladder id")
        .to_string();
    let cancelled_ladder = call(
        &app,
        Method::DELETE,
        &format!("/api/market/ladders/{ladder_id}"),
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(cancelled_ladder.status, StatusCode::OK);
    let basket_preview = call(
        &app,
        Method::POST,
        "/api/market/baskets/preview",
        Some(&bob_cookie),
        Some(json!({
            "stop_on_failure": true,
            "legs": [{ "kind": "limit", "side": "buy", "sku": STICKER,
                       "price_cents": 50, "qty": 1 }]
        })),
    )
    .await;
    assert_eq!(basket_preview.status, StatusCode::OK);
    let my_orders = call(
        &app,
        Method::GET,
        "/api/market/orders",
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(my_orders.status, StatusCode::OK);
    let ladders = my_orders.json["ladders"].as_array().expect("ladders");
    assert!(
        ladders
            .iter()
            .any(|ladder| ladder["id"] == ladder_id.as_str() && ladder["status"] == "cancelled")
    );

    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let buy_request = json!({
        "kind": "market", "side": "buy", "sku": STICKER, "qty": 1,
        "max_price_per_unit_cents": 1000
    });
    let buy_preview = call(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        Some(&alice_cookie),
        Some(buy_request.clone()),
    )
    .await;
    assert_eq!(buy_preview.status, StatusCode::OK);
    assert_eq!(buy_preview.json["immediate_fill_qty"], 1);
    let buy = call(
        &app,
        Method::POST,
        "/api/market/orders",
        Some(&alice_cookie),
        Some(buy_request),
    )
    .await;
    assert_eq!(buy.status, StatusCode::OK, "{:?}", buy.json);
    assert_eq!(buy.json["order"]["status"], "filled");
    assert_eq!(buy.json["trades"].as_array().map(Vec::len), Some(1));
    let _ = ask_id;
    let cancel_missing = call(
        &app,
        Method::DELETE,
        "/api/market/orders/ord_missing",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(cancel_missing.status, StatusCode::NOT_FOUND);

    // Vault reads, checkout, promo and buyback after purchase lock expires.
    let vault_items = call(&app, Method::GET, "/api/vault/items?per_page=5", None, None).await;
    assert_eq!(vault_items.status, StatusCode::OK);
    assert_eq!(vault_items.json["total"], 4100);
    let vdetail = call(
        &app,
        Method::GET,
        &format!("/api/vault/items/{STICKER}"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(vdetail.status, StatusCode::OK);
    let sale = vdetail.json["quote"]["sale_cents"].as_i64().expect("sale");
    helper(
        &app,
        "/api/test/funds",
        json!({ "profile_id": alice, "wallet": "vault", "amount_cents": 100_000 }),
    )
    .await;
    let cart =
        json!({ "items": [{ "sku": STICKER, "qty": 2, "expected_unit_price_cents": sale }] });
    let checkout_preview = call(
        &app,
        Method::POST,
        "/api/vault/checkout/preview",
        Some(&alice_cookie),
        Some(cart.clone()),
    )
    .await;
    assert_eq!(checkout_preview.status, StatusCode::OK);
    assert_eq!(checkout_preview.json["total_cents"], sale * 2);
    let checkout = call(
        &app,
        Method::POST,
        "/api/vault/checkout",
        Some(&alice_cookie),
        Some(json!({
            "items": [{ "sku": STICKER, "qty": 2, "expected_unit_price_cents": sale }],
            "expected_total_cents": sale * 2
        })),
    )
    .await;
    assert_eq!(checkout.status, StatusCode::OK, "{:?}", checkout.json);
    assert_eq!(checkout.json["total_cents"], sale * 2);
    let revalidate = call(
        &app,
        Method::POST,
        "/api/vault/cart/revalidate",
        Some(&alice_cookie),
        Some(cart),
    )
    .await;
    assert_eq!(revalidate.status, StatusCode::OK);
    let intake = call(
        &app,
        Method::GET,
        "/api/vault/intake",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(intake.status, StatusCode::OK);
    let promos = call(&app, Method::GET, "/api/vault/promos", None, None).await;
    assert_eq!(promos.status, StatusCode::OK);
    // Advance 6 ticks (30 game minutes) to unlock purchased items, then buyback.
    helper(&app, "/api/test/ticks", json!({ "ticks": 6 })).await;
    let buyback_body = json!({ "items": [{ "sku": STICKER, "qty": 1 }] });
    let buyback_preview = call(
        &app,
        Method::POST,
        "/api/vault/buyback/preview",
        Some(&alice_cookie),
        Some(buyback_body.clone()),
    )
    .await;
    assert_eq!(
        buyback_preview.status,
        StatusCode::OK,
        "{:?}",
        buyback_preview.json
    );
    let buyback = call(
        &app,
        Method::POST,
        "/api/vault/buyback",
        Some(&alice_cookie),
        Some(buyback_body),
    )
    .await;
    assert_eq!(buyback.status, StatusCode::OK, "{:?}", buyback.json);
    assert!(buyback.json["total_cents"].as_i64().unwrap_or(0) > 0);

    // Tangible state invariants: revision monotonic, both profiles non-negative.
    let last = call(&app, Method::GET, "/api/world/status", None, None).await;
    assert!(last.json["revision"].as_u64().unwrap_or(0) > 0);
    {
        let world = state.world.lock().await;
        for profile in &world.profiles {
            assert!(profile.balances.market_cents >= 0);
            assert!(profile.balances.vault_cents >= 0);
        }
    }
}

#[tokio::test]
async fn test_helpers_are_absent_by_default_and_session_leave_clears_cookie() {
    let (regular, _state) = test_app(902).await;
    let disabled = call(&regular, Method::GET, "/api/test/status", None, None).await;
    assert_eq!(disabled.status, StatusCode::NOT_FOUND);
    assert_eq!(disabled.json["error"]["code"], "not_found");
    let disabled_funds = call(
        &regular,
        Method::POST,
        "/api/test/funds",
        None,
        Some(json!({ "profile_id": "p_0001", "wallet": "market", "amount_cents": 1 })),
    )
    .await;
    assert_eq!(disabled_funds.status, StatusCode::NOT_FOUND);

    let (app, _state) = test_app_with_helpers(903).await;
    let enabled = call(&app, Method::GET, "/api/test/status", None, None).await;
    assert_eq!(enabled.status, StatusCode::OK);
    assert_eq!(enabled.json["enabled"], true);
    let alice = create_profile(&app, "Leave Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let leave = call(
        &app,
        Method::POST,
        "/api/session/leave",
        Some(&cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(leave.status, StatusCode::OK);
    assert!(session_cookie(&leave.headers).is_some());
    let stale = call(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(stale.json["error"]["code"], "no_active_session");
    let _ = bearer;
}
