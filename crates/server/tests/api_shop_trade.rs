//! Phase D1 HTTP tests for the Vault Shop catalog, read-only preview and
//! idempotent atomic execute endpoints.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use engine::exchange::{
    PartnerItemSide, PartnerModel, ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest,
    partner_line_value_cents,
};
use engine::vault::HOUSE_RETAIL_ACTOR;
use serde_json::{Value, json};
use server::state::AppState;

const STICKER: &str = "sticker-34_stack";
const HIGH_STICKER: &str = "sticker-103_stack";
const KEY: &str = "key-1385_stack";
const CHEAP: &str = "skin-24736fc09703_fn_normal";

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

async fn post(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
    key: Option<&str>,
    body: Value,
) -> TestResponse {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(cookie) = cookie {
        headers.push(("Cookie", cookie));
    }
    if let Some(key) = key {
        headers.push(("X-Idempotency-Key", key));
    }
    send_json(app, Method::POST, uri, &headers, Some(body)).await
}

fn reset_promos(world: &mut engine::world::World) {
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.promo_campaigns.clear();
    world.vault.next_promo_serial = 1;
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
}

async fn fund_and_mint(state: &AppState, profile: &str, vault_cents: i64, market_cents: i64) {
    let mut world = state.world.lock().await;
    {
        let p = world.profile_mut(profile).expect("profile");
        p.balances.vault_cents = vault_cents;
        p.balances.market_cents = market_cents;
    }
    reset_promos(&mut world);
    let meta = world.catalog.sku(HIGH_STICKER).expect("meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            HIGH_STICKER,
            200,
            price.saturating_mul(200),
            "vault_initial",
            None,
            None,
        )
        .expect("house stack");
    world.vault_adjust_stock(HIGH_STICKER, 200);
    world
        .mint_stack(profile, STICKER, 10, 100, "test", None, None)
        .expect("player stack");
}

fn request_json(give_sku: &str, give_qty: u64, receive_sku: &str, receive_qty: u64) -> Value {
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: give_sku.to_string(),
            qty: give_qty,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(receive_sku.to_string()),
            qty: Some(receive_qty),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    serde_json::to_value(request).expect("request json")
}

