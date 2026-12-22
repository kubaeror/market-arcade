//! Route integration tests: operator auth/codes, player code redemption,
//! operator profiles/retire, world summary and world reset.

mod common;

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    OPERATOR_KEY, TestResponse, bearer, create_profile, select_profile, send_json, test_app,
};
use serde_json::{Value, json};
use server::state::now_ms;

fn auth() -> String {
    bearer(OPERATOR_KEY)
}

async fn op_get(app: &Router, uri: &str) -> TestResponse {
    let good = auth();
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
    let good = auth();
    send_json(
        app,
        Method::POST,
        uri,
        &[("Authorization", good.as_str())],
        body,
    )
    .await
}

async fn create_code(app: &Router, body: Value) -> TestResponse {
    op_post(app, "/api/operator/codes", Some(body)).await
}

async fn get_with_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

async fn redeem(app: &Router, cookie: Option<&str>, code: &str) -> TestResponse {
    match cookie {
        Some(cookie) => {
            send_json(
                app,
                Method::POST,
                "/api/codes/redeem",
                &[("Cookie", cookie)],
                Some(json!({ "code": code })),
            )
            .await
        }
        None => {
            send_json(
                app,
                Method::POST,
                "/api/codes/redeem",
                &[],
                Some(json!({ "code": code })),
            )
            .await
        }
    }
}

#[tokio::test]
async fn operator_auth_and_generated_code() {
    let (app, _state) = test_app(11).await;
    let missing = send_json(&app, Method::GET, "/api/operator/codes", &[], None).await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.json["error"]["code"], "unauthorized");

    let malformed = send_json(
        &app,
        Method::GET,
        "/api/operator/codes",
        &[("Authorization", "Token abc")],
        None,
    )
    .await;
    assert_eq!(malformed.status, StatusCode::UNAUTHORIZED);
    let wrong = send_json(
        &app,
        Method::GET,
        "/api/operator/codes",
        &[("Authorization", &bearer("wrong-key"))],
        None,
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(wrong.json["error"]["code"], "forbidden");

    let empty = op_get(&app, "/api/operator/codes").await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json["items"], json!([]));
    assert_eq!(empty.json["total"], 0);

    let generated = create_code(
        &app,
        json!({
            "wallet": "market",
            "amount_cents": 500,
            "max_redemptions": 1,
            "per_profile_once": true,
            "note": "  launch promo  "
        }),
    )
    .await;
    assert_eq!(
        generated.status,
        StatusCode::CREATED,
        "{:?}",
        generated.json
    );
    let code = generated.json["code"]["code"].as_str().expect("code");
    assert!(code.starts_with("VAULT-"));
    assert_eq!(code.len(), 15);
    assert_eq!(generated.json["code"]["status"], "active");
    assert_eq!(generated.json["code"]["note"], "launch promo");
    assert_eq!(generated.json["code"]["max_redemptions"], 1);
    assert_eq!(generated.json["code"]["per_profile_once"], true);
    assert_eq!(generated.json["code"]["redemptions"], 0);
}

#[tokio::test]
async fn operator_code_validation_and_duplicates() {
    let (app, _state) = test_app(11).await;
    for (body, expected_code) in [
        (
            json!({ "wallet": "market", "amount_cents": 0 }),
            "invalid_amount",
        ),
        (
            json!({ "wallet": "cash", "amount_cents": 100 }),
            "invalid_wallet",
        ),
        (
            json!({
                "wallet": "market",
                "amount_cents": 100,
                "expires_at_ms": now_ms() - 1_000
            }),
            "invalid_code_definition",
        ),
        (
            json!({ "wallet": "market", "amount_cents": 100, "max_redemptions": 0 }),
            "invalid_code_definition",
        ),
    ] {
        let response = create_code(&app, body).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{:?}",
            response.json
        );
        assert_eq!(response.json["error"]["code"], expected_code);
    }

    let gift = create_code(
        &app,
        json!({
            "code": "  gift-vault ",
            "wallet": "vault",
            "amount_cents": 1000,
            "max_redemptions": 9,
            "per_profile_once": false
        }),
    )
    .await;
    assert_eq!(gift.status, StatusCode::CREATED);
    assert_eq!(gift.json["code"]["code"], "GIFT-VAULT");
    assert_eq!(gift.json["code"]["wallet"], "vault");
    assert_eq!(gift.json["code"]["per_profile_once"], false);
    let duplicate = create_code(
        &app,
        json!({ "code": "GIFT-VAULT", "wallet": "market", "amount_cents": 100 }),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::CONFLICT);
    assert_eq!(duplicate.json["error"]["code"], "code_exists");

    // Operator auth applies to every mutating operator route.
    let revoke_wrong = send_json(
        &app,
        Method::POST,
        "/api/operator/codes/GIFT-VAULT/revoke",
        &[("Authorization", &bearer("bad-key"))],
        None,
    )
    .await;
    assert_eq!(revoke_wrong.status, StatusCode::FORBIDDEN);
    let reset_missing = send_json(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        &[],
        Some(json!({ "confirm": "RESET" })),
    )
    .await;
    assert_eq!(reset_missing.status, StatusCode::UNAUTHORIZED);
    // Valid key reaches handler and passes auth.
    let after = op_get(&app, "/api/operator/codes").await;
    assert_eq!(after.json["total"], 1);
}

