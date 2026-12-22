//! Operator profile listing, retire, world summary and reset route tests.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, bearer, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

async fn op_get(app: &Router, uri: &str) -> TestResponse {
    let good = bearer(common::OPERATOR_KEY);
    send_json(
        app,
        Method::GET,
        uri,
        &[("Authorization", good.as_str())],
        None,
    )
    .await
}

async fn op_post(app: &Router, uri: &str, body: Option<Value>) -> TestResponse {
    let good = bearer(common::OPERATOR_KEY);
    send_json(
        app,
        Method::POST,
        uri,
        &[("Authorization", good.as_str())],
        body,
    )
    .await
}

async fn get_with_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

#[tokio::test]
async fn operator_profiles_and_retire_flow() {
    let (app, state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    // Open a resting Market buy order so retirement must cancel/refund escrow.
    let order = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[("Cookie", alice_cookie.as_str())],
        Some(json!({
            "kind": "limit",
            "side": "buy",
            "sku": "sticker-34_stack",
            "price_cents": 100,
            "qty": 1
        })),
    )
    .await;
    assert_eq!(order.status, StatusCode::OK, "{:?}", order.json);
    let order_id = order.json["order"]["id"]
        .as_str()
        .expect("order id")
        .to_string();
    let profiles_missing = send_json(&app, Method::GET, "/api/operator/profiles", &[], None).await;
    assert_eq!(profiles_missing.status, StatusCode::UNAUTHORIZED);

    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.status, StatusCode::OK);
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], alice);
    assert_eq!(profiles.json["items"][0]["retired"], false);
    assert_eq!(profiles.json["items"][0]["is_playing"], true);
    assert_eq!(profiles.json["active_session"]["profile_id"], alice);

    let missing = op_post(&app, "/api/operator/profiles/p_missing/retire", None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "profile_not_found");
    let retired = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK);
    assert_eq!(retired.json["session_ended"], true);
    assert_eq!(retired.json["profile"]["id"], alice);
    assert_eq!(retired.json["profile"]["retired"], true);
    assert_eq!(retired.json["profile"]["is_playing"], false);
    assert!(retired.json["profile"]["retired_at_ms"].as_i64().is_some());
    assert_eq!(retired.json["profile"]["escrow"]["market_cents"], 0);
    assert_eq!(retired.json["profile"]["escrow"]["vault_cents"], 0);
    {
        let world = state.world.lock().await;
        let stored = world.market.orders.get(&order_id).expect("order history");
        assert_eq!(stored.status, engine::market::OrderStatus::Cancelled);
    }

    let status = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.json["active_session"], Value::Null);
    assert_eq!(status.json["speed"], 1);
    let picker = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 0);
    let stale_me = get_with_cookie(&app, "/api/me", &alice_cookie).await;
    assert_eq!(stale_me.status, StatusCode::CONFLICT);
    assert_eq!(stale_me.json["error"]["code"], "no_active_session");

    let retired_list = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(retired_list.json["total"], 1);
    assert_eq!(retired_list.json["items"][0]["retired"], true);
    assert_eq!(retired_list.json["active_session"], Value::Null);

    let alice2 = create_profile(&app, "Alice", "hardcore").await;
    assert_ne!(alice2, alice);
    let double_retire = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(double_retire.status, StatusCode::CONFLICT);
    assert_eq!(
        double_retire.json["error"]["code"],
        "profile_already_retired"
    );
    let retire_inactive = op_post(
        &app,
        &format!("/api/operator/profiles/{alice2}/retire"),
        None,
    )
    .await;
    assert_eq!(retire_inactive.status, StatusCode::OK);
    assert_eq!(retire_inactive.json["session_ended"], false);
}