#[tokio::test]
async fn shop_catalog_public_query_promo_exclusions_and_cache() {
    let (app, state) = test_app(301).await;
    let (expected_total, expected_tradable_vec) = {
        let world = state.world.lock().await;
        let mut count = 0usize;
        let mut skus = Vec::new();
        for sku in &state.catalog.skus {
            if world.is_sku_tradable(&sku.id) && world.is_sku_retail_sellable(&sku.id) {
                count += 1;
                skus.push(sku.id.clone());
            }
        }
        (count, skus)
    };
    let list = get(&app, "/api/exchange/shop/items?per_page=5", None).await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.json);
    assert_eq!(list.json["total"], expected_total);
    assert_eq!(list.json["page"], 1);
    assert_eq!(list.json["per_page"], 5);
    assert_eq!(list.json["total_pages"], expected_total.div_ceil(5));
    let items = list.json["items"].as_array().expect("items");
    assert_eq!(items.len(), 5);
    for item in items {
        let sku = item["sku"].as_str().expect("sku");
        assert!(expected_tradable_vec.iter().any(|id| id == sku));
        assert!(item["tradable"].as_bool().unwrap_or(false));
        assert!(!sku.starts_with("key-"));
        assert!(item["sale_cents"].as_i64().unwrap_or(0) > 0);
        assert!(item["normal_sale_cents"].as_i64().unwrap_or(0) > 0);
        assert!(item["reference_price_cents"].as_i64().unwrap_or(0) > 0);
        assert!(item["fvm_cents"].as_i64().unwrap_or(0) > 0);
        assert!(item["image"].as_str().is_some());
        assert!(item["name"].as_str().is_some());
        assert!(item["category"].as_str().is_some());
        assert!(item["rarity"].as_str().is_some());
        assert!(item["in_stock"].is_boolean());
        assert!(item["effective_available_units"].is_u64());
        assert!(item["promo"].is_null() || item["promo"].is_object());
        assert!(item.get("cost_basis_cents").is_none());
    }
    // Non-tradable keys, collectibles and souvenir-only stickers never appear.
    let keys = get(
        &app,
        "/api/exchange/shop/items?search=key-1385_stack&per_page=10",
        None,
    )
    .await;
    assert_eq!(keys.status, StatusCode::OK);
    assert_eq!(keys.json["total"], 0);
    assert_eq!(keys.json["items"], json!([]));
    let all = get(&app, "/api/exchange/shop/items?per_page=60&page=1", None).await;
    assert!(
        all.json["facets"]["categories"]
            .as_array()
            .expect("categories")
            .iter()
            .all(|row| row["id"] != "keys")
    );
    let category = get(
        &app,
        "/api/exchange/shop/items?category=stickers&in_stock=true&per_page=60",
        None,
    )
    .await;
    assert_eq!(category.status, StatusCode::OK);
    assert!(
        category.json["items"]
            .as_array()
            .expect("category items")
            .iter()
            .all(|item| item["category"] == "stickers" && item["in_stock"] == true)
    );
    let sorted = get(
        &app,
        "/api/exchange/shop/items?sort=price_asc&per_page=60",
        None,
    )
    .await;
    assert_eq!(sorted.status, StatusCode::OK);
    let prices: Vec<i64> = sorted.json["items"]
        .as_array()
        .expect("sorted")
        .iter()
        .filter_map(|item| item["sale_cents"].as_i64())
        .collect();
    assert!(prices.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(
        get(&app, "/api/exchange/shop/items?sort=nope", None)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    let bad_sort = get(&app, "/api/exchange/shop/items?sort=nope", None).await;
    assert_eq!(bad_sort.json["error"]["code"], "invalid_sort");
    let bad_page = get(&app, "/api/exchange/shop/items?per_page=abc", None).await;
    assert_eq!(bad_page.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_page.json["error"]["code"], "invalid_request");
    let bad_category = get(&app, "/api/exchange/shop/items?category=nope", None).await;
    assert_eq!(bad_category.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_category.json["error"]["code"], "invalid_request");
    // Active promo reports effective units capped by stock/remaining.
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world
            .create_vault_promo(HIGH_STICKER, "scheduled", 5_000, 3, now, now + 3_600_000)
            .expect("promo");
    }
    let promo = get(
        &app,
        &format!("/api/exchange/shop/items?search={HIGH_STICKER}&per_page=10"),
        None,
    )
    .await;
    assert_eq!(promo.status, StatusCode::OK);
    assert_eq!(promo.json["total"], 1);
    let item = &promo.json["items"][0];
    assert_eq!(item["sku"], HIGH_STICKER);
    assert_eq!(item["promo_discount_bps"], 5_000);
    assert_eq!(item["promo_remaining_qty"], 3);
    assert_eq!(item["promo_qty_limit"], 3);
    assert_eq!(item["promo_available_units"], 3);
    assert_eq!(item["effective_available_units"], 3);
    assert!(item["sale_cents"].as_i64().unwrap() < item["normal_sale_cents"].as_i64().unwrap());
    assert!(item["promo_ends_in_ms"].as_i64().unwrap_or(0) > 0);
    // Conditional GET / ETag and optional-session cache headers.
    let etag = promo
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("etag")
        .to_string();
    let uri = format!("/api/exchange/shop/items?search={HIGH_STICKER}&per_page=10");
    let cached = send_json(&app, Method::GET, &uri, &[("If-None-Match", &etag)], None).await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    let alice = create_profile(&app, "Viewer", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let viewer_response = get(&app, &uri, Some(&cookie)).await;
    assert_eq!(viewer_response.status, StatusCode::OK);
    assert!(
        viewer_response
            .headers
            .get("vary")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains("Cookie"))
    );
}