#[tokio::test]
async fn code_redeem_success_and_per_profile_once() {
    let (app, _state) = test_app(11).await;
    let generated = create_code(
        &app,
        json!({ "wallet": "market", "amount_cents": 500, "max_redemptions": 1 }),
    )
    .await;
    let code = generated.json["code"]["code"]
        .as_str()
        .expect("code")
        .to_string();
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    let no_auth = redeem(&app, None, &code).await;
    assert_eq!(no_auth.status, StatusCode::UNAUTHORIZED);
    let bad = redeem(&app, Some(&cookie), "no").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid");
    let unknown = redeem(&app, Some(&cookie), "NOPE-0000-0000").await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
    assert_eq!(unknown.json["error"]["code"], "invalid");

    let messy = format!("  {}  ", code.to_lowercase());
    let redeemed = redeem(&app, Some(&cookie), &messy).await;
    assert_eq!(redeemed.status, StatusCode::OK, "{:?}", redeemed.json);
    assert_eq!(redeemed.json["code"], code);
    assert_eq!(redeemed.json["wallet"], "market");
    assert_eq!(redeemed.json["amount_cents"], 500);
    assert_eq!(redeemed.json["balance_cents"], 35_500);
    assert_eq!(redeemed.json["net_worth_cents"], 70_500);
    assert_eq!(redeemed.json["remaining_redemptions"], 0);
    assert!(redeemed.json["ledger_entry_id"].as_u64().unwrap_or(0) >= 3);
    assert!(redeemed.json["notification_id"].as_u64().unwrap_or(0) >= 1);

    let me = get_with_cookie(&app, "/api/me", &cookie).await;
    assert_eq!(me.json["balances"]["market_cents"], 35_500);
    assert_eq!(me.json["balances"]["vault_cents"], 35_000);
    let notifications = me.json["recent_notifications"]
        .as_array()
        .expect("notifications");
    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0]["kind"], "code_redeemed");

    let again = redeem(&app, Some(&cookie), &code).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.json["error"]["code"], "already_redeemed");
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let limit = redeem(&app, Some(&bob_cookie), &code).await;
    assert_eq!(limit.status, StatusCode::CONFLICT);
    assert_eq!(limit.json["error"]["code"], "limit_reached");
}