#[tokio::test]
async fn operator_world_summary_and_reset() {
    let (app, _state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let carol = create_profile(&app, "Carol", "standard").await;
    let (_, _) = select_profile(&app, &alice, false).await;

    let world = op_get(&app, "/api/operator/world").await;
    assert_eq!(world.status, StatusCode::OK);
    assert_eq!(world.json["schema_version"], 1);
    assert_eq!(world.json["seed"], 12);
    assert_eq!(world.json["active_profile_count"], 2);
    assert_eq!(world.json["retired_profile_count"], 0);
    assert_eq!(world.json["profile_count"], 2);
    assert_eq!(world.json["code_count"], 0);
    assert_eq!(world.json["active_code_count"], 0);
    assert_eq!(world.json["ledger_entries"], 4);
    assert_eq!(world.json["catalog_version"], "1.0.0");
    assert_eq!(world.json["content_version"], "1.0.0");
    assert_eq!(world.json["active_session"]["profile_id"], alice);
    assert!(world.json["world_time_ms"].as_i64().unwrap_or(0) > 0);
    assert!(world.json["created_at_ms"].as_i64().unwrap_or(0) > 0);
    let reset_missing = send_json(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        &[],
        Some(json!({ "confirm": "RESET", "seed": 999 })),
    )
    .await;
    assert_eq!(reset_missing.status, StatusCode::UNAUTHORIZED);

    let bad_confirm = op_post(
        &app,
        "/api/operator/world/reset",
        Some(json!({ "confirm": "NOPE", "seed": 999 })),
    )
    .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_confirm.json["error"]["code"], "confirmation_required");

    let (carol_cookie, _) = select_profile(&app, &carol, true).await;
    let reset = op_post(
        &app,
        "/api/operator/world/reset",
        Some(json!({ "confirm": "RESET", "seed": 999 })),
    )
    .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.json);
    assert_eq!(reset.json["revision"], 1);
    assert_eq!(reset.json["seed"], 999);
    assert!(reset.json["world_time_ms"].as_i64().unwrap_or(0) > 0);

    let status = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.json["revision"], 1);
    assert_eq!(status.json["active_session"], Value::Null);
    let picker = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 0);
    let stale_me = get_with_cookie(&app, "/api/me", &carol_cookie).await;
    assert_eq!(stale_me.status, StatusCode::CONFLICT);
    assert_eq!(stale_me.json["error"]["code"], "no_active_session");

    let after_reset = op_get(&app, "/api/operator/world").await;
    assert_eq!(after_reset.json["revision"], 1);
    assert_eq!(after_reset.json["seed"], 999);
    assert_eq!(after_reset.json["profile_count"], 0);
    assert_eq!(after_reset.json["active_profile_count"], 0);
    assert_eq!(after_reset.json["retired_profile_count"], 0);
    assert_eq!(after_reset.json["code_count"], 0);
    assert_eq!(after_reset.json["ledger_entries"], 0);
    let codes = op_get(&app, "/api/operator/codes").await;
    assert_eq!(codes.json["total"], 0);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn operator_purge_retired_profiles_retention_explicit_ids_and_auth() {
    let (app, _state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let retired = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK);
    let retired_at = retired.json["profile"]["retired_at_ms"]
        .as_i64()
        .expect("retired_at_ms");

    // Auth required.
    let unauthorized = send_json(
        &app,
        Method::POST,
        "/api/operator/profiles/purge",
        &[],
        Some(json!({ "before_ms": retired_at })),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);

    // Cutoff before retirement keeps the profile.
    let early = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "before_ms": retired_at - 1 })),
    )
    .await;
    assert_eq!(early.status, StatusCode::OK, "{:?}", early.json);
    assert_eq!(early.json["purged_count"], 0);
    assert_eq!(early.json["purged_profile_ids"], json!([]));
    assert_eq!(early.json["remaining_retired_profile_count"], 1);

    // Default retention window (30 days) keeps a just-retired profile.
    let default_window = op_post(&app, "/api/operator/profiles/purge", Some(json!({}))).await;
    assert_eq!(default_window.status, StatusCode::OK);
    assert_eq!(default_window.json["purged_count"], 0);
    assert_eq!(default_window.json["limit"], 100);
    assert!(default_window.json["before_ms"].as_i64().unwrap_or(0) < retired_at);

    // Explicit ids never remove an active profile.
    let active = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "profile_ids": [bob, "p_missing"] })),
    )
    .await;
    assert_eq!(active.status, StatusCode::OK);
    assert_eq!(active.json["purged_count"], 0);
    let picker = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 1);
    assert_eq!(picker.json["items"][0]["id"], bob);

    // Explicit smoke-profile purge removes the retired profile and its state.
    let purged = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "profile_ids": [alice] })),
    )
    .await;
    assert_eq!(purged.status, StatusCode::OK, "{:?}", purged.json);
    assert_eq!(purged.json["purged_count"], 1);
    assert_eq!(purged.json["purged_profile_ids"], json!([alice]));
    assert_eq!(purged.json["remaining_retired_profile_count"], 0);
    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], bob);
    let world = op_get(&app, "/api/operator/world").await;
    assert_eq!(world.json["profile_count"], 1);
    assert_eq!(world.json["active_profile_count"], 1);
    assert_eq!(world.json["retired_profile_count"], 0);

    // Explicit ids: active/missing ids before the retired target must not
    // consume `limit` (eligibility filtering happens before counting).
    let carol = create_profile(&app, "Carol", "standard").await;
    let retired = op_post(
        &app,
        &format!("/api/operator/profiles/{carol}/retire"),
        None,
    )
    .await;
    let carol_retired_at = retired.json["profile"]["retired_at_ms"]
        .as_i64()
        .expect("carol retired_at_ms");
    let limited = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({
            "profile_ids": [bob, "p_missing", carol],
            "limit": 1
        })),
    )
    .await;
    assert_eq!(limited.status, StatusCode::OK, "{:?}", limited.json);
    assert_eq!(limited.json["purged_count"], 1);
    assert_eq!(limited.json["purged_profile_ids"], json!([carol]));
    assert_eq!(limited.json["remaining_retired_profile_count"], 0);
    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], bob);

    // Create and retire Dave, then purge by age cutoff; >500 limit is capped.
    let dave = create_profile(&app, "Dave", "standard").await;
    let retired = op_post(&app, &format!("/api/operator/profiles/{dave}/retire"), None).await;
    assert_eq!(retired.status, StatusCode::OK);
    let dave_retired_at = retired.json["profile"]["retired_at_ms"]
        .as_i64()
        .expect("dave retired_at_ms");
    let aged = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "before_ms": dave_retired_at, "limit": 9999 })),
    )
    .await;
    assert_eq!(aged.status, StatusCode::OK, "{:?}", aged.json);
    assert_eq!(aged.json["purged_count"], 1);
    assert_eq!(aged.json["purged_profile_ids"], json!([dave]));
    assert_eq!(aged.json["before_ms"], dave_retired_at);
    assert_eq!(aged.json["limit"], 500);
    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], bob);
    let _ = carol_retired_at;
}