#[tokio::test]
async fn shop_preview_auth_validation_read_only_and_warnings() {
    let (app, state) = test_app(302).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    fund_and_mint(&state, &alice, 100_000, 55_555).await;

    // Auth: preview/execute require session cookie.
    let unauthorized = post(
        &app,
        "/api/exchange/shop/preview",
        None,
        None,
        request_json(STICKER, 1, HIGH_STICKER, 5),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unauthorized.json["error"]["code"], "unauthorized");

    let expected_give_value = {
        let world = state.world.lock().await;
        partner_line_value_cents(
            &world,
            PartnerModel::TradeDesk,
            STICKER,
            None,
            1,
            PartnerItemSide::PartnerReceives,
        )
    };
    let valid = request_json(STICKER, 1, HIGH_STICKER, 5);
    let before_revision;
    let before_entries;
    {
        let world = state.world.lock().await;
        before_revision = world.revision;
        before_entries = world.idempotency.entries.len();
    }
    let preview = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        Some("preview-key-should-not-cache"),
        valid.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["revision"], before_revision);
    assert!(preview.json["valid"].as_bool().unwrap_or(false));
    assert!(preview.json["can_execute"].as_bool().unwrap_or(false));
    assert!(
        preview.json["give_lines"]
            .as_array()
            .is_some_and(|l| l.len() == 1)
    );
    assert!(
        preview.json["receive_lines"]
            .as_array()
            .is_some_and(|l| l.len() == 1)
    );
    assert_eq!(
        preview.json["give_value_cents"].as_i64(),
        Some(expected_give_value)
    );
    assert!(preview.json["receive_value_cents"].as_i64().unwrap_or(0) > 0);
    assert_eq!(
        preview.json["required_topup_cents"].as_i64(),
        Some(
            (preview.json["receive_value_cents"].as_i64().unwrap()
                - preview.json["give_value_cents"].as_i64().unwrap())
            .max(0)
        )
    );
    assert!(preview.json["wallet_vault_cents"].is_i64());
    assert!(preview.json["vault_balance_after_cents"].is_i64());
    assert_eq!(
        preview.json["revision"].as_u64(),
        Some(before_revision),
        "preview never bumps revision"
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, before_revision);
        assert_eq!(world.idempotency.entries.len(), before_entries);
        assert_eq!(
            world.profile(&alice).expect("profile").balances.vault_cents,
            100_000
        );
        assert_eq!(
            world
                .profile(&alice)
                .expect("profile")
                .balances
                .market_cents,
            55_555
        );
    }
    // Unknown wire fields and malformed bodies use 422 invalid_request.
    let unknown = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        json!({ "bogus": true }),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown.json["error"]["code"], "invalid_request");
    // Empty sides / duplicates are typed 400 invalid_qty.
    let empty = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        json!({ "give_instances": [], "give_stacks": [], "receive_items": [] }),
    )
    .await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty.json["error"]["code"], "invalid_qty");
    let duplicate = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        json!({
            "give_stacks": [
                { "sku": STICKER, "qty": 1 },
                { "sku": STICKER, "qty": 1 }
            ],
            "receive_items": [{ "sku": HIGH_STICKER, "qty": 1 }]
        }),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);
    assert_eq!(duplicate.json["error"]["code"], "invalid_qty");
    // Non-tradable both sides -> 409 item_not_tradable with sku extra.
    let key_receive = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        request_json(STICKER, 1, KEY, 1),
    )
    .await;
    assert_eq!(key_receive.status, StatusCode::CONFLICT);
    assert_eq!(key_receive.json["error"]["code"], "item_not_tradable");
    assert_eq!(key_receive.json["error"]["sku"], KEY);
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, KEY, 1, 100, "test", None, None)
            .expect("key");
    }
    let key_give = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        request_json(KEY, 1, HIGH_STICKER, 1),
    )
    .await;
    assert_eq!(key_give.status, StatusCode::CONFLICT);
    assert_eq!(key_give.json["error"]["code"], "item_not_tradable");
    assert_eq!(key_give.json["error"]["sku"], KEY);
    // Give > receive warns, disables execution and has no payout.
    let cheap_receive = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        request_json(HIGH_STICKER, 10, STICKER, 1),
    )
    .await;
    assert_eq!(cheap_receive.status, StatusCode::BAD_REQUEST); // no HIGH_STICKER owned by player
    assert_eq!(cheap_receive.json["error"]["code"], "insufficient_items");
    // Give a high-value stack (sticker-34 is cheaper) and use only 1 receive
    // unit so give > receive.
    let excess = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        request_json(STICKER, 10, STICKER, 1),
    )
    .await;
    assert_eq!(excess.status, StatusCode::OK, "{:?}", excess.json);
    assert_eq!(excess.json["give_exceeds_receive"], true);
    assert_eq!(excess.json["can_execute"], false);
    assert!(excess.json["excess_give_value_cents"].as_i64().unwrap_or(0) > 0);
    assert!(
        excess.json["issues"]
            .as_array()
            .expect("issues")
            .iter()
            .any(|issue| issue["code"] == "insufficient_shop_value")
    );
    // Insufficient Vault Balance preview warns without touching Market Balance.
    fund_and_mint(&state, &alice, 1, 99_999_999).await;
    let insufficient = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        valid,
    )
    .await;
    assert_eq!(insufficient.status, StatusCode::OK);
    assert_eq!(insufficient.json["sufficient_balance"], false);
    assert_eq!(insufficient.json["can_execute"], false);
    assert!(insufficient.json["shortfall_cents"].as_i64().unwrap_or(0) > 0);
    assert!(
        insufficient.json["issues"]
            .as_array()
            .expect("issues")
            .iter()
            .any(|issue| issue["code"] == "insufficient_funds")
    );
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .profile(&alice)
                .expect("profile")
                .balances
                .market_cents,
            99_999_999
        );
        assert_eq!(
            world.profile(&alice).expect("profile").balances.vault_cents,
            1
        );
    }
}

