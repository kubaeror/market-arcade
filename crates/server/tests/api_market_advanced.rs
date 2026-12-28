//! Task T38 HTTP tests: order-profile flags, advanced order preview/place/
//! cancel, trigger metadata in `my_orders` and default-disabled preservation.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

const STACK: &str = "sticker-34_stack";

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn post(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await
}

async fn delete(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::DELETE, uri, &[("Cookie", cookie)], None).await
}

async fn fixture(seed: u64) -> (Router, server::state::AppState, String, String) {
    let (app, state) = test_app(seed).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, STACK, 20, 0, "test", None, None)
            .expect("mint");
    }
    let (cookie, _) = select_profile(&app, &bob, false).await;
    (app, state, alice, cookie)
}

#[tokio::test]
async fn order_profile_defaults_preserve_disabled_behavior() {
    let (app, _state) = test_app(381).await;
    let profile = get(&app, "/api/market/order-profile").await;
    assert_eq!(profile.status, StatusCode::OK, "{:?}", profile.json);
    assert_eq!(profile.json["advanced_orders_enabled"], false);
    assert_eq!(profile.json["pegged_orders_enabled"], false);
    assert_eq!(profile.json["stop_orders_enabled"], false);
    assert_eq!(profile.json["trailing_stop_enabled"], false);
    assert_eq!(profile.json["trade_hold_profile"], "game_30m");
    assert_eq!(profile.json["trade_hold_ms"], 1_800_000);
    assert_eq!(profile.json["taker_fee_bps"], 300);
    assert_eq!(profile.json["maker_fee_bps"], 0);
    assert_eq!(profile.json["maker_rebate_bps"], 0);
    assert_eq!(profile.json["latency_ticks"], 0);
    assert_eq!(profile.json["rfq_enabled"], false);
    assert_eq!(profile.json["stream_enabled"], false);
}

