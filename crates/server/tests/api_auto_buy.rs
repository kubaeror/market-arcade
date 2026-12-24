//! Auto-Buy / Sniper rules HTTP integration tests: auth, CRUD, partial
//! updates, idempotency, validation errors and tick-triggered fills/notifications.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app_with_helpers};
use engine::market::OrderSide;
use engine::market::requests::OrderRequest;
use serde_json::{Value, json};

const STACK: &str = "sticker-34_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, method, uri, &[("Cookie", cookie)], body).await,
        None => send_json(app, method, uri, &[], body).await,
    }
}

async fn call_idem(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: &str,
    key: &str,
    body: Option<Value>,
) -> TestResponse {
    send_json(
        app,
        method,
        uri,
        &[("Cookie", cookie), ("X-Idempotency-Key", key)],
        body,
    )
    .await
}

fn rule_body(label: &str) -> Value {
    json!({
        "label": label,
        "sku": STACK,
        "max_unit_price_cents": 200,
        "budget_cents": 250,
        "max_qty_per_fill": 2,
        "total_qty": 2,
        "cooldown_ms": 0,
        "min_discount_bps": null,
    })
}

#[tokio::test]
async fn auto_buy_rules_crud_auth_validation_and_idempotency() {
    let (app, _state) = test_app_with_helpers(9501).await;
    // Authentication required on every endpoint.
    assert_eq!(
        call(&app, Method::GET, "/api/me/auto-buy-rules", None, None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/api/me/auto-buy-rules",
            None,
            Some(rule_body("No auth")),
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );

    let alice = create_profile(&app, "Sniper Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let empty = call(
        &app,
        Method::GET,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json["total"], 0);
    assert_eq!(empty.json["items"], json!([]));

    // Validation errors use the structured envelope.
    let invalid = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(json!({
            "label": "",
            "sku": STACK,
            "max_unit_price_cents": 0,
            "budget_cents": 0
        })),
    )
    .await;
    assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid.json["error"]["code"], "invalid_auto_buy_rule");
    let missing = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(json!({
            "label": "Unknown",
            "sku": "missing_sku",
            "max_unit_price_cents": 100,
            "budget_cents": 100
        })),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "sku_not_found");
    let not_sticker = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(json!({
            "label": "Bad sticker",
            "sku": STACK,
            "required_sticker_sku": UNIQUE,
            "max_unit_price_cents": 100,
            "budget_cents": 100
        })),
    )
    .await;
    assert_eq!(not_sticker.status, StatusCode::BAD_REQUEST);
    assert_eq!(not_sticker.json["error"]["code"], "invalid_auto_buy_rule");
    let unique_qty = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(json!({
            "label": "Unique multi",
            "sku": UNIQUE,
            "max_unit_price_cents": 100,
            "budget_cents": 1000,
            "max_qty_per_fill": 2,
            "total_qty": 2
        })),
    )
    .await;
    assert_eq!(unique_qty.status, StatusCode::BAD_REQUEST);
    assert_eq!(unique_qty.json["error"]["code"], "invalid_auto_buy_rule");

    // Create with idempotency replay + reused key with different body.
    let created = call_idem(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        &cookie,
        "auto-buy-create-1",
        Some(rule_body("Budget sniper")),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.json);
    let rule_id = created.json["rule"]["id"]
        .as_str()
        .expect("rule id")
        .to_string();
    assert!(rule_id.starts_with("abr_"));
    assert_eq!(created.json["total"], 1);
    assert_eq!(created.json["rule"]["status"], "active");
    assert!(
        created.json["rule"]["target_name"]
            .as_str()
            .is_some_and(|n| !n.is_empty())
    );
    assert_eq!(created.json["rule"]["remaining_budget_cents"], 250);
    let replay = call_idem(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        &cookie,
        "auto-buy-create-1",
        Some(rule_body("Budget sniper")),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(
        replay.json, created.json,
        "idempotent replay returns original body"
    );
    let list = call(
        &app,
        Method::GET,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(list.json["total"], 1);
    let reused = call_idem(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        &cookie,
        "auto-buy-create-1",
        Some(rule_body("Different body")),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json["error"]["code"], "idempotency_key_reused");

    // Partial update clears nullable predicates with null.
    let updated = call(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule_id}"),
        Some(&cookie),
        Some(json!({
            "label": "Updated sniper",
            "min_discount_bps": 500,
            "wear": "fn",
            "phase": "Ruby",
            "expires_at_ms": null
        })),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json);
    assert_eq!(updated.json["rule"]["label"], "Updated sniper");
    assert_eq!(updated.json["rule"]["min_discount_bps"], 500);
    assert_eq!(updated.json["rule"]["wear"], "fn");
    assert_eq!(updated.json["rule"]["phase"], "Ruby");
    let cleared = call(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule_id}"),
        Some(&cookie),
        Some(json!({ "wear": null, "phase": null })),
    )
    .await;
    assert_eq!(cleared.status, StatusCode::OK);
    assert_eq!(cleared.json["rule"]["wear"], Value::Null);
    assert_eq!(cleared.json["rule"]["phase"], Value::Null);
    assert_eq!(cleared.json["rule"]["min_discount_bps"], 500);

    // Toggle explicit and implicit.
    let paused = call(
        &app,
        Method::POST,
        &format!("/api/me/auto-buy-rules/{rule_id}/toggle"),
        Some(&cookie),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK);
    assert_eq!(paused.json["rule"]["enabled"], false);
    assert_eq!(paused.json["rule"]["status"], "paused");
    let resumed = call(
        &app,
        Method::POST,
        &format!("/api/me/auto-buy-rules/{rule_id}/toggle"),
        Some(&cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(resumed.status, StatusCode::OK);
    assert_eq!(resumed.json["rule"]["enabled"], true);
    assert_eq!(resumed.json["rule"]["status"], "active");

    // Delete + not found envelope.
    let deleted = call(
        &app,
        Method::DELETE,
        &format!("/api/me/auto-buy-rules/{rule_id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(deleted.json["removed"], true);
    assert_eq!(deleted.json["total"], 0);
    let missing = call(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule_id}"),
        Some(&cookie),
        Some(json!({ "label": "Nope" })),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "auto_buy_rule_not_found");
}

#[tokio::test]
async fn auto_buy_tick_fills_ask_emits_notification_and_respects_limits() {
    let (app, state) = test_app_with_helpers(9502).await;
    let seller = create_profile(&app, "Seller", "standard").await;
    let buyer = create_profile(&app, "Buyer Sniper", "standard").await;
    let (cookie, _) = select_profile(&app, &buyer, false).await;
    // Seed seller stack and a resting ask; isolate the tick from bot trading.
    let ask_id;
    {
        let mut world = state.world.lock().await;
        world.bots.initialized = true;
        world.bots.bots.clear();
        world
            .mint_stack(&seller, STACK, 10, 0, "test", None, None)
            .expect("seller stack");
        let now = world.world_time_ms;
        ask_id = world
            .place_order(
                &seller,
                &OrderRequest {
                    kind: "limit".into(),
                    side: "sell".into(),
                    sku: STACK.into(),
                    price_cents: Some(100),
                    qty: 5,
                    ..OrderRequest::default()
                },
                now,
            )
            .expect("ask")
            .order
            .id;
    }
    let created = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(rule_body("Tick sniper")),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.json);
    let rule_id = created.json["rule"]["id"]
        .as_str()
        .expect("rule id")
        .to_string();
    let revision_before = state.world.lock().await.revision;
    let tick = call(
        &app,
        Method::POST,
        "/api/test/ticks",
        None,
        Some(json!({ "ticks": 1 })),
    )
    .await;
    assert_eq!(tick.status, StatusCode::OK, "{:?}", tick.json);

    let list = call(
        &app,
        Method::GET,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(list.status, StatusCode::OK);
    let rule = &list.json["items"][0];
    assert_eq!(rule["id"], rule_id);
    assert_eq!(rule["filled_qty"], 2);
    assert_eq!(rule["spent_cents"], 200);
    assert_eq!(rule["remaining_budget_cents"], 50);
    assert_eq!(rule["remaining_qty"], 0);
    assert_eq!(rule["trigger_count"], 1);
    assert_eq!(rule["enabled"], false);
    assert_eq!(rule["status"], "filled");
    assert_eq!(rule["triggers"].as_array().map(Vec::len), Some(1));
    assert_eq!(rule["triggers"][0]["maker_order_id"], ask_id);
    assert_eq!(rule["triggers"][0]["unit_price_cents"], 100);
    assert_eq!(rule["triggers"][0]["qty"], 2);

    // Buyer notification + journal via /api/me, tape and inventory ownership.
    let me = call(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(me.status, StatusCode::OK);
    assert!(
        me.json["recent_notifications"]
            .as_array()
            .expect("notifications")
            .iter()
            .any(|row| row["kind"] == "auto_buy_fill"
                && row["title"]
                    .as_str()
                    .is_some_and(|t| t.contains("Auto-buy filled")))
    );
    assert!(
        me.json["recent_journal"]
            .as_array()
            .expect("journal")
            .iter()
            .any(|row| row["kind"] == "auto_buy_fill")
    );
    assert!(state.world.lock().await.revision > revision_before);
    {
        let world = state.world.lock().await;
        let ask = world.order_view_by_id(&ask_id).expect("ask");
        assert_eq!(ask.remaining_qty, 3);
        assert_eq!(ask.status, engine::market::OrderStatus::PartiallyFilled);
        let bought: u64 = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == buyer && stack.sku == STACK)
            .map(|stack| stack.qty)
            .sum();
        assert_eq!(bought, 2);
        let sells: usize = world
            .market
            .orders
            .values()
            .filter(|order| {
                order.owner_id == buyer && order.sku == STACK && order.side == OrderSide::Buy
            })
            .count();
        // Only the terminal Market IOC record exists for the buyer, never a resting bid.
        assert!(sells <= 1);
    }
    // Next tick does not rebuy: rule auto-disabled at total quantity.
    let _ = call(
        &app,
        Method::POST,
        "/api/test/ticks",
        None,
        Some(json!({ "ticks": 1 })),
    )
    .await;
    let list = call(
        &app,
        Method::GET,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(list.json["items"][0]["filled_qty"], 2);
    assert_eq!(list.json["items"][0]["spent_cents"], 200);
    // Trying to resume the filled rule is rejected until limits are raised.
    let resume = call(
        &app,
        Method::POST,
        &format!("/api/me/auto-buy-rules/{rule_id}/toggle"),
        Some(&cookie),
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(resume.status, StatusCode::BAD_REQUEST);
    assert_eq!(resume.json["error"]["code"], "invalid_auto_buy_rule");
}

#[tokio::test]
async fn auto_buy_patch_idempotency_is_rule_scoped_and_distinguishes_null_from_omitted() {
    let (app, _state) = test_app_with_helpers(9503).await;
    let alice = create_profile(&app, "Idem Sniper", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    let created1 = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(rule_body("Rule one")),
    )
    .await;
    assert_eq!(created1.status, StatusCode::OK, "{:?}", created1.json);
    let rule1 = created1.json["rule"]["id"]
        .as_str()
        .expect("rule 1")
        .to_string();
    let created2 = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(rule_body("Rule two")),
    )
    .await;
    assert_eq!(created2.status, StatusCode::OK, "{:?}", created2.json);
    let rule2 = created2.json["rule"]["id"]
        .as_str()
        .expect("rule 2")
        .to_string();
    assert_ne!(rule1, rule2);

    // Same rule + same key + identical PATCH body replays the cached result.
    let patch_body = json!({ "label": "First label" });
    let patched = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule1}"),
        &cookie,
        "patch-same-rule",
        Some(patch_body.clone()),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK, "{:?}", patched.json);
    assert_eq!(patched.json["rule"]["label"], "First label");
    let replay = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule1}"),
        &cookie,
        "patch-same-rule",
        Some(patch_body.clone()),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(
        replay.json, patched.json,
        "identical PATCH request replays the original response"
    );

    // Reusing the key on a different rule must conflict, not replay rule 1.
    let cross_rule = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule2}"),
        &cookie,
        "patch-same-rule",
        Some(patch_body),
    )
    .await;
    assert_eq!(cross_rule.status, StatusCode::CONFLICT);
    assert_eq!(cross_rule.json["error"]["code"], "idempotency_key_reused");
    let list = call(
        &app,
        Method::GET,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        None,
    )
    .await;
    let rule2_row = list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["id"].as_str() == Some(rule2.as_str()))
        .expect("rule 2 present");
    assert_eq!(rule2_row["label"], "Rule two");

    // Omitted nullable field and explicit null are different requests.
    let created3 = call(
        &app,
        Method::POST,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        Some(json!({
            "label": "Wear sniper",
            "sku": STACK,
            "wear": "fn",
            "max_unit_price_cents": 200,
            "budget_cents": 250,
            "max_qty_per_fill": 2,
            "total_qty": 2,
            "cooldown_ms": 0
        })),
    )
    .await;
    assert_eq!(created3.status, StatusCode::OK, "{:?}", created3.json);
    let rule3 = created3.json["rule"]["id"]
        .as_str()
        .expect("rule 3")
        .to_string();
    let omitted = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule3}"),
        &cookie,
        "patch-null-key",
        Some(json!({ "label": "Keep wear" })),
    )
    .await;
    assert_eq!(omitted.status, StatusCode::OK, "{:?}", omitted.json);
    assert_eq!(omitted.json["rule"]["wear"], "fn");
    let explicit_null = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule3}"),
        &cookie,
        "patch-null-key",
        Some(json!({ "label": "Keep wear", "wear": null })),
    )
    .await;
    assert_eq!(explicit_null.status, StatusCode::CONFLICT);
    assert_eq!(
        explicit_null.json["error"]["code"],
        "idempotency_key_reused"
    );
    let list = call(
        &app,
        Method::GET,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        None,
    )
    .await;
    let rule3_row = list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["id"].as_str() == Some(rule3.as_str()))
        .expect("rule 3 present");
    assert_eq!(rule3_row["label"], "Keep wear");
    assert_eq!(
        rule3_row["wear"], "fn",
        "conflicting explicit-null request must not clear the predicate"
    );

    // Explicit-null PATCH replays for its own identical body, but conflicts
    // with an omitted-field body reusing the same key.
    let cleared = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule3}"),
        &cookie,
        "patch-clear-key",
        Some(json!({ "wear": null })),
    )
    .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json);
    assert_eq!(cleared.json["rule"]["wear"], Value::Null);
    let clear_replay = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule3}"),
        &cookie,
        "patch-clear-key",
        Some(json!({ "wear": null })),
    )
    .await;
    assert_eq!(clear_replay.status, StatusCode::OK);
    assert_eq!(clear_replay.json, cleared.json);
    let omitted_conflict = call_idem(
        &app,
        Method::PATCH,
        &format!("/api/me/auto-buy-rules/{rule3}"),
        &cookie,
        "patch-clear-key",
        Some(json!({ "label": "Rule three relabeled" })),
    )
    .await;
    assert_eq!(omitted_conflict.status, StatusCode::CONFLICT);
    assert_eq!(
        omitted_conflict.json["error"]["code"],
        "idempotency_key_reused"
    );

    // Toggle and delete idempotency still replay correctly.
    let toggled = call_idem(
        &app,
        Method::POST,
        &format!("/api/me/auto-buy-rules/{rule2}/toggle"),
        &cookie,
        "toggle-key",
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(toggled.status, StatusCode::OK, "{:?}", toggled.json);
    assert_eq!(toggled.json["rule"]["enabled"], false);
    let toggle_replay = call_idem(
        &app,
        Method::POST,
        &format!("/api/me/auto-buy-rules/{rule2}/toggle"),
        &cookie,
        "toggle-key",
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(toggle_replay.status, StatusCode::OK);
    assert_eq!(toggle_replay.json, toggled.json);

    let deleted = call_idem(
        &app,
        Method::DELETE,
        &format!("/api/me/auto-buy-rules/{rule1}"),
        &cookie,
        "delete-key",
        None,
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:?}", deleted.json);
    assert_eq!(deleted.json["removed"], true);
    let delete_replay = call_idem(
        &app,
        Method::DELETE,
        &format!("/api/me/auto-buy-rules/{rule1}"),
        &cookie,
        "delete-key",
        None,
    )
    .await;
    assert_eq!(delete_replay.status, StatusCode::OK);
    assert_eq!(delete_replay.json, deleted.json);
}
