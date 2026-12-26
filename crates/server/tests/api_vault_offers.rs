//! Task T36: Vault offer bundle/range summary fields, concrete selectable
//! offers with owner/source/TTL metadata, selection preview/execute and stale
//! 409 contracts.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app, test_app_full};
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
            && level["owner_actor_id"] == "vault_treasury"
            && level["owner_label"] == "VAULT730 Treasury"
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
    assert_eq!(bid_level["owner_actor_id"], "vault_treasury");
    assert_eq!(bid_level["owner_label"], "VAULT730 Treasury");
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
    assert_eq!(executed.json["counterparty_source"], "vault_house_treasury");
    assert_eq!(executed.json["offer_owner_actor_id"], "vault_retail");
    assert_eq!(executed.json["offer_owner_label"], "VAULT730 Store");
    assert_eq!(executed.json["offer_source"], "vault_house_retail");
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
    assert_eq!(
        executed_buyback.json["counterparty_source"],
        "vault_house_buyback"
    );
    assert_eq!(
        executed_buyback.json["offer_owner_actor_id"],
        "vault_treasury"
    );
    assert_eq!(
        executed_buyback.json["offer_owner_label"],
        "VAULT730 Treasury"
    );
    assert_eq!(executed_buyback.json["offer_source"], "vault_house_buyback");
}

#[tokio::test]
async fn vault_expired_generation_crossing_ttl_returns_409() {
    let (app, state) = test_app(32).await;
    let (profile_id, cookie) = funded_profile(&app, &state, "Expiry Buyer").await;
    let detail = get(&app, &format!("/api/vault/items/{UNIQUE}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    let offer = &detail.json["offers"][0];
    let generation = detail.json["offer_generation"]
        .as_u64()
        .expect("generation");
    let offer_id = offer["offer_id"].as_u64().expect("offer id");
    let instance_id = offer["instance_id"].as_str().expect("instance id");
    let price = offer["price_cents"].as_i64().expect("price");
    let stack_detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(stack_detail.status, StatusCode::OK);
    let stack_generation = stack_detail.json["offer_generation"]
        .as_u64()
        .expect("stack generation");
    let bid_level = &stack_detail.json["bid_levels"][0];
    let bid_offer_id = bid_level["offer_id"].as_u64().expect("bid offer id");
    let bid_price = bid_level["price_cents"].as_i64().expect("bid price");
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&profile_id, STACK, 2, 0, "test", None, None)
            .expect("mint expiry buyback stack");
        let ttl_ms = engine::vault::VAULT_OFFER_TTL_TICKS
            .saturating_mul(u64::try_from(world.rules.tick_ms.max(1)).unwrap_or(1));
        world.world_time_ms = world
            .world_time_ms
            .saturating_add(i64::try_from(ttl_ms).unwrap_or(i64::MAX));
    }
    let expired = request(
        &app,
        Method::POST,
        "/api/vault/checkout/preview",
        Some(&cookie),
        Some(json!({
            "items": [{
                "instance_id": instance_id,
                "qty": 1,
                "expected_unit_price_cents": price,
                "offer_id": offer_id,
                "expected_generation": generation,
                "max_price_cents": price,
            }],
            "offer_generation": generation,
        })),
        &[],
    )
    .await;
    assert_eq!(expired.status, StatusCode::CONFLICT, "{:?}", expired.json);
    assert_eq!(expired.json["error"]["code"], "vault_offer_stale");
    assert_eq!(expired.json["error"]["reason"], "expired");

    let mismatched = request(
        &app,
        Method::POST,
        "/api/vault/checkout/preview",
        Some(&cookie),
        Some(json!({
            "items": [{
                "instance_id": instance_id,
                "qty": 1,
                "expected_unit_price_cents": price,
                "offer_id": offer_id,
                "expected_generation": generation + 99,
            }],
        })),
        &[],
    )
    .await;
    assert_eq!(mismatched.status, StatusCode::CONFLICT);
    assert_eq!(mismatched.json["error"]["reason"], "generation_mismatch");

    let expired_buyback = request(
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
        expired_buyback.status,
        StatusCode::CONFLICT,
        "{:?}",
        expired_buyback.json
    );
    assert_eq!(expired_buyback.json["error"]["code"], "vault_offer_stale");
    assert_eq!(expired_buyback.json["error"]["reason"], "expired");
}