#[tokio::test]
async fn disabled_advanced_order_kinds_and_defaults_reject() {
    let (app, _state, _alice, cookie) = fixture(382).await;
    let response = post(
        &app,
        "/api/market/orders/preview",
        &cookie,
        json!({
            "kind": "stop_limit",
            "side": "buy",
            "sku": STACK,
            "price_cents": 1000,
            "trigger_price_cents": 1100,
            "qty": 1
        }),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        response.json
    );
    assert_eq!(response.json["error"]["code"], "invalid_order_kind");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn enabled_stop_limit_and_pegged_orders_preview_place_list_and_cancel() {
    let (app, state, _alice, cookie) = fixture(383).await;
    {
        let mut world = state.world.lock().await;
        {
            let p = &mut world.rules.simulation.order_profile;
            p.advanced_orders_enabled = true;
            p.stop_orders_enabled = true;
            p.trailing_stop_enabled = true;
            p.pegged_orders_enabled = true;
        }
        let st = world.market.ensure_state(STACK).expect("state");
        st.last_price_cents = Some(1000);
        st.seed_price_cents = 1000;
        st.reference_price_cents = 1000;
        st.reference_anchor_cents = 1000;
    }
    let profile = get(&app, "/api/market/order-profile").await;
    assert_eq!(profile.status, StatusCode::OK);
    assert_eq!(profile.json["advanced_orders_enabled"], true);
    assert_eq!(profile.json["stop_orders_enabled"], true);
    assert_eq!(profile.json["pegged_orders_enabled"], true);

    // Stop-limit preview and placement.
    let stop_body = json!({
        "kind": "stop_limit",
        "side": "buy",
        "sku": STACK,
        "price_cents": 1200,
        "trigger_price_cents": 1100,
        "trigger_on": "last",
        "qty": 2
    });
    let preview = post(
        &app,
        "/api/market/orders/preview",
        &cookie,
        stop_body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["trigger_price_cents"], 1100);
    assert_eq!(preview.json["trigger_reference"], "last");
    assert_eq!(preview.json["resting_qty"], 2);
    assert_eq!(preview.json["escrow_required_cents"], 2400);
    assert_eq!(preview.json["trade_hold_profile"], "game_30m");
    assert_eq!(preview.json["lock_ms"], 1_800_000);
    let placed = post(&app, "/api/market/orders", &cookie, stop_body).await;
    assert_eq!(placed.status, StatusCode::OK, "{:?}", placed.json);
    assert_eq!(placed.json["order"]["kind"], "stop_limit");
    assert_eq!(placed.json["order"]["status"], "open");
    assert_eq!(placed.json["order"]["trigger_price_cents"], 1100);
    assert_eq!(placed.json["order"]["trigger_reference"], "last");
    let stop_id = placed.json["order"]["id"].as_str().expect("id").to_string();

    // My orders exposes trigger metadata and open orders include the stop.
    let mine = send_json(
        &app,
        Method::GET,
        "/api/market/orders?status=open",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(mine.status, StatusCode::OK, "{:?}", mine.json);
    let row = mine.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["id"] == stop_id.as_str())
        .expect("stop row");
    assert_eq!(row["trigger_price_cents"], 1100);
    assert_eq!(row["triggered"], false);
    assert_eq!(row["remaining_qty"], 2);

    // Cancel releases escrow.
    let cancelled = delete(&app, &format!("/api/market/orders/{stop_id}"), &cookie).await;
    assert_eq!(cancelled.status, StatusCode::OK, "{:?}", cancelled.json);
    assert_eq!(cancelled.json["released_cents"], 2400);
    assert_eq!(cancelled.json["order"]["status"], "cancelled");

    // Pegged preview/place/cancel.
    let peg_body = json!({
        "kind": "pegged",
        "side": "buy",
        "sku": STACK,
        "peg_offset_bps": -100,
        "qty": 2
    });
    let peg_preview = post(
        &app,
        "/api/market/orders/preview",
        &cookie,
        peg_body.clone(),
    )
    .await;
    assert_eq!(peg_preview.status, StatusCode::OK, "{:?}", peg_preview.json);
    assert_eq!(peg_preview.json["pegged_price_cents"], 990);
    assert_eq!(peg_preview.json["peg_offset_bps"], -100);
    let peg_placed = post(&app, "/api/market/orders", &cookie, peg_body).await;
    assert_eq!(peg_placed.status, StatusCode::OK, "{:?}", peg_placed.json);
    assert_eq!(peg_placed.json["order"]["kind"], "limit");
    assert_eq!(peg_placed.json["order"]["price_cents"], 990);
    assert_eq!(peg_placed.json["order"]["peg_offset_bps"], -100);
    let peg_id = peg_placed.json["order"]["id"]
        .as_str()
        .expect("peg id")
        .to_string();
    let peg_book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(peg_book.status, StatusCode::OK);
    assert_eq!(peg_book.json["bids"][0]["price_cents"], 990);
    let peg_cancel = delete(&app, &format!("/api/market/orders/{peg_id}"), &cookie).await;
    assert_eq!(peg_cancel.status, StatusCode::OK, "{:?}", peg_cancel.json);
    assert_eq!(peg_cancel.json["released_cents"], 1980);

    // Trailing stop accepts the API field and exposes metadata.
    let trail = post(
        &app,
        "/api/market/orders",
        &cookie,
        json!({
            "kind": "trailing_stop",
            "side": "buy",
            "sku": STACK,
            "trail_offset_bps": 500,
            "trigger_on": "last",
            "qty": 1
        }),
    )
    .await;
    assert_eq!(trail.status, StatusCode::OK, "{:?}", trail.json);
    assert_eq!(trail.json["order"]["kind"], "trailing_stop");
    assert_eq!(trail.json["order"]["trail_offset_bps"], 500);
    assert_eq!(trail.json["order"]["trail_extreme_cents"], 1000);

    // realism_7d selector: /api/me lock_rules and order-profile report the
    // active 7-day duration rather than the legacy 30-minute default.
    {
        let mut world = state.world.lock().await;
        let profile = &mut world.rules.simulation.order_profile;
        profile.trade_hold_profile = "realism_7d".to_string();
        profile.realism_trade_hold_ms = 604_800_000;
    }
    let me = send_json(
        &app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{:?}", me.json);
    assert_eq!(me.json["lock_rules"]["purchase_lock_ms"], 604_800_000);
    let profile = get(&app, "/api/market/order-profile").await;
    assert_eq!(profile.status, StatusCode::OK);
    assert_eq!(profile.json["trade_hold_profile"], "realism_7d");
    assert_eq!(profile.json["trade_hold_ms"], 604_800_000);

    // Macro trade-lock multiplier applies to both /api/me and order-profile.
    {
        let mut world = state.world.lock().await;
        world.active_trade_lock_multiplier_bps = Some(20_000);
    }
    let me = send_json(
        &app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{:?}", me.json);
    assert_eq!(me.json["lock_rules"]["purchase_lock_ms"], 1_209_600_000);
    let profile = get(&app, "/api/market/order-profile").await;
    assert_eq!(profile.status, StatusCode::OK);
    assert_eq!(profile.json["trade_hold_ms"], 1_209_600_000);
}
