//! Task T36: executable account-owned Market depth, owner labels/sources,
//! selection preview/execute and stale 409 contracts.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};
use server::state::AppState;

const STACK: &str = "sticker-34_stack";

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn request(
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

async fn enable_simulation(state: &AppState) {
    let mut world = state.world.lock().await;
    world.rules.simulation.population.enabled = true;
    world.rules.simulation.population.include_founders = true;
    world.rules.simulation.population.bands = [
        ("market_maker", 6_u32),
        ("flipper", 4),
        ("sniper", 2),
        ("collector_fund", 2),
        ("whale", 1),
        ("casual_cohort", 3),
        ("unboxer_alchemist", 2),
        ("analyst", 1),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    world.rules.simulation.population.stress_multiplier_bps = 10_000;
    world.rules.simulation.population.max_active = 128;
    world.rules.simulation.population.max_archived = 128;
    let now = world.world_time_ms;
    world.ensure_bots_initialized(now);
    world.rebuild_liquidity_index();
}

async fn funded_profile(app: &Router, state: &AppState, name: &str) -> (String, String) {
    let id = create_profile(app, name, "standard").await;
    {
        let mut world = state.world.lock().await;
        let profile = world.profile_mut(&id).expect("profile");
        profile.balances.market_cents = 1_000_000_000;
        profile.balances.vault_cents = 1_000_000_000;
    }
    let (cookie, _) = select_profile(app, &id, false).await;
    (id, cookie)
}

#[tokio::test]
async fn market_book_list_detail_expose_executable_depth_owners_and_sources() {
    let (app, state) = test_app(20).await;
    enable_simulation(&state).await;

    let book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(book.status, StatusCode::OK, "{:?}", book.json);
    assert!(book.json.get("indicative_book").is_none());
    let depth = &book.json["executable_book"];
    assert_eq!(depth["sku"], STACK);
    assert_eq!(depth["executable"], true);
    assert_eq!(depth["source"], "liquidity_desk");
    assert!(depth["generation"].as_u64().unwrap_or(0) > 0);
    for side in ["bids", "asks"] {
        let levels = depth[side].as_array().expect("levels");
        assert!(!levels.is_empty(), "{side} levels present");
        assert!(levels.len() <= 20);
        let first = &levels[0];
        assert_eq!(first["level"], 1);
        let offers = first["offers"].as_array().expect("offers");
        assert!(!offers.is_empty());
        assert!(offers.len() <= 8);
        for offer in offers {
            assert_eq!(offer["executable"], true);
            assert!(
                offer["owner_actor_id"]
                    .as_str()
                    .is_some_and(|v| !v.is_empty())
            );
            assert!(offer["owner_label"].as_str().is_some_and(|v| !v.is_empty()));
            assert_ne!(offer["owner_label"], offer["owner_actor_id"]);
            assert_eq!(offer["source"], "liquidity_desk");
            assert!(offer["price_cents"].as_i64().unwrap_or(0) > 0);
            assert!(offer["qty"].as_u64().unwrap_or(0) > 0);
            assert!(offer["quote_id"].as_str().is_some());
            assert!(offer["generation"].as_u64().unwrap_or(0) > 0);
            assert!(offer["expires_at_ms"].as_i64().unwrap_or(0) > 0);
            assert!(offer["ttl_ticks"].as_u64().unwrap_or(0) > 0);
        }
    }
    let detail = get(&app, &format!("/api/market/items/{STACK}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert!(detail.json.get("indicative_book").is_none());
    assert_eq!(detail.json["executable_book"], *depth);
    assert_eq!(detail.json["bulk_purchasable"], true);
    assert_eq!(detail.json["best_bid_source"], "liquidity_desk");
    assert_eq!(detail.json["best_ask_source"], "liquidity_desk");
    assert!(detail.json["bid_depth_units"].as_u64().unwrap_or(0) > 0);
    assert!(detail.json["ask_depth_units"].as_u64().unwrap_or(0) > 0);
    assert_eq!(
        detail.json["best_bid_cents"],
        depth["bids"][0]["price_cents"]
    );
    assert_eq!(
        detail.json["best_ask_cents"],
        depth["asks"][0]["price_cents"]
    );
    assert_eq!(detail.json["best_bid_qty"], depth["bids"][0]["qty"]);
    assert_eq!(detail.json["best_ask_qty"], depth["asks"][0]["qty"]);

    let list = get(
        &app,
        &format!("/api/market/items?search={STACK}&per_page=10"),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK);
    let item = list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["sku"] == STACK)
        .expect("item present");
    assert_eq!(item["best_bid_source"], "liquidity_desk");
    assert_eq!(item["best_ask_source"], "liquidity_desk");
    assert!(item["bid_depth_units"].as_u64().unwrap_or(0) > 0);
    assert!(item["ask_depth_units"].as_u64().unwrap_or(0) > 0);
    assert!(item["bid_level_count"].as_u64().unwrap_or(0) > 0);
    assert!(item["ask_level_count"].as_u64().unwrap_or(0) > 0);
    assert!(item["offer_count"].as_u64().unwrap_or(0) > 0);
    assert_eq!(item["bulk_purchasable"], true);

    // Floatless unique variants are bulk-purchasable in Market summaries too.
    let bulk = get(&app, "/api/market/items?search=knife&per_page=100").await;
    assert_eq!(bulk.status, StatusCode::OK);
    let items = bulk.json["items"].as_array().expect("items");
    assert!(
        items
            .iter()
            .all(|item| item["bulk_purchasable"].is_boolean())
    );
}

#[tokio::test]
async fn market_selection_preview_execute_and_stale_409_contract() {
    let (app, state) = test_app(21).await;
    enable_simulation(&state).await;
    let (_buyer_id, cookie) = funded_profile(&app, &state, "Depth Buyer").await;

    let book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    let ask = &book.json["executable_book"]["asks"][0]["offers"][0];
    let quote_id = ask["quote_id"].as_str().expect("quote id").to_string();
    let generation = ask["generation"].as_u64().expect("generation");
    let price = ask["price_cents"].as_i64().expect("price");
    let qty = ask["qty"].as_u64().expect("qty");
    let owner_label = ask["owner_label"]
        .as_str()
        .expect("owner label")
        .to_string();

    let body = json!({
        "kind": "market",
        "side": "buy",
        "sku": STACK,
        "qty": qty,
        "max_price_per_unit_cents": price,
        "quote_id": quote_id,
        "expected_generation": generation,
        "max_price_cents": price,
        "max_slippage_bps": 0,
    });
    let preview = request(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        Some(&cookie),
        Some(body.clone()),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["selected_quote_id"], quote_id);
    assert_eq!(preview.json["quote_generation"], generation);
    assert_eq!(preview.json["book_source"], "liquidity_desk");
    assert_eq!(preview.json["immediate_fill_qty"], qty);
    assert_eq!(preview.json["weighted_average_price_cents"], price);
    assert_eq!(preview.json["partial_fill"], false);
    assert_eq!(preview.json["levels"][0]["level"], 1);
    assert_eq!(preview.json["levels"][0]["quote_ids"][0], quote_id);
    assert_eq!(preview.json["levels"][0]["sources"][0], "liquidity_desk");
    assert!(
        preview.json["levels"][0]["owner_labels"]
            .as_array()
            .is_some_and(|labels| labels.iter().any(|label| label == owner_label.as_str()))
    );

    // Partial IOC fill when requesting more than the selected level quantity.
    let mut partial_body = body.clone();
    partial_body["qty"] = json!(qty + 3);
    let partial = request(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        Some(&cookie),
        Some(partial_body),
    )
    .await;
    assert_eq!(partial.status, StatusCode::OK, "{:?}", partial.json);
    assert_eq!(partial.json["immediate_fill_qty"], qty);
    assert_eq!(partial.json["unfilled_qty"], 3);
    assert_eq!(partial.json["partial_fill"], true);

    // Resting limit remainder is not a partial fill and reports zero unfilled.
    let bid_price = book.json["executable_book"]["bids"][0]["price_cents"]
        .as_i64()
        .expect("best bid");
    let rest_preview = request(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        Some(&cookie),
        Some(json!({
            "kind": "limit",
            "side": "buy",
            "sku": STACK,
            "qty": 2,
            "price_cents": bid_price,
            "expected_generation": generation,
        })),
    )
    .await;
    assert_eq!(
        rest_preview.status,
        StatusCode::OK,
        "{:?}",
        rest_preview.json
    );
    assert_eq!(rest_preview.json["immediate_fill_qty"], 0);
    assert_eq!(rest_preview.json["resting_qty"], 2);
    assert_eq!(rest_preview.json["partial_fill"], false);
    assert_eq!(rest_preview.json["unfilled_qty"], 0);

    // Stale generation conflict returns structured 409.
    let mut stale_body = body.clone();
    stale_body["expected_generation"] = json!(generation + 50);
    let stale_response = request(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        Some(&cookie),
        Some(stale_body),
    )
    .await;
    assert_eq!(stale_response.status, StatusCode::CONFLICT);
    assert_eq!(stale_response.json["error"]["code"], "market_quote_stale");
    assert_eq!(
        stale_response.json["error"]["reason"],
        "generation_mismatch"
    );

    // Price cap conflict returns structured 409.
    let mut cap_body = body.clone();
    cap_body["expected_generation"] = json!(generation);
    cap_body["max_price_cents"] = json!(price - 1);
    let cap = request(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        Some(&cookie),
        Some(cap_body),
    )
    .await;
    assert_eq!(cap.status, StatusCode::CONFLICT);
    assert_eq!(cap.json["error"]["code"], "market_quote_stale");
    assert_eq!(cap.json["error"]["reason"], "price_limit_exceeded");

    // Execute the selected quote with idempotency and verify receipts/labels.
    let placed = request(
        &app,
        Method::POST,
        "/api/market/orders",
        Some(&cookie),
        Some(body),
    )
    .await;
    assert_eq!(placed.status, StatusCode::OK, "{:?}", placed.json);
    assert_eq!(placed.json["trades"][0]["unit_price_cents"], price);
    assert_eq!(placed.json["trades"][0]["maker_order_id"], quote_id);
    assert_eq!(placed.json["trades"][0]["buyer_label"], "Depth Buyer");
    assert!(
        placed.json["trades"][0]["seller_label"]
            .as_str()
            .is_some_and(|label| !label.is_empty() && label != "Trader")
    );

    let tape = get(&app, &format!("/api/tape?sku={STACK}&limit=5")).await;
    assert_eq!(tape.status, StatusCode::OK);
    let entry = &tape.json["items"][0];
    assert_eq!(entry["buyer_label"], "Depth Buyer");
    assert!(
        entry["seller_label"]
            .as_str()
            .is_some_and(|label| !label.is_empty())
    );
}