#[tokio::test]
async fn shop_execute_idempotency_commit_replay_conflicts_and_errors() {
    let (app, state) = test_app(303).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    fund_and_mint(&state, &alice, 100_000, 77_777).await;
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world
            .create_vault_promo(HIGH_STICKER, "scheduled", 5_000, 20, now, now + 3_600_000)
            .expect("promo");
    }
    let body = request_json(STICKER, 2, HIGH_STICKER, 5);
    let body_struct: ShopTradeRequest = serde_json::from_value(body.clone()).expect("request");

    // Session auth and required idempotency key.
    let unauth = post(
        &app,
        "/api/exchange/shop/execute",
        None,
        Some("k"),
        body.clone(),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let missing_key = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        None,
        body.clone(),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");
    let bad_key = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("bad key"),
        body.clone(),
    )
    .await;
    assert_eq!(bad_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_key.json["error"]["code"], "invalid_request");

    // A valid preview establishes expected values and stays read-only.
    let preview = post(
        &app,
        "/api/exchange/shop/preview",
        Some(&cookie),
        None,
        body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert!(preview.json["can_execute"].as_bool().unwrap_or(false));
    let world_before = state.world.lock().await.clone();

    // Execute commits atomically with a fresh idempotency key.
    let executed = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-1"),
        body.clone(),
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json);
    assert!(executed.json["revision"].as_u64().unwrap_or(0) > world_before.revision);
    assert_eq!(
        executed.json["give_value_cents"],
        preview.json["give_value_cents"]
    );
    assert_eq!(
        executed.json["receive_value_cents"],
        preview.json["receive_value_cents"]
    );
    assert_eq!(
        executed.json["required_topup_cents"],
        preview.json["required_topup_cents"]
    );
    assert_eq!(
        executed.json["promo_savings_cents"],
        preview.json["promo_savings_cents"]
    );
    assert_eq!(
        executed.json["purchased_stacks"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        executed.json["removed_stacks"].as_array().map(Vec::len),
        Some(1)
    );
    assert!(
        executed.json["required_topup_cents"].as_i64().unwrap_or(0) > 0,
        "fixture trade should require a top-up"
    );
    assert_eq!(executed.json["balance_before_cents"], 100_000);
    assert_eq!(
        executed.json["balance_after_cents"].as_i64(),
        Some(100_000 - executed.json["required_topup_cents"].as_i64().unwrap())
    );
    assert!(executed.json["ledger_entry_id"].as_u64().unwrap_or(0) > 0);
    assert!(executed.json["lock_until_ms"].as_i64().unwrap_or(0) > 0);
    assert!(
        !executed.json["tape_entry_ids"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(executed.json["receive_lines"][0]["promo_id"].is_string());
    assert!(executed.json.get("cost_basis_cents").is_none());
    let revision_after = executed.json["revision"].as_u64().unwrap();
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, revision_after);
        assert_eq!(
            world.profile(&alice).expect("profile").balances.vault_cents,
            executed.json["balance_after_cents"].as_i64().unwrap()
        );
        assert_eq!(
            world
                .profile(&alice)
                .expect("profile")
                .balances
                .market_cents,
            77_777
        );
        let promo = world
            .vault
            .promos
            .iter()
            .find(|promo| promo.sku == HIGH_STICKER)
            .expect("promo");
        assert_eq!(promo.qty_sold, 5);
        let stack_id = executed.json["purchased_stacks"][0]["stack_id"]
            .as_str()
            .expect("stack id");
        let stack = world
            .inventory
            .stacks
            .get(stack_id)
            .expect("received stack");
        assert_eq!(stack.owner_id, alice);
        assert_eq!(stack.qty, 5);
        assert_eq!(
            stack.cost_basis_total_cents,
            executed.json["purchased_stacks"][0]["total_cents"]
                .as_i64()
                .unwrap()
        );
        assert!(stack.promo_purchase);
        assert!(stack.unlock_at_ms.is_some());
        assert_eq!(
            world.ledger.last().map(|entry| entry.kind),
            Some(engine::ledger::LedgerKind::VaultPurchase)
        );
    }
    let state_after_execute = state.world.lock().await.clone();

    // Same key + same body replays original response byte-for-byte, no mutation.
    let replay = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-1"),
        body.clone(),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, executed.json);
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, state_after_execute.revision);
        assert_eq!(world.ledger.len(), state_after_execute.ledger.len());
        assert_eq!(
            world.idempotency.entries.len(),
            state_after_execute.idempotency.entries.len()
        );
    }
    // Same key with a different body -> 409 idempotency_key_reused.
    let mut different = body_struct.clone();
    different.receive_items[0].qty = Some(4);
    let reuse = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-1"),
        serde_json::to_value(&different).unwrap(),
    )
    .await;
    assert_eq!(reuse.status, StatusCode::CONFLICT);
    assert_eq!(reuse.json["error"]["code"], "idempotency_key_reused");
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, state_after_execute.revision);
    }
    // A fresh key with stale expected totals returns typed shop_trade_conflict.
    let mut stale = body_struct.clone();
    stale.receive_items[0].expected_unit_price_cents = Some(1);
    stale.expected_receive_value_cents = Some(1);
    let stale_response = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-2"),
        serde_json::to_value(&stale).unwrap(),
    )
    .await;
    assert_eq!(stale_response.status, StatusCode::CONFLICT);
    assert_eq!(stale_response.json["error"]["code"], "shop_trade_conflict");
    assert!(stale_response.json["error"]["changed_lines"].is_array());
    assert!(stale_response.json["error"]["new_total_cents"].is_i64());
    assert!(stale_response.json["error"]["give_value_cents"].is_i64());
    assert!(stale_response.json["error"]["required_topup_cents"].is_i64());
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, state_after_execute.revision);
    }
    // Fresh key with give > receive -> 409 insufficient_shop_value, no payout.
    let excess_body = json!({
        "give_stacks": [{ "sku": STICKER, "qty": 8 }],
        "receive_items": [{ "sku": STICKER, "qty": 1 }]
    });
    let excess = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-3"),
        excess_body,
    )
    .await;
    assert_eq!(excess.status, StatusCode::CONFLICT);
    assert_eq!(excess.json["error"]["code"], "insufficient_shop_value");
    assert!(excess.json["error"]["give_value_cents"].is_i64());
    assert!(excess.json["error"]["receive_value_cents"].is_i64());
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, state_after_execute.revision);
        assert_eq!(
            world.profile(&alice).expect("profile").balances.vault_cents,
            state_after_execute
                .profile(&alice)
                .expect("profile")
                .balances
                .vault_cents
        );
    }
    // Insufficient Vault Balance -> 400 insufficient_funds, never Market spend.
    {
        let mut world = state.world.lock().await;
        world
            .profile_mut(&alice)
            .expect("profile")
            .balances
            .vault_cents = 0;
    }
    let insufficient = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-4"),
        body.clone(),
    )
    .await;
    assert_eq!(insufficient.status, StatusCode::BAD_REQUEST);
    assert_eq!(insufficient.json["error"]["code"], "insufficient_funds");
    assert!(insufficient.json["error"]["required_cents"].is_i64());
    assert_eq!(insufficient.json["error"]["available_cents"], 0);
    // Non-tradable receive / locked give validation errors via execute.
    let key_receive = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-5"),
        request_json(STICKER, 1, KEY, 1),
    )
    .await;
    assert_eq!(key_receive.status, StatusCode::CONFLICT);
    assert_eq!(key_receive.json["error"]["code"], "item_not_tradable");
    assert_eq!(key_receive.json["error"]["sku"], KEY);
    let locked_instance = {
        let mut world = state.world.lock().await;
        let unlock = world.world_time_ms + 60_000;
        world
            .mint_instance(
                &alice,
                CHEAP,
                100_000,
                Some("fn".to_string()),
                Some("normal".to_string()),
                100,
                "test",
                Some(unlock),
                Some(domain::enums::LockKind::Purchase),
            )
            .expect("locked instance")
    };
    let locked = post(
        &app,
        "/api/exchange/shop/execute",
        Some(&cookie),
        Some("shop-key-6"),
        json!({
            "give_instances": [locked_instance],
            "give_stacks": [{ "sku": STICKER, "qty": 1 }],
            "receive_items": [{ "sku": HIGH_STICKER, "qty": 1 }]
        }),
    )
    .await;
    assert_eq!(locked.status, StatusCode::BAD_REQUEST);
    assert_eq!(locked.json["error"]["code"], "item_locked");
    assert_eq!(locked.json["error"]["item_id"], locked_instance);
    assert!(locked.json["error"]["unlock_at_ms"].is_i64());
}

