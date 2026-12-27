//! Task 6 VAULT730 HTTP integration tests: public reads, auth, checkout
//! preview/conflict/acceptance, buyback, promos, intake, inventory/lockers/
//! rules and watchlist.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};
use server::state::AppState;

const STICKER: &str = "sticker-34_stack";
const CHEAP: &str = "skin-24736fc09703_fn_normal";

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn send(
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

async fn post(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send(app, Method::POST, uri, Some(cookie), Some(body)).await
}

#[tokio::test]
async fn public_vault_reads_and_mutation_auth_envelopes() {
    let (app, state) = test_app(11).await;
    let items = get(&app, "/api/vault/items?per_page=5").await;
    assert_eq!(items.status, StatusCode::OK);
    assert_eq!(items.json["total"], 4100);
    assert_eq!(items.json["per_page"], 5);
    assert_eq!(items.json["items"].as_array().map(Vec::len), Some(5));
    let first = &items.json["items"][0];
    assert!(first["sale_cents"].as_i64().unwrap_or(0) > 0);
    assert!(first["stock_units"].is_number());
    assert!(first["intake_state"].is_string());
    assert!(first["demand_label"].is_string());
    assert!(first["demand_score_bps"].is_number());
    assert!(first["discount_vs_reference_bps"].is_number());
    assert!(first["preview_stickers"].is_array());
    assert!(first["preview_float_micro"].is_null() || first["preview_float_micro"].is_i64());
    assert!(first["delivery_lock_ms"].as_i64().unwrap_or(0) > 0);
    assert!(first["promo_purchase"].is_boolean());
    let below = get(
        &app,
        "/api/vault/items?below_steam=true&sort=below_steam&per_page=100",
    )
    .await;
    assert_eq!(below.status, StatusCode::OK);
    let below_items = below.json["items"].as_array().expect("items");
    assert!(!below_items.is_empty(), "fresh shelf has below-Steam deals");
    let below_discounts: Vec<i64> = below_items
        .iter()
        .map(|item| item["discount_vs_reference_bps"].as_i64().unwrap_or(0))
        .collect();
    assert!(below_discounts.iter().all(|discount| *discount > 0));
    assert!(
        below_discounts.windows(2).all(|pair| pair[0] >= pair[1]),
        "below_steam sort must be non-increasing by discount"
    );
    let promo_only = get(
        &app,
        "/api/vault/items?only_promo=true&sort=promo&per_page=100",
    )
    .await;
    assert_eq!(promo_only.status, StatusCode::OK);
    let promo_items = promo_only.json["items"].as_array().expect("items");
    assert!(!promo_items.is_empty(), "fresh shelf has active promos");
    assert!(promo_items.iter().all(|item| item["promo"].is_object()));
    let promo_discounts: Vec<i64> = promo_items
        .iter()
        .map(|item| item["discount_vs_reference_bps"].as_i64().unwrap_or(0))
        .collect();
    assert!(
        promo_discounts.windows(2).all(|pair| pair[0] >= pair[1]),
        "promo sort must order promos by discount desc"
    );
    let ratio = get(
        &app,
        "/api/vault/items?sort=price_to_steam_asc&per_page=100",
    )
    .await;
    assert_eq!(ratio.status, StatusCode::OK);
    let ratio_items = ratio.json["items"].as_array().expect("items");
    assert!(ratio_items.len() >= 2);
    for pair in ratio_items.windows(2) {
        let a_sale = pair[0]["sale_cents"].as_i64().expect("a sale");
        let a_ref = pair[0]["reference_price_cents"].as_i64().expect("a ref");
        let b_sale = pair[1]["sale_cents"].as_i64().expect("b sale");
        let b_ref = pair[1]["reference_price_cents"].as_i64().expect("b ref");
        assert!(
            i128::from(a_sale) * i128::from(b_ref) <= i128::from(b_sale) * i128::from(a_ref),
            "price_to_steam_asc must be non-decreasing"
        );
    }

    let sorted = get(
        &app,
        "/api/vault/items?category=stickers&sort=price_asc&in_stock=true&per_page=50",
    )
    .await;
    assert_eq!(sorted.status, StatusCode::OK);
    let prices: Vec<i64> = sorted.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|item| item["sale_cents"].as_i64())
        .collect();
    assert!(prices.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(
        sorted.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["category"] == "stickers")
    );

    let knives = get(&app, "/api/vault/items?category=knives&per_page=1").await;
    assert_eq!(knives.status, StatusCode::OK);
    let gloves = get(&app, "/api/vault/items?category=gloves&per_page=1").await;
    assert_eq!(gloves.status, StatusCode::OK);
    let multi = get(
        &app,
        "/api/vault/items?categories=knives,gloves&per_page=1000",
    )
    .await;
    assert_eq!(multi.status, StatusCode::OK);
    assert_eq!(
        multi.json["total"],
        knives.json["total"].as_u64().unwrap_or(0) + gloves.json["total"].as_u64().unwrap_or(0)
    );
    assert!(
        multi.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| matches!(item["category"].as_str(), Some("knives" | "gloves")))
    );
    let unknown_category = get(&app, "/api/vault/items?categories=knives,nope").await;
    assert_eq!(unknown_category.status, StatusCode::BAD_REQUEST);
    assert_eq!(unknown_category.json["error"]["code"], "invalid_request");
    let empty_categories = get(&app, "/api/vault/items?categories=").await;
    assert_eq!(empty_categories.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty_categories.json["error"]["code"], "invalid_request");
    let empty_token = get(&app, "/api/vault/items?categories=knives,,gloves").await;
    assert_eq!(empty_token.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty_token.json["error"]["code"], "invalid_request");

    let detail = get(&app, &format!("/api/vault/items/{STICKER}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["sku"], STICKER);
    assert!(detail.json["quote"]["sale_cents"].as_i64().unwrap_or(0) > 0);
    assert!(detail.json["stock_units"].is_number());
    assert!(detail.json["variants"].is_array());
    assert!(detail.json["instances"].is_array());
    assert!(detail.json["history"].is_array());
    assert!(detail.json["quota"].is_null());
    let cheap_detail = get(&app, &format!("/api/vault/items/{CHEAP}")).await;
    assert_eq!(cheap_detail.status, StatusCode::OK);
    let instances = cheap_detail.json["instances"]
        .as_array()
        .expect("instances");
    assert!(
        !instances.is_empty(),
        "curated world seeds unique retail stock"
    );
    assert_eq!(instances[0]["sticker_slots"], 5);
    assert!(instances[0]["sticker_slots_free"].is_u64());
    assert!(instances[0]["sticker_previews"].is_array());
    let missing = get(&app, "/api/vault/items/not-a-sku").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "sku_not_found");
    let bad_sort = get(&app, "/api/vault/items?sort=nope").await;
    assert_eq!(bad_sort.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_sort.json["error"]["code"], "invalid_sort");

    let intake = get(&app, "/api/vault/intake").await;
    assert_eq!(intake.status, StatusCode::OK);
    assert_eq!(intake.json["categories"].as_array().map(Vec::len), Some(16));
    assert_eq!(intake.json["total"], 4081);
    assert!(intake.json["user_quota"].is_null());
    let promos = get(&app, "/api/vault/promos").await;
    assert_eq!(promos.status, StatusCode::OK);
    assert!(promos.json["total"].as_u64().unwrap_or(0) >= 4);
    assert!(promos.json["items"].as_array().is_some_and(
        |items| !items.is_empty() && items.iter().all(|item| item["campaign_id"].is_string())
    ));
    let campaigns = get(&app, "/api/vault/campaigns").await;
    assert_eq!(campaigns.status, StatusCode::OK);
    assert!((4..=6).contains(&campaigns.json["active"].as_array().map_or(0, Vec::len)));
    assert!(
        campaigns.json["upcoming"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    let deals = get(&app, "/api/vault/deals?limit=4").await;
    assert_eq!(deals.status, StatusCode::OK);
    assert!(
        deals.json["sections"]
            .as_array()
            .is_some_and(|sections| sections.len() >= 5)
    );

    // All mutations require a valid active session cookie.
    for (uri, body) in [
        ("/api/vault/checkout/preview", json!({ "items": [] })),
        ("/api/vault/checkout", json!({ "items": [] })),
        ("/api/vault/buyback/preview", json!({ "items": [] })),
        ("/api/vault/buyback", json!({ "items": [] })),
        ("/api/watchlist", json!({ "sku": STICKER })),
        (
            "/api/containers/preview",
            json!({ "sku": "crate-4669_stack" }),
        ),
        ("/api/tradeups/preview", json!({ "instance_ids": [] })),
        ("/api/certify/preview", json!({ "instance_id": "inst_1" })),
    ] {
        let response = send(&app, Method::POST, uri, None, Some(body)).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(response.json["error"]["code"], "unauthorized");
    }
    let inventory_unauth = get(&app, "/api/inventory").await;
    assert_eq!(inventory_unauth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(inventory_unauth.json["error"]["code"], "unauthorized");

    // With a session cookie the public read includes viewer quota and the
    // authenticated inventory endpoint works.
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let detail = send(
        &app,
        Method::GET,
        &format!("/api/vault/items/{STICKER}"),
        Some(&cookie),
        None,
    )
    .await;
    assert!(detail.json["quota"]["limit_units"].as_u64().is_some());
    let intake = send(&app, Method::GET, "/api/vault/intake", Some(&cookie), None).await;
    assert!(intake.json["user_quota"]["limit_units"].as_u64().is_some());
    let inv = send(&app, Method::GET, "/api/inventory", Some(&cookie), None).await;
    assert_eq!(inv.status, StatusCode::OK);
    assert_eq!(inv.json["lockers"].as_array().map(Vec::len), Some(4));
    assert!(inv.json["items"].is_array());
    assert!(inv.json["groups"].is_array());
    let _: &AppState = &state;
}

#[tokio::test]
async fn vault_checkout_conflict_acceptance_promos_and_buyback_flow() {
    let (app, state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let detail = send(
        &app,
        Method::GET,
        &format!("/api/vault/items/{STICKER}"),
        Some(&cookie),
        None,
    )
    .await;
    let unit_price = detail.json["quote"]["sale_cents"].as_i64().expect("sale");
    let stock_before = detail.json["stock_units"].as_u64().expect("stock");
    let me_before = send(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    let balance_before = me_before.json["balances"]["vault_cents"]
        .as_i64()
        .expect("balance");

    // Preview current cart.
    let cart = json!({ "items": [{ "sku": STICKER, "qty": 1 }] });
    let preview = post(&app, "/api/vault/checkout/preview", &cookie, cart.clone()).await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["total_cents"].as_i64(), Some(unit_price));
    assert_eq!(preview.json["all_available"], true);
    assert_eq!(preview.json["changed_lines"], json!([]));
    // Stale expected price returns structured conflict and no mutation.
    let stale_cart = json!({
        "items": [{ "sku": STICKER, "qty": 1, "expected_unit_price_cents": unit_price - 1 }],
        "expected_total_cents": unit_price - 1,
        "accept_changed": false
    });
    let conflict = post(&app, "/api/vault/checkout", &cookie, stale_cart.clone()).await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.json["error"]["code"], "vault_checkout_conflict");
    assert_eq!(
        conflict.json["error"]["new_total_cents"].as_i64(),
        Some(unit_price)
    );
    assert!(conflict.json["error"]["changed_lines"].is_array());
    let me_after_conflict = send(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(
        me_after_conflict.json["balances"]["vault_cents"],
        balance_before
    );
    // Explicit acceptance executes atomically.
    let accepted = json!({
        "items": [{ "sku": STICKER, "qty": 1, "expected_unit_price_cents": unit_price - 1 }],
        "expected_total_cents": unit_price - 1,
        "accept_changed": true
    });
    let executed = post(&app, "/api/vault/checkout", &cookie, accepted).await;
    assert_eq!(executed.status, StatusCode::OK);
    assert_eq!(executed.json["total_cents"].as_i64(), Some(unit_price));
    assert!(executed.json["purchased_stacks"].as_array().is_some());
    assert!(executed.json["lock_until_ms"].as_i64().unwrap_or(0) > 0);
    let me_after = send(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(
        me_after.json["balances"]["vault_cents"].as_i64(),
        Some(balance_before - unit_price)
    );
    let detail_after = send(
        &app,
        Method::GET,
        &format!("/api/vault/items/{STICKER}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(
        detail_after.json["stock_units"].as_u64(),
        Some(stock_before - 1)
    );
    // Buyback a fresh unlocked stack via HTTP.
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.vault.stock_units.insert(STICKER.to_string(), 0);
        if let Some(sku_state) = world.vault.skus.get_mut(STICKER) {
            sku_state.intake_state = engine::vault::IntakeState::Open;
            sku_state.state_since_ms = now;
        }
        let _ = world.refresh_vault_category_state("stickers");
        world
            .mint_stack(&alice, STICKER, 3, 60, "test", None, None)
            .expect("mint stack for buyback");
    }
    let buyback = json!({ "items": [{ "sku": STICKER, "qty": 2 }] });
    let buyback_preview = post(&app, "/api/vault/buyback/preview", &cookie, buyback.clone()).await;
    assert_eq!(buyback_preview.status, StatusCode::OK);
    let payout = buyback_preview.json["total_cents"]
        .as_i64()
        .expect("payout");
    assert!(payout > 0);
    let buyback_result = post(&app, "/api/vault/buyback", &cookie, buyback.clone()).await;
    assert_eq!(buyback_result.status, StatusCode::OK);
    assert_eq!(buyback_result.json["total_cents"].as_i64(), Some(payout));
    let me_after_buyback = send(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(
        me_after_buyback.json["balances"]["vault_cents"].as_i64(),
        Some(balance_before - unit_price + payout)
    );
    let tape = get(&app, "/api/tape?venue=vault_buyback").await;
    assert!(tape.json["total"].as_u64().unwrap_or(0) >= 1);
    let intake_after = send(&app, Method::GET, "/api/vault/intake", Some(&cookie), None).await;
    assert_eq!(
        intake_after.json["user_quota"]["used_units"].as_u64(),
        Some(2)
    );
    // Promo appears in the public promo endpoint and changes checkout preview.
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.vault.promos.clear();
        world.vault.promo_campaigns.clear();
        world
            .create_vault_promo(STICKER, "clearance", 4_000, 5, now, now + 3_600_000)
            .expect("promo");
    }
    let promos = get(&app, "/api/vault/promos").await;
    assert_eq!(promos.json["total"], 1);
    assert_eq!(promos.json["items"][0]["sku"], STICKER);
    let promo_preview = post(&app, "/api/vault/checkout/preview", &cookie, cart).await;
    assert_eq!(promo_preview.status, StatusCode::OK);
    assert!(promo_preview.json["lines"][0]["promo_id"].is_string());
    assert_eq!(
        promo_preview.json["lines"][0]["promo_discount_bps"].as_u64(),
        Some(4_000)
    );
    // FULL intake state rejects buyback with a typed error envelope.
    {
        let mut world = state.world.lock().await;
        world.vault.stock_units.insert(STICKER.to_string(), 0);
        if let Some(sku_state) = world.vault.skus.get_mut(STICKER) {
            sku_state.intake_state = engine::vault::IntakeState::Full;
        }
        world
            .mint_stack(&alice, STICKER, 1, 10, "test", None, None)
            .expect("mint stack");
    }
    let rejected = post(
        &app,
        "/api/vault/buyback/preview",
        &cookie,
        json!({ "items": [{ "sku": STICKER, "qty": 1 }] }),
    )
    .await;
    assert_eq!(rejected.status, StatusCode::CONFLICT);
    assert_eq!(rejected.json["error"]["code"], "vault_intake_full");
    assert_eq!(rejected.json["error"]["sku"], STICKER);
}

#[tokio::test]
async fn public_buyback_json_ignores_internal_stack_id_and_preserves_sku_selection() {
    let (app, state) = test_app(914).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let (older_stack, newer_stack) = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.vault.stock_units.insert(STICKER.to_string(), 0);
        if let Some(sku_state) = world.vault.skus.get_mut(STICKER) {
            sku_state.intake_state = engine::vault::IntakeState::Open;
            sku_state.state_since_ms = now;
        }
        let _ = world.refresh_vault_category_state("stickers");
        let older = world
            .mint_stack_with_metadata(engine::inventory::StackMintSpec {
                owner_id: alice.clone(),
                sku: STICKER.to_string(),
                qty: 1,
                cost_basis_total_cents: 50,
                source: "test".to_string(),
                origin_source: "test_older".to_string(),
                acquired_at_ms: Some(now - 1_000),
                ..engine::inventory::StackMintSpec::default()
            })
            .expect("older stack");
        let newer = world
            .mint_stack_with_metadata(engine::inventory::StackMintSpec {
                owner_id: alice.clone(),
                sku: STICKER.to_string(),
                qty: 1,
                cost_basis_total_cents: 70,
                source: "test".to_string(),
                origin_source: "test_newer".to_string(),
                acquired_at_ms: Some(now),
                ..engine::inventory::StackMintSpec::default()
            })
            .expect("newer stack");
        (older, newer)
    };
    assert_ne!(
        older_stack, newer_stack,
        "fixture lots must stay separate for SKU selection coverage"
    );
    let body = json!({
        "items": [{ "sku": STICKER, "qty": 1, "stack_id": newer_stack }]
    });
    let preview = post(&app, "/api/vault/buyback/preview", &cookie, body.clone()).await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    let payout = preview.json["total_cents"].as_i64().expect("payout");
    assert!(payout > 0);
    let result = post(&app, "/api/vault/buyback", &cookie, body).await;
    assert_eq!(result.status, StatusCode::OK, "{:?}", result.json);
    assert_eq!(result.json["total_cents"].as_i64(), Some(payout));
    let world = state.world.lock().await;
    assert!(
        !world.inventory.stacks.contains_key(&older_stack),
        "existing SKU/qty selection consumes the older lot first"
    );
    assert!(
        world.inventory.stacks.contains_key(&newer_stack),
        "public stack_id must not select the referenced newer lot"
    );
}

#[tokio::test]
async fn inventory_lockers_moves_rules_and_watchlist_http_flow() {
    let (app, state) = test_app(13).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let stack_id;
    let instance_id;
    {
        let mut world = state.world.lock().await;
        stack_id = world
            .mint_stack(&alice, STICKER, 7, 100, "test", None, None)
            .expect("stack");
        instance_id = world
            .mint_instance(
                &alice,
                CHEAP,
                50_000,
                Some("fn".into()),
                Some("normal".into()),
                250,
                "test",
                None,
                None,
            )
            .expect("instance");
    }
    let inv = send(
        &app,
        Method::GET,
        "/api/inventory?group_by=locker&sort=value&sort_dir=desc",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(inv.status, StatusCode::OK);
    assert_eq!(inv.json["total"], 2);
    assert_eq!(inv.json["instance_count"], 1);
    assert_eq!(inv.json["stack_count"], 1);
    assert_eq!(inv.json["group_by"], "locker");
    assert!(inv.json["items"][0]["promo_purchase"].is_boolean());
    assert!(inv.json["items"][1]["promo_purchase"].is_boolean());
    let wear_filtered = send(
        &app,
        Method::GET,
        "/api/inventory?wear=fn&edition=normal&float_min_micro=40000&float_max_micro=60000",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(wear_filtered.status, StatusCode::OK);
    assert_eq!(wear_filtered.json["total"], 1);
    assert_eq!(wear_filtered.json["items"][0]["sku"], CHEAP);
    assert_eq!(inv.json["lockers"].as_array().map(Vec::len), Some(4));
    assert!(
        inv.json["items"][0]["value_cents"].as_i64().unwrap_or(0)
            >= inv.json["items"][1]["value_cents"].as_i64().unwrap_or(0)
    );
    let filtered = send(
        &app,
        Method::GET,
        "/api/inventory?kind=stack&search=sticker",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(filtered.json["total"], 1);
    assert_eq!(filtered.json["items"][0]["stack_id"], stack_id);
    let groups = send(
        &app,
        Method::GET,
        "/api/inventory/groups?group_by=category",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(groups.status, StatusCode::OK);
    assert!(!groups.json["groups"].as_array().expect("groups").is_empty());

    // Locker CRUD + partial stack move + delete moves contents to Main Shelf.
    let created = post(
        &app,
        "/api/inventory/lockers",
        &cookie,
        json!({ "name": "Craft Box", "icon": "hammer", "color": "#336699" }),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK);
    let locker_id = created.json["locker"]["id"]
        .as_str()
        .expect("id")
        .to_string();
    assert_eq!(locker_id, "locker_5");
    let patched = send(
        &app,
        Method::PATCH,
        &format!("/api/inventory/lockers/{locker_id}"),
        Some(&cookie),
        Some(json!({ "name": "Renamed Box" })),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK);
    assert_eq!(patched.json["locker"]["name"], "Renamed Box");
    let moved = post(
        &app,
        "/api/inventory/move",
        &cookie,
        json!({
            "instance_ids": [instance_id],
            "stacks": [{ "stack_id": stack_id, "qty": 3 }],
            "locker_id": locker_id
        }),
    )
    .await;
    assert_eq!(moved.status, StatusCode::OK);
    assert_eq!(moved.json["moved_stack_units"], 3);
    let after_move = send(
        &app,
        Method::GET,
        &format!("/api/inventory?locker_id={locker_id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(after_move.json["total"], 2);
    assert_eq!(after_move.json["total_units"], 4);
    let deleted = send(
        &app,
        Method::DELETE,
        &format!("/api/inventory/lockers/{locker_id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(deleted.json["moved_instances"], 1);
    assert_eq!(deleted.json["moved_stacks"], 1);
    let main_delete = send(
        &app,
        Method::DELETE,
        "/api/inventory/lockers/locker_1",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(main_delete.status, StatusCode::BAD_REQUEST);
    assert_eq!(main_delete.json["error"]["code"], "invalid_locker");

    // Auto-file rule CRUD/reorder/apply dry-run and execute.
    let rule = post(
        &app,
        "/api/inventory/rules",
        &cookie,
        json!({
            "name": "Stickers to Flipping",
            "locker_id": "locker_2",
            "conditions": { "category": "stickers" }
        }),
    )
    .await;
    assert_eq!(rule.status, StatusCode::OK);
    let rule_id = rule.json["rule"]["id"]
        .as_str()
        .expect("rule id")
        .to_string();
    let new_stack;
    {
        let mut world = state.world.lock().await;
        new_stack = world
            .mint_stack(&alice, STICKER, 1, 10, "container", None, None)
            .expect("new stack");
    }
    let dry = post(
        &app,
        "/api/inventory/rules/apply",
        &cookie,
        json!({ "dry_run": true }),
    )
    .await;
    assert_eq!(dry.status, StatusCode::OK);
    assert_eq!(dry.json["dry_run"], true);
    assert!(
        dry.json["moves"]
            .as_array()
            .expect("moves")
            .iter()
            .any(|mv| mv["item_id"] == new_stack)
    );
    let applied = post(
        &app,
        "/api/inventory/rules/apply",
        &cookie,
        json!({ "dry_run": false }),
    )
    .await;
    assert_eq!(applied.status, StatusCode::OK);
    assert!(!applied.json["moves"].as_array().expect("moves").is_empty());
    let updated = send(
        &app,
        Method::PUT,
        &format!("/api/inventory/rules/{rule_id}"),
        Some(&cookie),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK);
    assert_eq!(updated.json["rule"]["enabled"], false);
    let reordered = post(
        &app,
        "/api/inventory/rules/reorder",
        &cookie,
        json!({ "rule_ids": [rule_id] }),
    )
    .await;
    assert_eq!(reordered.status, StatusCode::OK);
    let rules = send(
        &app,
        Method::GET,
        "/api/inventory/rules",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(rules.json["total"], 1);
    let deleted_rule = send(
        &app,
        Method::DELETE,
        &format!("/api/inventory/rules/{rule_id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(deleted_rule.status, StatusCode::OK);

    // Watchlist endpoints (toggle, explicit set, delete, unknown SKU).
    let watch = send(&app, Method::GET, "/api/watchlist", Some(&cookie), None).await;
    assert_eq!(watch.json["items"], json!([]));
    let toggled = post(&app, "/api/watchlist", &cookie, json!({ "sku": STICKER })).await;
    assert_eq!(toggled.status, StatusCode::OK);
    assert_eq!(toggled.json["toggle"]["watched"], true);
    let toggled_off = post(&app, "/api/watchlist", &cookie, json!({ "sku": STICKER })).await;
    assert_eq!(toggled_off.json["toggle"]["watched"], false);
    let set_on = post(
        &app,
        "/api/inventory/watchlist",
        &cookie,
        json!({ "sku": STICKER, "watched": true }),
    )
    .await;
    assert_eq!(set_on.json["toggle"]["watched"], true);
    let removed = send(
        &app,
        Method::DELETE,
        &format!("/api/watchlist/{STICKER}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(removed.status, StatusCode::OK);
    assert_eq!(removed.json["items"], json!([]));
    let unknown = post(&app, "/api/watchlist", &cookie, json!({ "sku": "nope" })).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "sku_not_found");
}

#[tokio::test]
async fn discount_sorts_exclude_over_steam_rows() {
    let (app, _state) = test_app(11).await;
    let all = get(&app, "/api/vault/items?sort=name&per_page=1").await;
    assert_eq!(all.status, StatusCode::OK);
    let all_total = all.json["total"].as_u64().expect("total");
    for sort in ["discount", "below_steam"] {
        let response = get(&app, &format!("/api/vault/items?sort={sort}&per_page=100")).await;
        assert_eq!(response.status, StatusCode::OK, "sort={sort}");
        let items = response.json["items"].as_array().expect("items");
        assert!(!items.is_empty(), "sort={sort} must keep discounted rows");
        let discounts: Vec<i64> = items
            .iter()
            .map(|item| {
                item["discount_vs_reference_bps"]
                    .as_i64()
                    .expect("discount")
            })
            .collect();
        assert!(
            discounts.iter().all(|discount| *discount > 0),
            "sort={sort} must exclude over-Steam rows: {discounts:?}"
        );
        assert!(
            discounts.windows(2).all(|pair| pair[0] >= pair[1]),
            "sort={sort} must be ordered by discount desc"
        );
        assert!(
            response.json["total"].as_u64().unwrap_or(u64::MAX) < all_total,
            "sort={sort} must filter the over-Steam remainder out of total"
        );
    }
}
