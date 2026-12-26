//! Task T36: Vault offer bundle/range summary fields, concrete selectable
//! offers with owner/source/TTL metadata, selection preview/execute and stale
//! 409 contracts.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};
use server::state::AppState;

const STACK: &str = "sticker-34_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn request(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> TestResponse {
    let mut all = headers.to_vec();
    if let Some(cookie) = cookie {
        all.push(("Cookie", cookie));
    }
    send_json(app, method, uri, &all, body).await
}

async fn funded_profile(app: &Router, state: &AppState, name: &str) -> (String, String) {
    let id = create_profile(app, name, "standard").await;
    {
        let mut world = state.world.lock().await;
        let profile = world.profile_mut(&id).expect("profile");
        profile.balances.vault_cents = 1_000_000_000;
        profile.balances.market_cents = 1_000_000_000;
    }
    let (cookie, _) = select_profile(app, &id, false).await;
    (id, cookie)
}

#[tokio::test]
async fn vault_list_detail_emit_exact_offer_summary_and_concrete_offers() {
    let (app, _state) = test_app(30).await;

    let detail = get(&app, &format!("/api/vault/items/{UNIQUE}")).await;
    assert_eq!(detail.status, StatusCode::OK, "{:?}", detail.json);
    let offer_count = detail.json["offer_count"].as_u64().expect("offer_count");
    assert!(offer_count >= 1);
    assert_eq!(detail.json["offer_depth_units"], offer_count);
    let ask_min = detail.json["ask_min_cents"]
        .as_i64()
        .expect("ask_min_cents");
    let ask_max = detail.json["ask_max_cents"]
        .as_i64()
        .expect("ask_max_cents");
    assert!(ask_min > 0 && ask_max >= ask_min);
    assert_eq!(detail.json["offer_source"], "vault_house_retail");
    assert!(detail.json["offer_generation"].as_u64().unwrap_or(0) > 0);
    assert!(detail.json["offer_expires_tick"].as_u64().unwrap_or(0) > 0);
    assert!(detail.json["offer_expires_at_ms"].as_i64().unwrap_or(0) > 0);
    assert!(detail.json["offer_ttl_ticks"].as_u64().unwrap_or(0) > 0);
    assert!(detail.json["buyback_depth_units"].is_u64());

    let offers = detail.json["offers"].as_array().expect("offers");
    assert_eq!(offers.len() as u64, offer_count);
    let offer = &offers[0];
    assert!(offer["offer_id"].is_u64());
    assert_eq!(offer["offer_id"], offer["slot_id"]);
    assert_eq!(offer["kind"], "instance");
    assert!(offer["instance_id"].as_str().is_some());
    assert!(offer["price_cents"].as_i64().unwrap_or(0) > 0);
    assert_eq!(offer["available_qty"], 1);
    assert_eq!(offer["owner_actor_id"], "vault_retail");
    assert_eq!(offer["owner_label"], "VAULT730 Store");
    assert_eq!(offer["source"], "vault_house_retail");
    assert_eq!(offer["executable"], true);
    assert_eq!(offer["generation"], detail.json["offer_generation"]);
    assert_eq!(offer["expires_at_ms"], detail.json["offer_expires_at_ms"]);
    assert!(offer["expires_at_ms"].as_i64().unwrap_or(0) > 0);
    assert!(offer["float_micro"].is_i64() || offer["float_micro"].is_null());
    assert!(offer["pattern_seed"].is_u64() || offer["pattern_seed"].is_null());

    let instances = detail.json["instances"].as_array().expect("instances");
    assert!(!instances.is_empty());
    let instance = &instances[0];
    assert!(instance["offer_id"].is_u64());
    assert_eq!(instance["slot_id"], instance["offer_id"]);
    assert_eq!(instance["owner_actor_id"], "vault_retail");
    assert_eq!(instance["owner_label"], "VAULT730 Store");
    assert_eq!(instance["source"], "vault_house_retail");
    assert_eq!(instance["executable"], true);
    assert_eq!(instance["available_qty"], 1);
    assert!(instance["expires_at_ms"].as_i64().unwrap_or(0) > 0);
    assert!(instance["ttl_ticks"].as_u64().unwrap_or(0) > 0);

    let ask_levels = detail.json["ask_levels"].as_array().expect("ask_levels");
    assert!(!ask_levels.is_empty());
    let ask_level = &ask_levels[0];
    assert_eq!(ask_level["level"], 1);
    assert!(ask_level["price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(ask_level["qty"].as_u64().unwrap_or(0) > 0);
    assert_eq!(ask_level["source"], "vault_house_retail");
    assert_eq!(ask_level["owner_label"], "VAULT730 Store");
    assert!(ask_level["offer_id"].is_u64());
    assert!(ask_level["expires_at_ms"].as_i64().unwrap_or(0) > 0);

    let bid_levels = detail.json["bid_levels"].as_array().expect("bid_levels");
    assert!(bid_levels.iter().all(|level| {
        level["source"] == "vault_house_buyback"
            && level["owner_label"] == "VAULT730 Store"
            && level["price_cents"].as_i64().unwrap_or(0) > 0
            && level["offer_id"].is_u64()
            && level["expires_at_ms"].as_i64().unwrap_or(0) > 0
    }));

    // Stackable detail exposes tranche ask levels and summary range fields.
    let stack = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(stack.status, StatusCode::OK);
    assert!(stack.json["offer_count"].as_u64().unwrap_or(0) >= 1);
    assert!(stack.json["ask_min_cents"].as_i64().unwrap_or(0) > 0);
    assert!(stack.json["ask_max_cents"].as_i64().unwrap_or(0) > 0);
    assert!(stack.json["offer_depth_units"].as_u64().unwrap_or(0) > 0);
    assert!(
        !stack.json["ask_levels"]
            .as_array()
            .expect("ask levels")
            .is_empty()
    );
    let stack_bids = stack.json["bid_levels"].as_array().expect("bid levels");
    assert!(!stack_bids.is_empty());
    assert!(stack.json["buyback_depth_units"].as_u64().unwrap_or(0) > 0);
    let bid_level = &stack_bids[0];
    assert_eq!(bid_level["source"], "vault_house_buyback");
    assert_eq!(bid_level["owner_label"], "VAULT730 Store");
    assert!(bid_level["price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(bid_level["qty"].as_u64().unwrap_or(0) > 0);
    assert!(bid_level["offer_id"].is_u64());
    assert!(bid_level["expires_at_ms"].as_i64().unwrap_or(0) > 0);

    // List card carries the exact T19 field names/values.
    let list = get(
        &app,
        &format!("/api/vault/items?search={UNIQUE}&per_page=10"),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK);
    let item = list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["sku"] == UNIQUE)
        .expect("item present");
    for field in [
        "offer_count",
        "ask_min_cents",
        "ask_max_cents",
        "offer_depth_units",
    ] {
        assert_eq!(item[field], detail.json[field], "field {field}");
    }
}

#[tokio::test]
async fn vault_checkout_and_buyback_selection_stale_409_and_receipts() {
    let (app, state) = test_app(31).await;
    let (profile_id, cookie) = funded_profile(&app, &state, "Offer Buyer").await;

    let detail = get(&app, &format!("/api/vault/items/{UNIQUE}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    let offers = detail.json["offers"].as_array().expect("offers");
    let offer = offers
        .iter()
        .min_by_key(|offer| {
            (
                offer["price_cents"].as_i64().unwrap_or(i64::MAX),
                offer["offer_id"].as_u64().unwrap_or(u64::MAX),
            )
        })
        .expect("cheapest offer");
    let offer_id = offer["offer_id"].as_u64().expect("offer id");
    let instance_id = offer["instance_id"].as_str().expect("instance id");
    let price = offer["price_cents"].as_i64().expect("price");
    let generation = detail.json["offer_generation"]
        .as_u64()
        .expect("generation");

    let preview_body = json!({
        "items": [{
            "instance_id": instance_id,
            "qty": 1,
            "expected_unit_price_cents": price,
            "offer_id": offer_id,
            "expected_generation": generation,
            "max_price_cents": price,
        }],
        "expected_total_cents": price,
        "accept_changed": false,
        "offer_generation": generation,
        "max_slippage_bps": 100_000,
    });
    let preview = request(
        &app,
        Method::POST,
        "/api/vault/checkout/preview",
        Some(&cookie),
        Some(preview_body.clone()),
        &[],
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["offer_generation"], generation);
    assert_eq!(preview.json["offer_source"], "vault_house_retail");
    assert_eq!(
        preview.json["offer_ttl_ticks"],
        detail.json["offer_ttl_ticks"]
    );
    assert_eq!(
        preview.json["offer_expires_at_ms"],
        detail.json["offer_expires_at_ms"]
    );
    let line = &preview.json["lines"][0];
    assert_eq!(line["selected_offer_ids"], json!([offer_id]));
    assert_eq!(line["offer_generation"], generation);
    assert_eq!(line["weighted_average_price_cents"], price);
    assert_eq!(line["slippage_bps"], 0);
    assert_eq!(line["offer_source"], "vault_house_retail");

    // Stale generation 409 with structured extras.
    let mut stale_body = preview_body.clone();
    stale_body["offer_generation"] = json!(generation + 7);
    stale_body["items"][0]["expected_generation"] = json!(generation + 7);
    let stale_response = request(
        &app,
        Method::POST,
        "/api/vault/checkout/preview",
        Some(&cookie),
        Some(stale_body),
        &[],
    )
    .await;
    assert_eq!(
        stale_response.status,
        StatusCode::CONFLICT,
        "{:?}",
        stale_response.json
    );
    assert_eq!(stale_response.json["error"]["code"], "vault_offer_stale");
    assert_eq!(
        stale_response.json["error"]["reason"],
        "generation_mismatch"
    );

    // Execute selected offer with idempotency header.
    let executed = request(
        &app,
        Method::POST,
        "/api/vault/checkout",
        Some(&cookie),
        Some(preview_body),
        &[("X-Idempotency-Key", "t36-vault-offer-checkout")],
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json);
    assert_eq!(executed.json["purchased_instances"], json!([instance_id]));
    assert_eq!(executed.json["purchased_offer_ids"], json!([offer_id]));
    assert_eq!(executed.json["counterparty_label"], "VAULT730 Treasury");
    assert_eq!(executed.json["counterparty_actor_id"], "vault_treasury");
    assert_eq!(executed.json["counterparty_source"], "vault_house_retail");
    assert!(
        executed.json["profile_balance_delta_cents"]
            .as_i64()
            .unwrap_or(0)
            < 0
    );
    assert!(
        executed.json["counterparty_balance_delta_cents"]
            .as_i64()
            .unwrap_or(0)
            > 0
    );
    let tape = get(&app, &format!("/api/tape?sku={UNIQUE}&limit=5")).await;
    assert_eq!(tape.status, StatusCode::OK);
    assert_eq!(tape.json["items"][0]["seller_label"], "VAULT730 Store");
    assert_eq!(tape.json["items"][0]["buyer_label"], "Offer Buyer");

    // Stackable checkout selection with ask-level offer id.
    let stack_detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(stack_detail.status, StatusCode::OK);
    let stack_level = &stack_detail.json["ask_levels"][0];
    let stack_offer_id = stack_level["offer_id"].as_u64().expect("level offer id");
    let stack_generation = stack_detail.json["offer_generation"]
        .as_u64()
        .expect("generation");
    let stack_price = stack_level["price_cents"].as_i64().expect("price");
    let stack_preview = request(
        &app,
        Method::POST,
        "/api/vault/checkout/preview",
        Some(&cookie),
        Some(json!({
            "items": [{
                "sku": STACK,
                "qty": 1,
                "expected_unit_price_cents": stack_price,
                "offer_ids": [stack_offer_id],
                "expected_generation": stack_generation,
                "max_price_cents": stack_price,
            }],
            "offer_generation": stack_generation,
            "max_slippage_bps": 0,
        })),
        &[],
    )
    .await;
    assert_eq!(
        stack_preview.status,
        StatusCode::OK,
        "{:?}",
        stack_preview.json
    );
    assert_eq!(
        stack_preview.json["lines"][0]["selected_offer_ids"],
        json!([stack_offer_id])
    );
    assert_eq!(
        stack_preview.json["lines"][0]["weighted_average_price_cents"],
        stack_price
    );

    // Buyback bid selection: mint a stack to the profile, preview with bid id.
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&profile_id, STACK, 2, 0, "test", None, None)
            .expect("mint stack");
    }
    let bid_level = &stack_detail.json["bid_levels"][0];
    let bid_offer_id = bid_level["offer_id"].as_u64().expect("bid offer id");
    let bid_price = bid_level["price_cents"].as_i64().expect("bid price");
    let buyback_preview = request(
        &app,
        Method::POST,
        "/api/vault/buyback/preview",
        Some(&cookie),
        Some(json!({
            "items": [{
                "sku": STACK,
                "qty": 1,
                "offer_id": bid_offer_id,
                "expected_generation": stack_generation,
                "min_price_cents": bid_price,
            }]
        })),
        &[],
    )
    .await;
    assert_eq!(
        buyback_preview.status,
        StatusCode::OK,
        "{:?}",
        buyback_preview.json
    );
    assert_eq!(buyback_preview.json["offer_source"], "vault_house_buyback");
    assert_eq!(buyback_preview.json["offer_generation"], stack_generation);
    assert!(
        buyback_preview.json["bid_depth_units"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    assert_eq!(
        buyback_preview.json["lines"][0]["selected_offer_id"],
        bid_offer_id
    );
    assert_eq!(
        buyback_preview.json["lines"][0]["unit_price_cents"],
        bid_price
    );

    // Stale buyback offer generation returns 409 vault_offer_stale.
    let stale_buyback = request(
        &app,
        Method::POST,
        "/api/vault/buyback/preview",
        Some(&cookie),
        Some(json!({
            "items": [{
                "sku": STACK,
                "qty": 1,
                "offer_id": bid_offer_id,
                "expected_generation": stack_generation + 9,
            }]
        })),
        &[],
    )
    .await;
    assert_eq!(stale_buyback.status, StatusCode::CONFLICT);
    assert_eq!(stale_buyback.json["error"]["code"], "vault_offer_stale");
    assert_eq!(stale_buyback.json["error"]["reason"], "generation_mismatch");

    let executed_buyback = request(
        &app,
        Method::POST,
        "/api/vault/buyback",
        Some(&cookie),
        Some(json!({
            "items": [{
                "sku": STACK,
                "qty": 1,
                "offer_id": bid_offer_id,
                "expected_generation": stack_generation,
                "min_price_cents": bid_price,
            }]
        })),
        &[],
    )
    .await;
    assert_eq!(
        executed_buyback.status,
        StatusCode::OK,
        "{:?}",
        executed_buyback.json
    );
    assert_eq!(
        executed_buyback.json["sold_offer_ids"],
        json!([bid_offer_id])
    );
    assert_eq!(
        executed_buyback.json["counterparty_label"],
        "VAULT730 Treasury"
    );
    assert_eq!(
        executed_buyback.json["counterparty_actor_id"],
        "vault_treasury"
    );
}
