//! Market route integration tests: public reads, preview→execute→book→cancel,
//! auth errors, advanced orders, tape/candles and structured envelopes.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app, test_app_full};
use serde_json::{Value, json};
use server::state::AppState;

const STACK: &str = "sticker-34_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";
const OVER_STACK: &str = "sticker-49_stack";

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

async fn fixture(seed: u64, stack_qty: u64) -> (Router, AppState, String, String) {
    let (app, state) = test_app(seed).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, STACK, stack_qty, 0, "test", None, None)
            .expect("mint");
    }
    (app, state, alice, bob)
}

async fn post_json(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    request(app, Method::POST, uri, Some(cookie), Some(body)).await
}

#[tokio::test]
async fn market_summaries_expose_equipment_sticker_slots() {
    let (app, _state) = test_app_full(7).await;
    let equipment = get(&app, "/api/market/items?category=equipment&per_page=10").await;
    assert_eq!(equipment.status, StatusCode::OK);
    let items = equipment.json["items"].as_array().expect("items");
    assert!(!items.is_empty(), "full catalog has equipment skins");
    assert!(items.iter().all(|item| {
        item["category"] == "equipment"
            && item["sticker_slots"] == 5
            && item["sticker_slots_free"].is_u64()
    }));
    let zeus = get(&app, "/api/market/items/skin-9446ef74272b_fn_normal").await;
    assert_eq!(zeus.status, StatusCode::OK);
    assert_eq!(zeus.json["category"], "equipment");
    assert_eq!(zeus.json["sticker_slots"], 5);
    assert!(zeus.json["sticker_slots_free"].is_u64());
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn public_market_catalog_reads_filters_and_errors() {
    let (app, _state) = test_app(7).await;
    let items = get(&app, "/api/market/items").await;
    assert_eq!(items.status, StatusCode::OK);
    assert_eq!(items.json["total"], 4081);
    assert_eq!(items.json["page"], 1);
    assert_eq!(items.json["per_page"], 24);
    assert_eq!(items.json["total_pages"], 171);
    assert_eq!(items.json["items"].as_array().map(Vec::len), Some(24));
    let first = &items.json["items"][0];
    assert!(first["sku"].is_string());
    assert!(first["reference_price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(first["fvm_cents"].as_i64().unwrap_or(0) > 0);
    assert!(first["sparkline"].is_array());
    assert!(first["demand"]["score_bps"].as_i64().is_some());
    assert!(first["demand"]["label"].is_string());
    assert!(first["provenance_eligible"].is_boolean());
    assert!(first["rarity_color"].is_string());
    assert!(first["preview_stickers"].is_array());
    assert!(first["sticker_slots"].is_u64());
    assert!(first["sticker_slots_free"].is_u64());
    assert!(first["preview_float_micro"].is_null() || first["preview_float_micro"].is_i64());
    assert!(first["preview_wear"].is_null() || first["preview_wear"].is_string());
    assert!(first["preview_edition"].is_null() || first["preview_edition"].is_string());
    assert_eq!(first["delivery_lock_ms"], 1_800_000);
    assert_eq!(first["promo_purchase"], false);

    let listed = get(&app, "/api/market/items?only_listed=true&per_page=100").await;
    assert_eq!(listed.status, StatusCode::OK);
    assert!(
        listed.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["best_ask_cents"].is_i64())
    );
    let below_steam = get(&app, "/api/market/items?sort=below_steam&per_page=5").await;
    assert_eq!(below_steam.status, StatusCode::OK);
    assert!(
        below_steam.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["discount_vs_reference_bps"]
                .as_i64()
                .is_some_and(|discount| discount > 0)),
        "below_steam sort only returns positive-discount rows"
    );
    let ratio = get(&app, "/api/market/items?sort=price_to_steam_asc&per_page=5").await;
    assert_eq!(ratio.status, StatusCode::OK);
    assert_eq!(ratio.json["items"].as_array().map(Vec::len), Some(5));

    let filtered = get(
        &app,
        "/api/market/items?search=banana&category=stickers&sort=price_asc&per_page=5",
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK);
    assert!(filtered.json["total"].as_u64().unwrap_or(0) >= 1);
    assert!(
        filtered.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["category"] == "stickers")
    );
    let stack = filtered.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["sku"] == STACK)
        .expect("sticker sku present");
    assert_eq!(stack["category_name"], "Stickers");
    assert_eq!(stack["stackable"], true);
    assert!(stack["image"].as_str().is_some_and(|s| s.ends_with("webp")));

    let detail = get(&app, &format!("/api/market/items/{UNIQUE}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["sku"], UNIQUE);
    assert_eq!(detail.json["sticker_slots"], 5);
    assert!(detail.json["sticker_slots_free"].is_u64());
    assert_eq!(detail.json["base_name"], "AK-47 | Black Laminate");
    assert!(detail.json["description"].is_string());
    assert!(
        detail.json["variants"]
            .as_array()
            .is_some_and(|v| v.len() > 1)
    );
    assert!(
        detail.json["stats"]["reference_price_cents"]
            .as_i64()
            .unwrap_or(0)
            > 0
    );
    assert!(detail.json["recent_trades"].is_array());

    let book = get(&app, &format!("/api/market/items/{UNIQUE}/book")).await;
    assert_eq!(book.status, StatusCode::OK);
    assert_eq!(book.json["sku"], UNIQUE);
    assert_eq!(book.json["bids"], json!([]));
    assert_eq!(book.json["asks"], json!([]));
    assert!(
        book.json["own_orders"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    assert!(book.json["reference_price_cents"].as_i64().unwrap_or(0) > 0);

    let candles = get(
        &app,
        &format!("/api/market/items/{UNIQUE}/candles?interval=1h"),
    )
    .await;
    assert_eq!(candles.status, StatusCode::OK);
    assert_eq!(candles.json["interval"], "1h");
    assert_eq!(candles.json["items"], json!([]));
    let trades = get(&app, &format!("/api/market/items/{UNIQUE}/trades")).await;
    assert_eq!(trades.status, StatusCode::OK);
    assert_eq!(trades.json["items"], json!([]));
    let tape = get(&app, "/api/tape").await;
    assert_eq!(tape.status, StatusCode::OK);
    assert_eq!(tape.json["items"], json!([]));
    assert_eq!(tape.json["total"], 0);

    assert_public_read_errors(&app).await;
}

async fn assert_public_read_errors(app: &Router) {
    let missing = get(app, "/api/market/items/not-a-sku").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "sku_not_found");
    let missing_book = get(app, "/api/market/items/not-a-sku/book").await;
    assert_eq!(missing_book.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_book.json["error"]["code"], "sku_not_found");
    let bad_sort = get(app, "/api/market/items?sort=nope").await;
    assert_eq!(bad_sort.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_sort.json["error"]["code"], "invalid_sort");
    let bad_interval = get(
        app,
        &format!("/api/market/items/{UNIQUE}/candles?interval=2m"),
    )
    .await;
    assert_eq!(bad_interval.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_interval.json["error"]["code"], "invalid_interval");
    let bad_venue = get(app, "/api/tape?venue=nope").await;
    assert_eq!(bad_venue.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_venue.json["error"]["code"], "invalid_venue");
}

#[tokio::test]
async fn order_auth_and_validation_errors_use_envelopes() {
    let (app, _state) = test_app(5).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let unauth_body =
        json!({ "kind": "limit", "side": "sell", "sku": STACK, "price_cents": 100, "qty": 1 });
    let unauth = request(
        &app,
        Method::POST,
        "/api/market/orders/preview",
        None,
        Some(unauth_body),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unauth.json["error"]["code"], "unauthorized");
    let unauth_orders = get(&app, "/api/market/orders").await;
    assert_eq!(unauth_orders.status, StatusCode::UNAUTHORIZED);
    let unauth_place = request(
        &app,
        Method::POST,
        "/api/market/orders",
        None,
        Some(json!({ "kind": "limit", "side": "buy", "sku": STACK, "price_cents": 100, "qty": 1 })),
    )
    .await;
    assert_eq!(unauth_place.status, StatusCode::UNAUTHORIZED);

    let (cookie, _) = select_profile(&app, &alice, false).await;
    let bad_qty = post_json(
        &app,
        "/api/market/orders/preview",
        &cookie,
        json!({ "kind": "limit", "side": "buy", "sku": STACK, "price_cents": 100, "qty": 0 }),
    )
    .await;
    assert_eq!(bad_qty.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_qty.json["error"]["code"], "invalid_qty");
    let bad_price = post_json(
        &app,
        "/api/market/orders/preview",
        &cookie,
        json!({ "kind": "limit", "side": "buy", "sku": STACK, "price_cents": 0, "qty": 1 }),
    )
    .await;
    assert_eq!(bad_price.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_price.json["error"]["code"], "invalid_price");
    let unknown = post_json(
        &app,
        "/api/market/orders/preview",
        &cookie,
        json!({ "kind": "market", "side": "buy", "sku": "missing", "qty": 1, "max_price_per_unit_cents": 100 }),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "sku_not_found");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn order_flow_preview_execute_book_tape_candles() {
    let (app, _state, alice, bob) = fixture(11, 10).await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let sell_body = json!({
        "kind": "limit", "side": "sell", "sku": STACK, "price_cents": 100, "qty": 2
    });
    let preview = post_json(
        &app,
        "/api/market/orders/preview",
        &alice_cookie,
        sell_body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["resting_qty"], 2);
    assert_eq!(preview.json["escrow_required_units"], 2);
    assert!(preview.json["revision"].as_u64().is_some());
    let placed = post_json(&app, "/api/market/orders", &alice_cookie, sell_body).await;
    assert_eq!(placed.status, StatusCode::OK);
    let sell_order_id = placed.json["order"]["id"].as_str().expect("id").to_string();
    assert_eq!(placed.json["order"]["status"], "open");
    assert_eq!(placed.json["order"]["remaining_qty"], 2);
    assert_eq!(placed.json["trades"], json!([]));

    let listed = get(
        &app,
        "/api/market/items?only_listed=true&has_ask=true&search=banana",
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json["total"], 1);
    assert_eq!(listed.json["items"][0]["sku"], STACK);
    assert_eq!(listed.json["items"][0]["best_ask_cents"], 100);
    assert!(listed.json["items"][0]["preview_stickers"].is_array());
    let below = get(
        &app,
        "/api/market/items?sort=below_steam&search=banana&per_page=5",
    )
    .await;
    assert_eq!(below.status, StatusCode::OK);
    assert!(
        below.json["items"].as_array().expect("items").is_empty(),
        "the over-Steam ask must be excluded from below_steam sort"
    );
    let ratio = get(
        &app,
        "/api/market/items?sort=price_to_steam_asc&search=banana&per_page=5",
    )
    .await;
    assert_eq!(ratio.status, StatusCode::OK);
    assert!(
        ratio.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["sku"] == STACK),
        "non-discount sorts still keep the over-Steam ask"
    );
    let book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(book.json["asks"][0]["price_cents"], 100);
    assert_eq!(book.json["asks"][0]["qty"], 2);
    assert_eq!(book.json["asks"][0]["own_qty"], 0);
    let own_book = request(
        &app,
        Method::GET,
        &format!("/api/market/items/{STACK}/book"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(own_book.json["asks"][0]["own_qty"], 2);
    assert_eq!(own_book.json["own_orders"][0]["id"], sell_order_id.as_str());
    let mine = request(
        &app,
        Method::GET,
        "/api/market/orders",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(mine.status, StatusCode::OK);
    assert_eq!(mine.json["items"][0]["id"], sell_order_id.as_str());
    assert_eq!(mine.json["ladders"], json!([]));

    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let buy_request = json!({ "kind": "market", "side": "buy", "sku": STACK, "qty": 1, "max_price_per_unit_cents": 100 });
    let buy_preview = post_json(
        &app,
        "/api/market/orders/preview",
        &bob_cookie,
        buy_request.clone(),
    )
    .await;
    assert_eq!(buy_preview.status, StatusCode::OK);
    assert_eq!(buy_preview.json["immediate_fill_qty"], 1);
    assert_eq!(buy_preview.json["immediate_gross_cents"], 100);
    assert_eq!(buy_preview.json["confirm_price_cents"], 100);
    assert_eq!(buy_preview.json["lock_ms"], 1_800_000);
    assert_eq!(buy_preview.json["escrow_required_cents"], 100);
    let buy = post_json(&app, "/api/market/orders", &bob_cookie, buy_request).await;
    assert_eq!(buy.status, StatusCode::OK);
    assert_eq!(buy.json["order"]["status"], "filled");
    assert_eq!(buy.json["trades"].as_array().map(Vec::len), Some(1));
    assert_eq!(buy.json["trades"][0]["unit_price_cents"], 100);
    assert_eq!(buy.json["trades"][0]["fee_cents"], 5);
    assert_eq!(buy.json["trades"][0]["big_print"], false);

    assert_trade_reads(&app, &alice, &bob).await;
}

async fn assert_trade_reads(app: &Router, alice: &str, bob: &str) {
    let book = get(app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(book.json["asks"][0]["qty"], 1);
    assert_eq!(book.json["asks"][0]["order_count"], 1);
    assert_eq!(book.json["last_price_cents"], 100);
    let trades = get(app, &format!("/api/market/items/{STACK}/trades")).await;
    assert_eq!(trades.json["total"], 1);
    assert_eq!(trades.json["items"][0]["buyer_id"], bob);
    assert_eq!(trades.json["items"][0]["seller_id"], alice);
    assert_eq!(trades.json["items"][0]["venue"], "market");
    let tape = get(app, &format!("/api/tape?actor={bob}")).await;
    assert_eq!(tape.json["total"], 1);
    let candles = get(
        app,
        &format!("/api/market/items/{STACK}/candles?interval=5m"),
    )
    .await;
    assert_eq!(candles.status, StatusCode::OK);
    assert_eq!(candles.json["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(candles.json["items"][0]["close_cents"], 100);
    assert_eq!(candles.json["items"][0]["volume_qty"], 1);
    let items = get(
        app,
        "/api/market/items?search=banana&category=stickers&per_page=10",
    )
    .await;
    let summary = items.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["sku"] == STACK)
        .expect("summary");
    assert_eq!(summary["last_price_cents"], 100);
    assert_eq!(summary["best_ask_cents"], 100);
    assert_eq!(summary["volume_24h_qty"], 1);
    assert_eq!(summary["sparkline"].as_array().map(Vec::len), Some(1));
    assert_eq!(summary["change_24h_bps"].as_i64(), Some(0));
}

#[tokio::test]
async fn order_locks_cancel_foreign_and_insufficient_funds() {
    let (app, _state, alice, bob) = fixture(17, 5).await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let ask = post_json(
        &app,
        "/api/market/orders",
        &alice_cookie,
        json!({ "kind": "limit", "side": "sell", "sku": STACK, "price_cents": 100, "qty": 1 }),
    )
    .await;
    let ask_id = ask.json["order"]["id"].as_str().expect("id").to_string();
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    post_json(
        &app,
        "/api/market/orders",
        &bob_cookie,
        json!({ "kind": "market", "side": "buy", "sku": STACK, "qty": 1, "max_price_per_unit_cents": 100 }),
    )
    .await;

    // Bob's Market purchase lock blocks Platform 2 only, so relisting on
    // Market (same platform) is allowed immediately.
    let relist = post_json(
        &app,
        "/api/market/orders",
        &bob_cookie,
        json!({ "kind": "limit", "side": "sell", "sku": STACK, "price_cents": 200, "qty": 1 }),
    )
    .await;
    assert_eq!(relist.status, StatusCode::OK);
    assert_eq!(relist.json["order"]["status"], "open");
    let relist_id = relist.json["order"]["id"]
        .as_str()
        .expect("relist id")
        .to_string();
    let cancel_relist = request(
        &app,
        Method::DELETE,
        &format!("/api/market/orders/{relist_id}"),
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(cancel_relist.status, StatusCode::OK);

    let bid = post_json(
        &app,
        "/api/market/orders",
        &bob_cookie,
        json!({ "kind": "limit", "side": "buy", "sku": STACK, "price_cents": 50, "qty": 2 }),
    )
    .await;
    assert_eq!(bid.status, StatusCode::OK);
    let bid_id = bid.json["order"]["id"]
        .as_str()
        .expect("bid id")
        .to_string();
    assert_eq!(bid.json["order"]["escrow_cash_cents"], 100);
    let book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(book.json["bids"][0]["price_cents"], 50);
    assert_eq!(book.json["bids"][0]["qty"], 2);
    let cancelled = request(
        &app,
        Method::DELETE,
        &format!("/api/market/orders/{bid_id}"),
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(cancelled.status, StatusCode::OK);
    assert_eq!(cancelled.json["order"]["status"], "cancelled");
    assert_eq!(cancelled.json["released_cents"], 100);
    let book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(book.json["bids"], json!([]));
    let cancel_again = request(
        &app,
        Method::DELETE,
        &format!("/api/market/orders/{bid_id}"),
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(cancel_again.status, StatusCode::CONFLICT);
    assert_eq!(cancel_again.json["error"]["code"], "order_not_open");
    let foreign = request(
        &app,
        Method::DELETE,
        &format!("/api/market/orders/{ask_id}"),
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign.json["error"]["code"], "order_not_found");

    let poor = post_json(
        &app,
        "/api/market/orders",
        &bob_cookie,
        json!({ "kind": "limit", "side": "buy", "sku": STACK, "price_cents": 500_000, "qty": 2 }),
    )
    .await;
    assert_eq!(poor.status, StatusCode::BAD_REQUEST);
    assert_eq!(poor.json["error"]["code"], "insufficient_funds");
    assert!(poor.json["error"]["required_cents"].as_i64().unwrap_or(0) > 0);
    assert!(poor.json["error"]["available_cents"].as_i64().unwrap_or(0) >= 0);
}

#[tokio::test]
async fn ladder_and_iceberg_routes_and_cancel_flows() {
    let (app, _state, alice, _bob) = fixture(13, 20).await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let ladder_body = json!({
        "side": "sell", "sku": STACK, "total_qty": 6,
        "start_price_cents": 1000, "end_price_cents": 1200,
        "steps": 3, "distribution": "equal"
    });
    let preview = post_json(
        &app,
        "/api/market/ladders/preview",
        &alice_cookie,
        ladder_body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["steps"], 3);
    assert_eq!(preview.json["children"].as_array().map(Vec::len), Some(3));
    assert_eq!(preview.json["children"][0]["price_cents"], 1000);
    assert_eq!(preview.json["total_escrow_required_units"], 6);
    let created = post_json(&app, "/api/market/ladders", &alice_cookie, ladder_body).await;
    assert_eq!(created.status, StatusCode::OK);
    assert_eq!(created.json["ladder"]["status"], "open");
    assert_eq!(created.json["orders"].as_array().map(Vec::len), Some(3));
    let ladder_id = created.json["ladder"]["id"]
        .as_str()
        .expect("ladder id")
        .to_string();
    let mine = request(
        &app,
        Method::GET,
        "/api/market/orders",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(mine.json["ladders"].as_array().map(Vec::len), Some(1));
    let cancelled = request(
        &app,
        Method::DELETE,
        &format!("/api/market/ladders/{ladder_id}"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(cancelled.status, StatusCode::OK);
    assert_eq!(cancelled.json["cancelled_orders"], 3);
    assert_eq!(cancelled.json["released_units"], 6);
    assert_eq!(cancelled.json["ladder"]["status"], "cancelled");
    let missing_ladder = request(
        &app,
        Method::DELETE,
        "/api/market/ladders/lad_missing",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(missing_ladder.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_ladder.json["error"]["code"], "ladder_not_found");

    let iceberg_body = json!({
        "kind": "iceberg", "side": "sell", "sku": STACK,
        "price_cents": 1500, "qty": 5, "tip_qty": 2
    });
    let iceberg = post_json(&app, "/api/market/orders", &alice_cookie, iceberg_body).await;
    assert_eq!(iceberg.status, StatusCode::OK);
    assert_eq!(iceberg.json["order"]["remaining_qty"], 2);
    assert_eq!(iceberg.json["iceberg"]["hidden_qty"], 3);
    assert_eq!(iceberg.json["order"]["escrow_units"], 2);
    let book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(book.json["asks"][0]["qty"], 2);
    let iceberg_order_id = iceberg.json["order"]["id"]
        .as_str()
        .expect("ice id")
        .to_string();
    let cancelled_ice = request(
        &app,
        Method::DELETE,
        &format!("/api/market/orders/{iceberg_order_id}"),
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(cancelled_ice.status, StatusCode::OK);
    assert_eq!(cancelled_ice.json["released_units"], 5);
    assert_eq!(cancelled_ice.json["iceberg"]["status"], "cancelled");
    let book = get(&app, &format!("/api/market/items/{STACK}/book")).await;
    assert_eq!(book.json["asks"], json!([]));
}

#[tokio::test]
async fn basket_routes_preview_execute_and_cancel_leg() {
    let (app, _state, _alice, bob) = fixture(19, 5).await;
    let (bob_cookie, _) = select_profile(&app, &bob, false).await;
    let basket_body = json!({
        "stop_on_failure": false,
        "legs": [
            { "kind": "limit", "side": "buy", "sku": STACK, "price_cents": 40, "qty": 1 },
            { "kind": "limit", "side": "buy", "sku": "missing", "price_cents": 10, "qty": 1 },
            { "kind": "limit", "side": "buy", "sku": STACK, "price_cents": 45, "qty": 1 }
        ]
    });
    let preview = post_json(
        &app,
        "/api/market/baskets/preview",
        &bob_cookie,
        basket_body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["legs"][0]["ok"], true);
    assert_eq!(preview.json["legs"][1]["ok"], false);
    assert_eq!(preview.json["legs"][1]["error"]["code"], "sku_not_found");
    assert_eq!(preview.json["legs"][2]["ok"], true);
    assert_eq!(preview.json["failure_count"], 1);
    let executed = post_json(
        &app,
        "/api/market/baskets/execute",
        &bob_cookie,
        basket_body,
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK);
    assert_eq!(executed.json["executed"], 2);
    assert_eq!(executed.json["failed"], 1);
    assert_eq!(executed.json["skipped"], 0);
    assert_eq!(executed.json["legs"][0]["status"], "executed");
    assert_eq!(executed.json["legs"][1]["status"], "failed");
    assert_eq!(executed.json["legs"][2]["status"], "executed");
    let order_id = executed.json["legs"][2]["order"]["id"]
        .as_str()
        .expect("order")
        .to_string();
    let cancel_basket = json!({
        "stop_on_failure": true,
        "legs": [{ "kind": "cancel_order", "order_id": order_id }]
    });
    let cancelled = post_json(
        &app,
        "/api/market/baskets/execute",
        &bob_cookie,
        cancel_basket,
    )
    .await;
    assert_eq!(cancelled.status, StatusCode::OK);
    assert_eq!(cancelled.json["executed"], 1);
    assert_eq!(cancelled.json["legs"][0]["released_cents"], 45);
    let bad_basket = post_json(
        &app,
        "/api/market/baskets/execute",
        &bob_cookie,
        json!({ "legs": [] }),
    )
    .await;
    assert_eq!(bad_basket.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_basket.json["error"]["code"], "invalid_basket");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn market_only_listed_previews_and_sort_orderings_with_seeded_asks() {
    let (app, state, alice, _bob) = fixture(23, 10).await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let unique_id = {
        let mut world = state.world.lock().await;
        world
            .mint_instance(
                &alice,
                UNIQUE,
                50_000,
                Some("fn".into()),
                Some("normal".into()),
                500,
                "test",
                None,
                None,
            )
            .expect("mint unique")
    };
    let (stack_ref, unique_ref, over_ref) = {
        let mut world = state.world.lock().await;
        let over_sku = OVER_STACK;
        world
            .mint_stack(&alice, over_sku, 1, 0, "test", None, None)
            .expect("mint over stack");
        let stack_ref = world
            .quote(STACK, None)
            .expect("stack quote")
            .reference_price_cents;
        let unique_ref = world
            .quote(UNIQUE, None)
            .expect("unique quote")
            .reference_price_cents;
        let over_ref = world
            .quote(over_sku, None)
            .expect("over quote")
            .reference_price_cents;
        (stack_ref, unique_ref, over_ref)
    };
    let stack_ask = (stack_ref * 85 / 100).max(1);
    let unique_ask = (unique_ref * 80 / 100).max(1);
    let over_ask = (over_ref * 120 / 100).max(over_ref + 1);
    let stack_order = post_json(
        &app,
        "/api/market/orders",
        &cookie,
        json!({
            "kind": "limit",
            "side": "sell",
            "sku": STACK,
            "price_cents": stack_ask,
            "qty": 1
        }),
    )
    .await;
    assert_eq!(stack_order.status, StatusCode::OK, "{:?}", stack_order.json);
    let unique_order = post_json(
        &app,
        "/api/market/orders",
        &cookie,
        json!({
            "kind": "limit",
            "side": "sell",
            "sku": UNIQUE,
            "price_cents": unique_ask,
            "qty": 1,
            "instance_ids": [unique_id]
        }),
    )
    .await;
    assert_eq!(
        unique_order.status,
        StatusCode::OK,
        "{:?}",
        unique_order.json
    );
    let over_order = post_json(
        &app,
        "/api/market/orders",
        &cookie,
        json!({
            "kind": "limit",
            "side": "sell",
            "sku": OVER_STACK,
            "price_cents": over_ask,
            "qty": 1,
        }),
    )
    .await;
    assert_eq!(
        over_order.status,
        StatusCode::OK,
        "over order {:?}",
        over_order.json
    );

    let listed = get(&app, "/api/market/items?only_listed=true&per_page=100").await;
    assert_eq!(listed.status, StatusCode::OK);
    let items = listed.json["items"].as_array().expect("items");
    assert!(items.len() >= 2, "seeded asks must yield listed rows");
    assert!(items.iter().all(|item| item["best_ask_cents"].is_i64()));
    let stack_row = items
        .iter()
        .find(|item| item["sku"] == STACK)
        .expect("stack listed");
    assert_eq!(stack_row["best_ask_cents"], stack_ask);
    assert!(stack_row["preview_float_micro"].is_null());
    let unique_row = items
        .iter()
        .find(|item| item["sku"] == UNIQUE)
        .expect("unique listed");
    assert_eq!(unique_row["best_ask_cents"], unique_ask);
    assert_eq!(unique_row["preview_float_micro"], 50_000);
    assert_eq!(unique_row["preview_wear"], "fn");
    assert_eq!(unique_row["preview_edition"], "normal");
    assert!(unique_row["preview_stickers"].is_array());
    let below = get(
        &app,
        "/api/market/items?only_listed=true&sort=below_steam&per_page=100",
    )
    .await;
    assert_eq!(below.status, StatusCode::OK);
    let below_rows = below.json["items"].as_array().expect("below rows");
    assert!(below_rows.len() >= 2);
    let discounts: Vec<i64> = below_rows
        .iter()
        .map(|item| {
            item["discount_vs_reference_bps"]
                .as_i64()
                .expect("discount")
        })
        .collect();
    assert!(discounts.windows(2).all(|pair| pair[0] >= pair[1]));
    let below_pos = |sku: &str| {
        below_rows
            .iter()
            .position(|item| item["sku"] == sku)
            .expect("below sku")
    };
    assert!(below_pos(UNIQUE) < below_pos(STACK));
    assert!(
        discounts.iter().all(|discount| *discount > 0),
        "below_steam sort must exclude over-Steam asks: {discounts:?}"
    );
    assert!(
        below_rows.iter().all(|item| item["sku"] != OVER_STACK),
        "below_steam sort must not include the over-Steam SKU"
    );
    let biggest_discount = get(&app, "/api/market/items?sort=biggest_discount&per_page=100").await;
    assert_eq!(biggest_discount.status, StatusCode::OK);
    let biggest_rows = biggest_discount.json["items"].as_array().expect("rows");
    assert!(!biggest_rows.is_empty());
    assert!(
        biggest_rows.iter().all(|item| {
            item["discount_vs_reference_bps"]
                .as_i64()
                .is_some_and(|discount| discount > 0)
                && item["sku"] != OVER_STACK
        }),
        "biggest_discount must exclude over-Steam asks"
    );
    let best_price = get(
        &app,
        "/api/market/items?sort=best_price&per_page=100&search=3DMAX",
    )
    .await;
    assert_eq!(best_price.status, StatusCode::OK);
    assert!(
        best_price.json["items"]
            .as_array()
            .expect("rows")
            .iter()
            .any(|item| item["sku"] == OVER_STACK),
        "non-discount sorts must still include over-Steam rows"
    );

    let ratio = get(
        &app,
        "/api/market/items?only_listed=true&sort=price_to_steam_asc&per_page=100",
    )
    .await;
    assert_eq!(ratio.status, StatusCode::OK);
    let ratio_rows = ratio.json["items"].as_array().expect("ratio rows");
    assert!(ratio_rows.len() >= 2);
    for pair in ratio_rows.windows(2) {
        let a_price = pair[0]["best_ask_cents"].as_i64().expect("a ask");
        let a_ref = pair[0]["reference_price_cents"].as_i64().expect("a ref");
        let b_price = pair[1]["best_ask_cents"].as_i64().expect("b ask");
        let b_ref = pair[1]["reference_price_cents"].as_i64().expect("b ref");
        assert!(
            i128::from(a_price) * i128::from(b_ref) <= i128::from(b_price) * i128::from(a_ref),
            "price_to_steam_asc must be non-decreasing"
        );
    }
}