fn facet_sum(facets: &Value, dimension: &str) -> u64 {
    facets[dimension]
        .as_array()
        .unwrap_or_else(|| panic!("missing facet dimension {dimension}"))
        .iter()
        .map(|facet| facet["count"].as_u64().expect("facet count"))
        .fold(0u64, u64::saturating_add)
}

#[tokio::test]
async fn shop_catalog_filters_wear_edition_collection_rarity_discount_and_facet_counts() {
    let (app, state) = test_app(306).await;
    {
        let mut world = state.world.lock().await;
        reset_promos(&mut world);
        let now = world.world_time_ms;
        world
            .create_vault_promo(HIGH_STICKER, "scheduled", 5_000, 20, now, now + 3_600_000)
            .expect("promo");
    }
    let all = get(&app, "/api/exchange/shop/items?per_page=1&page=1", None).await;
    assert_eq!(all.status, StatusCode::OK, "{:?}", all.json);
    let total = all.json["total"].as_u64().expect("total");
    assert!(total > 0);
    let facets = &all.json["facets"];
    assert_eq!(facet_sum(facets, "categories"), total);
    assert_eq!(facet_sum(facets, "rarities"), total);
    assert!(facet_sum(facets, "wears") > 0);
    assert!(facet_sum(facets, "wears") <= total);
    assert!(facet_sum(facets, "editions") > 0);
    assert!(facet_sum(facets, "editions") <= total);
    assert!(facet_sum(facets, "collections") > 0);
    assert!(facet_sum(facets, "collections") <= total);
    assert!(
        facets["categories"]
            .as_array()
            .expect("categories")
            .iter()
            .all(|row| row["id"] != "keys")
    );

    for (dimension, param, field) in [
        ("rarities", "rarity", "rarity"),
        ("wears", "wear", "wear"),
        ("editions", "edition", "edition"),
        ("collections", "collection", "collection"),
    ] {
        let facet = facets[dimension]
            .as_array()
            .unwrap_or_else(|| panic!("missing {dimension}"))
            .iter()
            .find(|row| row["count"].as_u64().unwrap_or(0) > 0)
            .unwrap_or_else(|| panic!("no non-empty {dimension} facet"));
        let id = facet["id"].as_str().expect("facet id");
        let count = facet["count"].as_u64().expect("facet count");
        let uri = format!("/api/exchange/shop/items?{param}={id}&per_page=60&page=1");
        let filtered = get(&app, &uri, None).await;
        assert_eq!(
            filtered.status,
            StatusCode::OK,
            "{dimension} {id}: {:?}",
            filtered.json
        );
        assert_eq!(
            filtered.json["total"].as_u64(),
            Some(count),
            "{dimension} {id} total must match facet count"
        );
        assert_eq!(
            filtered.json["total_pages"].as_u64(),
            Some(count.div_ceil(60)),
            "{dimension} {id} total_pages"
        );
        let items = filtered.json["items"].as_array().expect("filtered items");
        assert!(!items.is_empty());
        for item in items {
            assert_eq!(
                item[field].as_str(),
                Some(id),
                "{dimension} filter leaked row {item}"
            );
        }
        // Facets stay global over all tradable retail SKUs regardless of filters.
        assert_eq!(filtered.json["facets"], *facets);
    }

    for params in [
        "wear=exterior",
        "edition=limited",
        "min_discount_bps=-1",
        "min_price_cents=-1",
        "min_price_cents=1000&max_price_cents=100",
        "collection=not-a-real-collection",
    ] {
        let uri = format!("/api/exchange/shop/items?{params}");
        let response = get(&app, &uri, None).await;
        if params.starts_with("collection=") {
            // Unknown collections simply match zero rows.
            assert_eq!(response.status, StatusCode::OK, "{params}");
            assert_eq!(response.json["total"], 0, "{params}");
        } else {
            assert_eq!(
                response.status,
                StatusCode::BAD_REQUEST,
                "{params}: {:?}",
                response.json
            );
            assert_eq!(
                response.json["error"]["code"], "invalid_request",
                "{params}"
            );
        }
    }

    // min_discount_bps filters exactly by the discount-sorted top row and
    // excludes everything above the maximum discount.
    let top = get(
        &app,
        "/api/exchange/shop/items?sort=discount_desc&per_page=1&page=1",
        None,
    )
    .await;
    assert_eq!(top.status, StatusCode::OK, "{:?}", top.json);
    let top_item = &top.json["items"][0];
    let top_discount = top_item["discount_vs_reference_bps"]
        .as_i64()
        .expect("top discount");
    assert!(
        top_discount >= 0,
        "promo must produce a non-negative top discount"
    );
    let threshold = u64::try_from(top_discount).expect("threshold");
    let filtered = get(
        &app,
        &format!("/api/exchange/shop/items?min_discount_bps={threshold}&per_page=60&page=1"),
        None,
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK, "{:?}", filtered.json);
    let filtered_total = filtered.json["total"].as_u64().expect("filtered total");
    assert!(filtered_total >= 1);
    assert!(filtered_total <= total);
    let filtered_items = filtered.json["items"].as_array().expect("filtered items");
    assert!(!filtered_items.is_empty());
    for item in filtered_items {
        let reference = item["reference_price_cents"].as_i64().expect("reference");
        let sale = item["sale_cents"].as_i64().expect("sale");
        let discount = engine::valuation::mul_div_sat(
            reference.saturating_sub(sale).max(0),
            10_000,
            reference.max(1),
        );
        assert!(
            discount >= top_discount,
            "row {} discount {discount} below threshold {top_discount}",
            item["sku"]
        );
    }
    let above = get(
        &app,
        &format!(
            "/api/exchange/shop/items?min_discount_bps={}&per_page=60&page=1",
            threshold + 1
        ),
        None,
    )
    .await;
    assert_eq!(above.status, StatusCode::OK, "{:?}", above.json);
    assert_eq!(above.json["total"], 0);
    assert_eq!(above.json["items"], json!([]));
}
