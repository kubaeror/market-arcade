//! Task 12 full HTTP journey (part 4): Predictions, Credit/Lombard, Office,
//! speed, offline catch-up + Offline Report, operator codes/retire/reset.

#![allow(clippy::too_many_lines)]

mod common;

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    OPERATOR_KEY, TestResponse, bearer, create_profile, select_profile, send_json, session_cookie,
    test_app_with_helpers,
};
use serde_json::{Value, json};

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

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    call(app, Method::GET, uri, cookie, None).await
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    call(app, Method::POST, uri, cookie, Some(body)).await
}

async fn op(app: &Router, method: Method, uri: &str, body: Option<Value>) -> TestResponse {
    let auth = bearer(OPERATOR_KEY);
    send_json(app, method, uri, &[("Authorization", auth.as_str())], body).await
}

async fn helper(app: &Router, uri: &str, body: Value) -> TestResponse {
    let response = post(app, uri, None, body).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "helper {uri} failed: {:?}",
        response.json
    );
    response
}

#[tokio::test]
async fn journey_special_predictions_credit_office_catchup_operator() {
    let (app, state) = test_app_with_helpers(931).await;
    let alice = create_profile(&app, "Special Alice", "standard").await;
    let bob = create_profile(&app, "Special Bob", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // Predictions: list/detail/history/positions and a buy trade.
    helper(&app, "/api/test/ticks", json!({ "ticks": 1 })).await;
    let markets = get(&app, "/api/predictions", None).await;
    assert_eq!(markets.status, StatusCode::OK);
    let market_items = markets.json["items"].as_array().expect("markets");
    assert!((3..=6).contains(&market_items.len()));
    let market_id = market_items[0]["market_id"]
        .as_str()
        .expect("market id")
        .to_string();
    let market_detail = get(&app, &format!("/api/predictions/{market_id}"), None).await;
    assert_eq!(market_detail.status, StatusCode::OK);
    let market_history = get(&app, &format!("/api/predictions/{market_id}/history"), None).await;
    assert_eq!(market_history.status, StatusCode::OK);
    let empty_positions = get(&app, "/api/predictions/positions", Some(&cookie)).await;
    assert_eq!(empty_positions.status, StatusCode::OK);
    let trade_body = json!({
        "market_id": market_id, "side": "yes", "action": "buy", "amount_cents": 500
    });
    let trade_preview = post(
        &app,
        "/api/predictions/trade/preview",
        Some(&cookie),
        trade_body.clone(),
    )
    .await;
    assert_eq!(trade_preview.status, StatusCode::OK);
    assert!(
        trade_preview.json["preview"]["total_debit_cents"]
            .as_i64()
            .unwrap_or(0)
            > 0
    );
    let trade = post(&app, "/api/predictions/trade", Some(&cookie), trade_body).await;
    assert_eq!(trade.status, StatusCode::OK, "{:?}", trade.json);
    let positions = get(&app, "/api/predictions/positions", Some(&cookie)).await;
    assert_eq!(positions.status, StatusCode::OK);
    assert_eq!(positions.json["total"], 1);

    // Credit/Lombard: collateral -> limit -> preview -> borrow -> repay.
    let credit_sku = state
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.kind != "stackable" && sku.seed_price_cents >= 2_000)
        .min_by_key(|sku| (sku.seed_price_cents, sku.id.clone()))
        .map(|sku| sku.id.clone())
        .expect("credit sku");
    let minted = helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": credit_sku, "quantity": 1 }),
    )
    .await;
    let instance_id = minted.json["instance_ids"][0]
        .as_str()
        .expect("instance")
        .to_string();
    let rates = get(&app, "/api/credit/rates", None).await;
    assert_eq!(rates.status, StatusCode::OK);
    assert_eq!(rates.json["max_ltv_bps"], 5_000);
    let credit0 = get(&app, "/api/credit", Some(&cookie)).await;
    assert_eq!(credit0.status, StatusCode::OK);
    let loan0 = get(&app, "/api/credit/loan", Some(&cookie)).await;
    assert_eq!(loan0.json["loan"], Value::Null);
    let add_collateral = post(
        &app,
        "/api/credit/collateral/add",
        Some(&cookie),
        json!({ "instance_ids": [instance_id], "stacks": [] }),
    )
    .await;
    assert_eq!(
        add_collateral.status,
        StatusCode::OK,
        "{:?}",
        add_collateral.json
    );
    let limit = get(&app, "/api/credit/limit", Some(&cookie)).await;
    assert_eq!(limit.status, StatusCode::OK);
    let credit_limit = limit.json["credit_limit_cents"].as_i64().unwrap_or(0);
    assert!(credit_limit > 0, "collateral must grant a positive limit");
    let principal = (credit_limit / 2).max(1);
    let borrow_preview = post(
        &app,
        "/api/credit/preview",
        Some(&cookie),
        json!({ "action": "borrow", "principal_cents": principal }),
    )
    .await;
    assert_eq!(borrow_preview.status, StatusCode::OK);
    let borrowed = post(
        &app,
        "/api/credit/borrow",
        Some(&cookie),
        json!({ "principal_cents": principal }),
    )
    .await;
    assert_eq!(borrowed.status, StatusCode::OK, "{:?}", borrowed.json);
    let loan = get(&app, "/api/credit/loan", Some(&cookie)).await;
    assert_eq!(loan.json["loan"]["principal_cents"], principal);
    let collateral = get(&app, "/api/credit/collateral", Some(&cookie)).await;
    assert_eq!(collateral.status, StatusCode::OK);
    let credit_history = get(&app, "/api/credit/history", Some(&cookie)).await;
    assert_eq!(credit_history.status, StatusCode::OK);
    let repaid = post(
        &app,
        "/api/credit/repay",
        Some(&cookie),
        json!({ "amount_cents": null }),
    )
    .await;
    assert_eq!(repaid.status, StatusCode::OK, "{:?}", repaid.json);
    assert_eq!(repaid.json["repaid"]["loan_closed"], true);
    let loan_after = get(&app, "/api/credit/loan", Some(&cookie)).await;
    assert_eq!(loan_after.json["loan"], Value::Null);

    // Office / HQ cosmetic flow and public privacy.
    let office = get(&app, "/api/office", Some(&cookie)).await;
    assert_eq!(office.status, StatusCode::OK);
    let view = office.json["office"].clone();
    let layout = json!({
        "theme": view["theme"],
        "furniture": view["furniture"],
        "wall": view["wall"],
        "floor": view["floor"],
        "trophies": view["trophies"],
        "display": view["display"],
    });
    let saved_layout = call(
        &app,
        Method::PUT,
        "/api/office/layout",
        Some(&cookie),
        Some(layout),
    )
    .await;
    assert_eq!(
        saved_layout.status,
        StatusCode::OK,
        "{:?}",
        saved_layout.json
    );
    let guestbook = post(
        &app,
        "/api/office/refresh-guestbook",
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(guestbook.status, StatusCode::OK);
    let public_office = get(&app, &format!("/api/office/public/{alice}"), None).await;
    assert_eq!(public_office.status, StatusCode::OK);
    let public_text = public_office.json.to_string();
    for forbidden in ["balances", "vault_cents", "market_cents", "quiet", "ledger"] {
        assert!(!public_text.contains(forbidden));
    }
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let visit = post(
        &app,
        "/api/office/visit",
        Some(&bob_cookie),
        json!({ "profile_id": alice }),
    )
    .await;
    assert_eq!(visit.status, StatusCode::OK);
    assert_eq!(visit.json["visits"], 1);
    let (cookie, _) = select_profile(&app, &alice, true).await;

    // Speed, leave, fast-forward clock and deferred offline catch-up report.
    let speed = post(
        &app,
        "/api/world/speed",
        Some(&cookie),
        json!({ "speed": 25 }),
    )
    .await;
    assert_eq!(speed.status, StatusCode::OK);
    let hb = post(&app, "/api/session/heartbeat", Some(&cookie), json!({})).await;
    assert_eq!(hb.status, StatusCode::OK);
    let leave = post(&app, "/api/session/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK);
    let fast_forward = helper(&app, "/api/test/fast-forward", json!({ "ticks": 2 })).await;
    assert!(fast_forward.json["offset_ms"].as_i64().unwrap_or(0) > 0);
    let selected = post(
        &app,
        "/api/session/select",
        None,
        json!({ "profile_id": alice, "replace": false }),
    )
    .await;
    assert_eq!(selected.status, StatusCode::OK, "{:?}", selected.json);
    assert!(selected.json["offline"]["ticks"].as_u64().unwrap_or(0) >= 2);
    let new_cookie = session_cookie(&selected.headers).expect("session cookie");
    let mut caught_up = false;
    for _ in 0..600 {
        let status = get(&app, "/api/world/status", None).await;
        if status.json["catching_up"] == Value::Bool(false) {
            caught_up = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(caught_up, "deferred catch-up did not finish");
    let report = get(&app, "/api/offline-report", Some(&new_cookie)).await;
    assert_eq!(report.status, StatusCode::OK, "{:?}", report.json);
    assert!(report.json["report"].is_object());
    assert_eq!(report.json["report"]["profile_id"], alice);
    assert_eq!(report.json["report"]["acknowledged"], false);
    let acked = post(
        &app,
        "/api/offline-report/ack",
        Some(&new_cookie),
        json!({}),
    )
    .await;
    assert_eq!(acked.status, StatusCode::OK);
    assert_eq!(acked.json["report"]["acknowledged"], true);

    // Operator voucher codes: create, list, redeem, duplicate conflict, revoke.
    let created_code = op(
        &app,
        Method::POST,
        "/api/operator/codes",
        Some(json!({
            "wallet": "market",
            "amount_cents": 2500,
            "max_redemptions": 1,
            "per_profile_once": true,
            "note": "journey code"
        })),
    )
    .await;
    assert_eq!(
        created_code.status,
        StatusCode::CREATED,
        "{:?}",
        created_code.json
    );
    let code = created_code.json["code"]["code"]
        .as_str()
        .expect("code")
        .to_string();
    let codes = op(&app, Method::GET, "/api/operator/codes", None).await;
    assert_eq!(codes.status, StatusCode::OK);
    assert_eq!(codes.json["total"], 1);
    let redeemed = post(
        &app,
        "/api/codes/redeem",
        Some(&new_cookie),
        json!({ "code": code.to_lowercase() }),
    )
    .await;
    assert_eq!(redeemed.status, StatusCode::OK, "{:?}", redeemed.json);
    assert_eq!(redeemed.json["amount_cents"], 2500);
    let duplicate_redeem = post(
        &app,
        "/api/codes/redeem",
        Some(&new_cookie),
        json!({ "code": code }),
    )
    .await;
    assert_eq!(duplicate_redeem.status, StatusCode::CONFLICT);
    assert_eq!(duplicate_redeem.json["error"]["code"], "already_redeemed");
    let revoked = op(
        &app,
        Method::POST,
        &format!("/api/operator/codes/{code}/revoke"),
        None,
    )
    .await;
    assert_eq!(revoked.status, StatusCode::OK);
    assert_eq!(revoked.json["code"]["status"], "revoked");

    // Operator profiles, retire (ends session), name reuse and quiet summary.
    let quiet_summary = op(&app, Method::GET, "/api/operator/quiet/summary", None).await;
    assert_eq!(quiet_summary.status, StatusCode::OK);
    let profiles = op(&app, Method::GET, "/api/operator/profiles", None).await;
    assert_eq!(profiles.status, StatusCode::OK);
    assert_eq!(profiles.json["total"], 2);
    let retired = op(
        &app,
        Method::POST,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK, "{:?}", retired.json);
    assert_eq!(retired.json["session_ended"], true);
    assert_eq!(retired.json["profile"]["retired"], true);
    let stale_me = get(&app, "/api/me", Some(&new_cookie)).await;
    assert_eq!(stale_me.status, StatusCode::CONFLICT);
    assert_eq!(stale_me.json["error"]["code"], "no_active_session");
    let picker = get(&app, "/api/profiles", None).await;
    assert_eq!(picker.json["total"], 1);
    let reused = create_profile(&app, "Special Alice", "hardcore").await;
    assert_ne!(reused, alice);
    let world = op(&app, Method::GET, "/api/operator/world", None).await;
    assert_eq!(world.status, StatusCode::OK);
    assert_eq!(world.json["retired_profile_count"], 1);

    // Operator reset: confirmation validation then fresh world.
    let bad_reset = op(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        Some(json!({ "confirm": "NO", "seed": 5 })),
    )
    .await;
    assert_eq!(bad_reset.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_reset.json["error"]["code"], "confirmation_required");
    let reset = op(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        Some(json!({ "confirm": "RESET", "seed": 5 })),
    )
    .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.json);
    assert_eq!(reset.json["revision"], 1);
    assert_eq!(reset.json["seed"], 5);
    let profiles_after = get(&app, "/api/profiles", None).await;
    assert_eq!(profiles_after.json["total"], 0);
    {
        let world = state.world.lock().await;
        for profile in &world.profiles {
            assert!(profile.balances.market_cents >= 0);
            assert!(profile.balances.vault_cents >= 0);
        }
    }
}