#[tokio::test]
async fn code_events_do_not_broadcast_voucher_secret() {
    let (app, state) = test_app(12).await;
    let mut rx = state.events.subscribe();

    let created = create_code(
        &app,
        json!({
            "code": "SECRET-VAULT",
            "wallet": "market",
            "amount_cents": 500,
            "max_redemptions": 1
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(created.json["code"]["code"], "SECRET-VAULT");
    let created_event = tokio::time::timeout(Duration::from_secs(1), rx.recv())
        .await
        .expect("code_created event")
        .expect("event channel open");
    assert_eq!(created_event["reason"], "code_created");
    assert!(created_event.get("code").is_none());
    assert!(!created_event.to_string().contains("SECRET-VAULT"));

    let revoked = op_post(&app, "/api/operator/codes/SECRET-VAULT/revoke", None).await;
    assert_eq!(revoked.status, StatusCode::OK);
    let revoked_event = tokio::time::timeout(Duration::from_secs(1), rx.recv())
        .await
        .expect("code_revoked event")
        .expect("event channel open");
    assert_eq!(revoked_event["reason"], "code_revoked");
    assert!(revoked_event.get("code").is_none());
    assert!(!revoked_event.to_string().contains("SECRET-VAULT"));
}

#[tokio::test]
async fn code_redeem_does_not_broadcast_voucher_secret_in_notification() {
    let (app, state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let mut rx = state.events.subscribe();

    let created = create_code(
        &app,
        json!({
            "code": "SECRET-MULTI",
            "wallet": "market",
            "amount_cents": 500,
            "max_redemptions": 2
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(created.json["code"]["code"], "SECRET-MULTI");

    let redeemed = redeem(&app, Some(&cookie), "secret-multi").await;
    assert_eq!(redeemed.status, StatusCode::OK, "{:?}", redeemed.json);
    assert_eq!(redeemed.json["code"], "SECRET-MULTI");

    let notification_event = loop {
        let event = tokio::time::timeout(Duration::from_secs(1), rx.recv())
            .await
            .expect("notification event")
            .expect("event channel open");
        if event["type"] == "notification" {
            break event;
        }
    };
    assert_eq!(notification_event["type"], "notification");
    assert!(notification_event["revision"].is_i64());
    assert!(notification_event["world_time_ms"].is_i64());
    assert!(
        notification_event.get("notification").is_none()
            && notification_event.get("profile_id").is_none()
            && notification_event.get("title").is_none()
            && notification_event.get("message").is_none(),
        "public SSE notification frame must be a generic invalidation hint: {notification_event}"
    );
    assert!(notification_event.get("code").is_none());
    let serialized = notification_event.to_string();
    assert!(!serialized.contains("SECRET-MULTI"));
    assert!(!serialized.contains("secret-multi"));
    assert!(!serialized.contains("code_redeemed"));
    assert!(!serialized.contains("Code redeemed"));
    assert!(!serialized.contains(&alice));

    let me = get_with_cookie(&app, "/api/me", &cookie).await;
    assert_eq!(me.status, StatusCode::OK);
    assert!(!me.json.to_string().contains("SECRET-MULTI"));
    let inbox = me.json["recent_notifications"]
        .as_array()
        .expect("recent_notifications");
    assert!(
        inbox.iter().any(|note| note["kind"] == "code_redeemed"),
        "private inbox must still receive the code redemption notification"
    );
}

#[tokio::test]
async fn repeatable_codes_expiry_revocation_and_operator_list() {
    let (app, _state) = test_app(11).await;
    let gift = create_code(
        &app,
        json!({
            "code": "gift-vault",
            "wallet": "vault",
            "amount_cents": 1000,
            "max_redemptions": 2,
            "per_profile_once": false
        }),
    )
    .await;
    assert_eq!(gift.status, StatusCode::CREATED);
    let soon = create_code(
        &app,
        json!({
            "code": "SOON-EXPIRE",
            "wallet": "market",
            "amount_cents": 100,
            "max_redemptions": 1,
            "expires_at_ms": now_ms() + 120
        }),
    )
    .await;
    assert_eq!(soon.status, StatusCode::CREATED);
    let generated = create_code(
        &app,
        json!({ "wallet": "market", "amount_cents": 500, "max_redemptions": 1 }),
    )
    .await;
    let generated_code = generated.json["code"]["code"]
        .as_str()
        .expect("code")
        .to_string();
    tokio::time::sleep(Duration::from_millis(160)).await;

    let bob = create_profile(&app, "Bob", "standard").await;
    let (cookie, _) = select_profile(&app, &bob, false).await;
    let expired = redeem(&app, Some(&cookie), "SOON-EXPIRE").await;
    assert_eq!(expired.status, StatusCode::GONE);
    assert_eq!(expired.json["error"]["code"], "expired");

    let first = redeem(&app, Some(&cookie), "gift-vault").await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json["balance_cents"], 36_000);
    assert_eq!(first.json["remaining_redemptions"], 1);
    let second = redeem(&app, Some(&cookie), "GIFT-VAULT").await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.json["balance_cents"], 37_000);
    assert_eq!(second.json["remaining_redemptions"], 0);
    let third = redeem(&app, Some(&cookie), "GIFT-VAULT").await;
    assert_eq!(third.status, StatusCode::CONFLICT);
    assert_eq!(third.json["error"]["code"], "limit_reached");

    let missing = op_post(&app, "/api/operator/codes/MISSING-CODE/revoke", None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "code_not_found");
    let revoked = op_post(&app, "/api/operator/codes/gift-vault/revoke", None).await;
    assert_eq!(revoked.status, StatusCode::OK);
    assert_eq!(revoked.json["code"]["code"], "GIFT-VAULT");
    assert_eq!(revoked.json["code"]["revoked"], true);
    assert_eq!(revoked.json["code"]["status"], "revoked");
    assert!(revoked.json["code"]["revoked_at_ms"].as_i64().is_some());
    let redeem_revoked = redeem(&app, Some(&cookie), "GIFT-VAULT").await;
    assert_eq!(redeem_revoked.status, StatusCode::GONE);
    assert_eq!(redeem_revoked.json["error"]["code"], "code_revoked");

    let list = op_get(&app, "/api/operator/codes").await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.json["total"], 3);
    let items = list.json["items"].as_array().expect("items");
    let find = |code: &str| -> &Value {
        items
            .iter()
            .find(|item| item["code"] == code)
            .unwrap_or_else(|| panic!("missing {code}"))
    };
    assert_eq!(find(&generated_code)["status"], "active");
    assert_eq!(find(&generated_code)["redemptions"], 0);
    let gift_item = find("GIFT-VAULT");
    assert_eq!(gift_item["status"], "revoked");
    assert_eq!(gift_item["redemptions"], 2);
    assert_eq!(gift_item["redeemed_by"], json!([bob]));
    assert_eq!(find("SOON-EXPIRE")["status"], "expired");
}
