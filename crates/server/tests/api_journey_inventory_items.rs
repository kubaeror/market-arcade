//! Task 12 full HTTP journey (part 1b): inventory, lockers, moves,
//! auto-file rules, watchlist, containers, trade-ups, sticker craft and
//! provenance certification via the HTTP API and test helpers.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app_with_helpers};
use serde_json::{Value, json};

const STICKER: &str = "sticker-34_stack";
const CASE_SKU: &str = "crate-4669_stack";
const KEY_SKU: &str = "key-1385_stack";
const CONSUMER_SKU: &str = "skin-93c8e6d94f2a_fn_normal";
const CRAFT_SKU: &str = "skin-24736fc09703_fn_normal";
const KNIFE_SKU: &str = "skin-d4d2d91dc87b_fn_normal";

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
async fn journey_inventory_containers_tradeups_stickers_and_provenance() {
    let (app, state) = test_app_with_helpers(904).await;
    let alice = create_profile(&app, "Items Alice", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": STICKER, "quantity": 2 }),
    )
    .await;
    // Inventory, lockers, moves, auto-file rules and watchlist.
    let inv = call(
        &app,
        Method::GET,
        "/api/inventory?group_by=locker&sort=value&sort_dir=desc",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(inv.status, StatusCode::OK);
    assert!(inv.json["total"].as_u64().unwrap_or(0) >= 1);
    let groups = call(
        &app,
        Method::GET,
        "/api/inventory/groups?group_by=category",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(groups.status, StatusCode::OK);
    let locker = call(
        &app,
        Method::POST,
        "/api/inventory/lockers",
        Some(&alice_cookie),
        Some(json!({ "name": "Journey Box", "icon": "hammer", "color": "#336699" })),
    )
    .await;
    assert_eq!(locker.status, StatusCode::OK);
    let locker_id = locker.json["locker"]["id"]
        .as_str()
        .expect("locker")
        .to_string();
    let patched = call(
        &app,
        Method::PATCH,
        &format!("/api/inventory/lockers/{locker_id}"),
        Some(&alice_cookie),
        Some(json!({ "name": "Renamed Box" })),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK);
    let stack_id = inv.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["kind"] == "stack"))
        .and_then(|item| item["stack_id"].as_str())
        .expect("owned stack")
        .to_string();
    let moved = call(
        &app,
        Method::POST,
        "/api/inventory/move",
        Some(&alice_cookie),
        Some(json!({
            "stacks": [{ "stack_id": stack_id, "qty": 1 }],
            "locker_id": locker_id
        })),
    )
    .await;
    assert_eq!(moved.status, StatusCode::OK);
    assert_eq!(moved.json["moved_stack_units"], 1);
    let rule = call(
        &app,
        Method::POST,
        "/api/inventory/rules",
        Some(&alice_cookie),
        Some(json!({
            "name": "Stickers to Box",
            "locker_id": locker_id,
            "conditions": { "category": "stickers" }
        })),
    )
    .await;
    assert_eq!(rule.status, StatusCode::OK);
    let rule_id = rule.json["rule"]["id"].as_str().expect("rule").to_string();
    let rules = call(
        &app,
        Method::GET,
        "/api/inventory/rules",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(rules.status, StatusCode::OK);
    let updated_rule = call(
        &app,
        Method::PUT,
        &format!("/api/inventory/rules/{rule_id}"),
        Some(&alice_cookie),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(updated_rule.status, StatusCode::OK);
    let reorder = call(
        &app,
        Method::POST,
        "/api/inventory/rules/reorder",
        Some(&alice_cookie),
        Some(json!({ "rule_ids": [rule_id] })),
    )
    .await;
    assert_eq!(reorder.status, StatusCode::OK);
    let apply = call(
        &app,
        Method::POST,
        "/api/inventory/rules/apply",
        Some(&alice_cookie),
        Some(json!({ "dry_run": true })),
    )
    .await;
    assert_eq!(apply.status, StatusCode::OK);
    let deleted_rule = call(
        &app,
        Method::DELETE,
        &format!("/api/inventory/rules/{rule_id}"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(deleted_rule.status, StatusCode::OK);
    let deleted_locker = call(
        &app,
        Method::DELETE,
        &format!("/api/inventory/lockers/{locker_id}"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(deleted_locker.status, StatusCode::OK);
    let watch = call(
        &app,
        Method::POST,
        "/api/watchlist",
        Some(&alice_cookie),
        Some(json!({ "sku": STICKER })),
    )
    .await;
    assert_eq!(watch.status, StatusCode::OK);
    let watchlist = call(
        &app,
        Method::GET,
        "/api/watchlist",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(watchlist.json["total"], 1);
    let unwatch = call(
        &app,
        Method::DELETE,
        &format!("/api/watchlist/{STICKER}"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(unwatch.status, StatusCode::OK);

    // Containers, trade-ups, sticker craft, pedigree and certification.
    helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": CASE_SKU, "quantity": 1 }),
    )
    .await;
    helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": KEY_SKU, "quantity": 1 }),
    )
    .await;
    let container_preview = call(
        &app,
        Method::POST,
        "/api/containers/preview",
        Some(&alice_cookie),
        Some(json!({ "sku": CASE_SKU, "qty": 1 })),
    )
    .await;
    assert_eq!(container_preview.status, StatusCode::OK);
    assert_eq!(container_preview.json["requires_key"], true);
    let opened = call(
        &app,
        Method::POST,
        "/api/containers/open",
        Some(&alice_cookie),
        Some(json!({ "sku": CASE_SKU, "qty": 1 })),
    )
    .await;
    assert_eq!(opened.status, StatusCode::OK, "{:?}", opened.json);
    assert_eq!(opened.json["opened_qty"], 1);
    helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": CONSUMER_SKU, "quantity": 10 }),
    )
    .await;
    let tradeup_items = call(
        &app,
        Method::GET,
        "/api/inventory?kind=instance&per_page=100",
        Some(&alice_cookie),
        None,
    )
    .await;
    let inputs: Vec<Value> = tradeup_items.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| item["sku"] == CONSUMER_SKU)
        .filter_map(|item| item["instance_id"].as_str().map(|id| json!(id)))
        .take(10)
        .collect();
    assert_eq!(inputs.len(), 10);
    let tradeup_preview = call(
        &app,
        Method::POST,
        "/api/tradeups/preview",
        Some(&alice_cookie),
        Some(json!({ "instance_ids": inputs })),
    )
    .await;
    assert_eq!(tradeup_preview.status, StatusCode::OK);
    assert_eq!(tradeup_preview.json["contract_kind"], "standard");
    let tradeup = call(
        &app,
        Method::POST,
        "/api/tradeups/execute",
        Some(&alice_cookie),
        Some(json!({ "instance_ids": inputs })),
    )
    .await;
    assert_eq!(tradeup.status, StatusCode::OK, "{:?}", tradeup.json);
    assert!(tradeup.json["output_instance_id"].is_string());

    // Sticker craft on a unique skin, then pedigree and certification.
    let craft_item = helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": CRAFT_SKU, "quantity": 1 }),
    )
    .await;
    let craft_id = craft_item.json["instance_ids"][0]
        .as_str()
        .expect("craft instance")
        .to_string();
    helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": STICKER, "quantity": 4 }),
    )
    .await;
    let sticker_body = json!({ "stickers": [{ "sku": STICKER, "qty": 2 }] });
    let sticker_preview = call(
        &app,
        Method::POST,
        &format!("/api/items/{craft_id}/stickers/preview"),
        Some(&alice_cookie),
        Some(sticker_body.clone()),
    )
    .await;
    assert_eq!(sticker_preview.status, StatusCode::OK);
    let sticker_apply = call(
        &app,
        Method::POST,
        &format!("/api/items/{craft_id}/stickers/apply"),
        Some(&alice_cookie),
        Some(sticker_body),
    )
    .await;
    assert_eq!(sticker_apply.status, StatusCode::OK);
    let knife_item = helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": KNIFE_SKU, "quantity": 1 }),
    )
    .await;
    let knife_id = knife_item.json["instance_ids"][0]
        .as_str()
        .expect("knife instance")
        .to_string();
    let pedigree = call(
        &app,
        Method::GET,
        &format!("/api/items/{knife_id}/pedigree"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(pedigree.status, StatusCode::OK);
    helper(
        &app,
        "/api/test/contacts",
        json!({ "profile_id": alice, "contact": "iris_chen", "level": 3 }),
    )
    .await;
    let certify_preview = call(
        &app,
        Method::POST,
        "/api/certify/preview",
        Some(&alice_cookie),
        Some(json!({ "instance_id": knife_id })),
    )
    .await;
    assert_eq!(certify_preview.status, StatusCode::OK);
    let certify = call(
        &app,
        Method::POST,
        "/api/certify/execute",
        Some(&alice_cookie),
        Some(json!({ "instance_id": knife_id })),
    )
    .await;
    assert_eq!(certify.status, StatusCode::OK, "{:?}", certify.json);
    assert!(certify.json["certificate"]["id"].is_string());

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