#[tokio::test]
async fn vault_bulk_unique_checkout_returns_exact_offer_ids_once() {
    const FLOATLESS: &str = "skin-vanilla-weapon_bayonet_normal";
    let (app, state) = test_app_full(33).await;
    let (_profile_id, cookie) = funded_profile(&app, &state, "Bulk Offer Buyer").await;
    {
        let mut world = state.world.lock().await;
        while world.vault_available_offer_instances(FLOATLESS).len() < 3 {
            world
                .mint_instance(
                    engine::vault::HOUSE_RETAIL_ACTOR,
                    FLOATLESS,
                    0,
                    None,
                    Some("normal".to_string()),
                    10_000,
                    "test",
                    None,
                    None,
                )
                .expect("mint house floatless");
        }
        // Keep tracked virtual stock above concrete house offers so checkout
        // materialization never burns the selected concrete offers.
        world.vault.stock_units.insert(FLOATLESS.to_string(), 20);
    }
    let detail = get(&app, &format!("/api/vault/items/{FLOATLESS}")).await;
    assert_eq!(detail.status, StatusCode::OK, "{:?}", detail.json);
    let generation = detail.json["offer_generation"]
        .as_u64()
        .expect("generation");
    let offers: Vec<&Value> = detail.json["offers"]
        .as_array()
        .expect("offers")
        .iter()
        .filter(|offer| offer["kind"] == "instance")
        .take(2)
        .collect();
    assert_eq!(offers.len(), 2);
    let ids: Vec<u64> = offers
        .iter()
        .map(|offer| offer["offer_id"].as_u64().expect("offer id"))
        .collect();
    let max_price = offers
        .iter()
        .filter_map(|offer| offer["price_cents"].as_i64())
        .max()
        .expect("price");
    let first_price = offers[0]["price_cents"].as_i64().expect("price");
    let body = json!({
        "items": [{
            "sku": FLOATLESS,
            "qty": 2,
            "expected_unit_price_cents": first_price,
            "offer_ids": ids,
            "expected_generation": generation,
            "max_price_cents": max_price,
        }],
        "offer_generation": generation,
        "max_slippage_bps": 100_000,
    });
    let preview = request(
        &app,
        Method::POST,
        "/api/vault/checkout/preview",
        Some(&cookie),
        Some(body.clone()),
        &[],
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["lines"][0]["kind"], "bulk");
    assert_eq!(preview.json["lines"][0]["selected_offer_ids"], json!(ids));
    let executed = request(
        &app,
        Method::POST,
        "/api/vault/checkout",
        Some(&cookie),
        Some(body),
        &[("X-Idempotency-Key", "t36-bulk-offer-ids")],
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json);
    assert_eq!(executed.json["purchased_offer_ids"], json!(ids));
    assert_eq!(
        executed.json["purchased_offer_ids"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        executed.json["purchased_instances"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
}

#[tokio::test]
async fn vault_u32_offer_levels_above_255_serialize_with_price_level() {
    let (app, state) = test_app(34).await;
    {
        let mut world = state.world.lock().await;
        while world.vault_available_offer_instances(UNIQUE).len() < 300 {
            world
                .mint_instance(
                    engine::vault::HOUSE_RETAIL_ACTOR,
                    UNIQUE,
                    100_000,
                    None,
                    Some("normal".to_string()),
                    10_000,
                    "test",
                    None,
                    None,
                )
                .expect("mint house unique");
        }
    }
    let detail = get(&app, &format!("/api/vault/items/{UNIQUE}")).await;
    assert_eq!(detail.status, StatusCode::OK, "{:?}", detail.json);
    assert_eq!(detail.json["offer_count"], 300);
    let offers = detail.json["offers"].as_array().expect("offers");
    assert_eq!(offers.len(), 300);
    let max_slot = offers
        .iter()
        .filter_map(|offer| offer["offer_id"].as_u64())
        .max()
        .expect("offer ids");
    assert!(max_slot > 255, "fixture covers u32 offer ids above 255");
    let mut prices: Vec<i64> = offers
        .iter()
        .filter_map(|offer| offer["price_cents"].as_i64())
        .collect();
    prices.sort_unstable();
    prices.dedup();
    let expected_level = |price: i64| -> u64 {
        u64::try_from(
            prices
                .iter()
                .position(|candidate| *candidate == price)
                .expect("price present"),
        )
        .expect("rank")
            + 1
    };
    for offer in offers {
        let price = offer["price_cents"].as_i64().expect("price");
        assert_eq!(
            offer["level"],
            expected_level(price),
            "offer level is the real distinct price-level rank, not saturated offer rank"
        );
        assert!(offer["level"].as_u64().unwrap_or(0) <= prices.len() as u64);
    }
    let ask_levels = detail.json["ask_levels"].as_array().expect("ask levels");
    for level in ask_levels {
        let price = level["price_cents"].as_i64().expect("level price");
        assert_eq!(level["level"], expected_level(price));
    }
    let total_level_qty: u64 = ask_levels
        .iter()
        .filter_map(|level| level["qty"].as_u64())
        .sum();
    assert_eq!(total_level_qty, 300);
    let instances = detail.json["instances"].as_array().expect("instances");
    let offer_levels: std::collections::BTreeMap<u64, u64> = detail.json["offers"]
        .as_array()
        .expect("offers")
        .iter()
        .filter_map(|offer| Some((offer["offer_id"].as_u64()?, offer["level"].as_u64()?)))
        .collect();
    for instance in instances {
        let offer_id = instance["offer_id"].as_u64().expect("offer id");
        assert_eq!(
            instance["level"].as_u64(),
            offer_levels.get(&offer_id).copied()
        );
    }
}
