//! HTTP tests for the CS.MONEY-style Trade inventory endpoint and enriched
//! partner/inventory card DTOs.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    TestResponse, create_profile, select_profile, send_json, test_app, test_app_with_helpers,
};
use serde_json::{Value, json};

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await,
        None => send_json(app, Method::POST, uri, &[], Some(body)).await,
    }
}

#[allow(clippy::too_many_lines)]
#[tokio::test]
async fn trade_items_endpoint_filters_sorts_facets_and_errors() {
    let (app, _state) = test_app(730).await;
    let response = get(&app, "/api/exchange/trade/items", None).await;
    assert_eq!(response.status, StatusCode::OK);
    let total = response.json["total"].as_u64().expect("total");
    assert!((250..=400).contains(&total), "total {total}");
    assert_eq!(response.json["partner"]["id"], "trade_desk");
    assert_eq!(response.json["page"], 1);
    assert_eq!(response.json["per_page"], 24);
    let item = &response.json["items"][0];
    for field in [
        "kind",
        "sku",
        "qty",
        "name",
        "base_name",
        "image",
        "category",
        "category_name",
        "rarity",
        "rarity_name",
        "rarity_color",
        "stickers",
        "sticker_count",
        "sticker_slots",
        "sticker_slots_free",
        "fvm_cents",
        "reference_price_cents",
        "partner_value_cents",
        "discount_vs_reference_bps",
        "below_steam",
        "locked",
    ] {
        assert!(!item[field].is_null(), "missing field {field}");
    }
    let facets = &response.json["facets"];
    assert!(facets["below_steam_count"].as_u64().unwrap_or(0) > 0);
    assert!(
        facets["categories"]
            .as_array()
            .is_some_and(|c| c.len() >= 8)
    );
    assert!(facets["wears"].as_array().is_some_and(|w| w.len() >= 3));
    // Pagination + per_page clamp.
    let paged = get(&app, "/api/exchange/trade/items?page=2&per_page=10", None).await;
    assert_eq!(paged.status, StatusCode::OK);
    assert_eq!(paged.json["page"], 2);
    assert_eq!(paged.json["per_page"], 10);
    assert_eq!(paged.json["items"].as_array().map(Vec::len), Some(10));
    let clamped = get(&app, "/api/exchange/trade/items?per_page=999", None).await;
    assert_eq!(clamped.json["per_page"], 60);
    // Below Steam filter + sort.
    let below = get(
        &app,
        "/api/exchange/trade/items?only_below_steam=true&sort=below_steam&per_page=60",
        None,
    )
    .await;
    assert_eq!(below.status, StatusCode::OK);
    let items = below.json["items"].as_array().expect("items");
    assert!(!items.is_empty());
    assert!(items.iter().all(|row| row["below_steam"] == true));
    let discounts: Vec<i64> = items
        .iter()
        .map(|row| row["discount_vs_reference_bps"].as_i64().expect("discount"))
        .collect();
    assert!(discounts.windows(2).all(|w| w[0] >= w[1]));
    // Price asc / desc, category + wear + edition + stickers + lock filters.
    let asc = get(
        &app,
        "/api/exchange/trade/items?sort=price_asc&per_page=60",
        None,
    )
    .await;
    let prices: Vec<i64> = asc.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|row| row["partner_value_cents"].as_i64().expect("price"))
        .collect();
    assert!(prices.windows(2).all(|w| w[0] <= w[1]));
    let filtered = get(
        &app,
        "/api/exchange/trade/items?categories=knives,gloves&wear=fn&edition=normal,stattrak&per_page=60",
        None,
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK);
    assert!(
        filtered.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|row| {
                (row["category"] == "knives" || row["category"] == "gloves")
                    && row["wear"] == "fn"
                    && (row["edition"] == "normal" || row["edition"] == "stattrak")
                    && row["sticker_slots"] == 0
                    && row["sticker_slots_free"] == 0
            })
    );
    let stickered = get(
        &app,
        "/api/exchange/trade/items?has_stickers=true&min_stickers=2&sort=stickers_desc&per_page=60",
        None,
    )
    .await;
    assert!(
        stickered.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|row| {
                row["sticker_count"].as_u64().unwrap_or(0) >= 2
                    && row["stickers"].as_array().is_some_and(|s| !s.is_empty())
            })
    );
    let locked_any = get(&app, "/api/exchange/trade/items?lock=any&per_page=60", None).await;
    let locked_instant = get(
        &app,
        "/api/exchange/trade/items?lock=instant&per_page=60",
        None,
    )
    .await;
    assert!(
        locked_any.json["total"].as_u64().unwrap_or(0)
            > locked_instant.json["total"].as_u64().unwrap_or(0)
    );
    assert!(
        locked_instant.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|row| row["locked"] == false)
    );
    // Structured errors.
    for (uri, code) in [
        ("/api/exchange/trade/items?sort=nope", "invalid_request"),
        ("/api/exchange/trade/items?lock=never", "invalid_request"),
        (
            "/api/exchange/trade/items?has_stickers=maybe",
            "invalid_request",
        ),
        (
            "/api/exchange/trade/items?float_min_micro=2000000",
            "invalid_request",
        ),
        (
            "/api/exchange/trade/items?min_price_cents=-1",
            "invalid_request",
        ),
        (
            "/api/exchange/trade/items?categories=nope",
            "invalid_request",
        ),
        (
            "/api/exchange/trade/items?partner=nope",
            "partner_not_found",
        ),
    ] {
        let bad = get(&app, uri, None).await;
        let expected = if code == "partner_not_found" {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::BAD_REQUEST
        };
        assert_eq!(bad.status, expected, "{uri}");
        assert_eq!(bad.json["error"]["code"], code, "{uri}");
    }
}

#[tokio::test]
async fn enriched_partner_detail_inventory_previews_and_trade_settlement() {
    let (app, _state) = test_app_with_helpers(731).await;
    let detail = get(&app, "/api/exchange/partners/trade_desk", None).await;
    assert_eq!(detail.status, StatusCode::OK);
    let rows = detail.json["inventory"].as_array().expect("inventory");
    assert!(rows.len() >= 60);
    let stickered = rows
        .iter()
        .find(|row| row["sticker_count"].as_u64().unwrap_or(0) > 0)
        .expect("stickered inventory row");
    assert!(
        stickered["name"]
            .as_str()
            .is_some_and(|name| !name.is_empty())
    );
    assert!(stickered["reference_price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(
        stickered["stickers"]
            .as_array()
            .is_some_and(|s| !s.is_empty() && !s[0]["image"].as_str().unwrap_or("").is_empty())
    );

    let alice = create_profile(&app, "Trade Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let granted = post(
        &app,
        "/api/test/items",
        Some(&cookie),
        json!({ "profile_id": alice, "sku": "sticker-34_stack", "quantity": 2 }),
    )
    .await;
    assert_eq!(granted.status, StatusCode::OK);
    let inventory = get(&app, "/api/inventory?group_by=none", Some(&cookie)).await;
    assert_eq!(inventory.status, StatusCode::OK);
    let entry = &inventory.json["items"][0];
    assert!(entry["sticker_previews"].is_array());
    assert!(entry["stickers"].is_array());
    assert_eq!(entry["sticker_slots"], 0);
    assert_eq!(entry["sticker_slots_free"], 0);

    // Fund the profile and settle a real below-Steam stack trade via HTTP.
    let funds = post(
        &app,
        "/api/test/funds",
        Some(&cookie),
        json!({ "profile_id": alice, "wallet": "vault", "amount_cents": 1_000_000 }),
    )
    .await;
    assert_eq!(funds.status, StatusCode::OK);
    let below = get(
        &app,
        "/api/exchange/trade/items?only_below_steam=true&per_page=60",
        None,
    )
    .await;
    let stack = below.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["kind"] == "stack")
        .expect("below steam stack");
    let sku = stack["sku"].as_str().expect("sku").to_string();
    let unit_value = stack["partner_value_cents"].as_i64().expect("value");
    let topup = unit_value + (unit_value + 99) / 100;
    let body = json!({
        "partner_id": "trade_desk",
        "give_instances": [],
        "give_stacks": [],
        "receive_instances": [],
        "receive_stacks": [{ "sku": sku, "qty": 1 }],
        "profile_topup_cents": topup,
        "partner_topup_cents": 0,
        "message": "",
    });
    let preview = post(&app, "/api/exchange/preview", Some(&cookie), body.clone()).await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["decision"], "accept");
    let created = post(&app, "/api/exchange/offers", Some(&cookie), body).await;
    assert_eq!(created.status, StatusCode::OK);
    assert_eq!(created.json["status"], "accepted");
}

#[tokio::test]
async fn locked_trade_item_is_rejected_by_preview_and_create_and_params_validate() {
    let (app, _state) = test_app_with_helpers(732).await;
    let first = get(
        &app,
        "/api/exchange/trade/items?lock=any&per_page=60&page=1",
        None,
    )
    .await;
    let second = get(
        &app,
        "/api/exchange/trade/items?lock=any&per_page=60&page=2",
        None,
    )
    .await;
    let locked = first.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .chain(second.json["items"].as_array().expect("items").iter())
        .find(|row| row["locked"] == true)
        .expect("locked trade desk card");
    let instance_id = locked["instance_id"]
        .as_str()
        .expect("instance id")
        .to_string();
    assert!(locked["unlock_at_ms"].as_i64().is_some_and(|ms| ms > 0));

    let alice = create_profile(&app, "Locked Trade Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let funds = post(
        &app,
        "/api/test/funds",
        Some(&cookie),
        json!({ "profile_id": alice, "wallet": "vault", "amount_cents": 1_000_000 }),
    )
    .await;
    assert_eq!(funds.status, StatusCode::OK);
    let body = json!({
        "partner_id": "trade_desk",
        "receive_instances": [instance_id],
        "profile_topup_cents": 1_000_000,
    });
    let preview = post(&app, "/api/exchange/preview", Some(&cookie), body.clone()).await;
    assert_eq!(preview.status, StatusCode::BAD_REQUEST);
    assert_eq!(preview.json["error"]["code"], "item_locked");
    let created = post(&app, "/api/exchange/offers", Some(&cookie), body).await;
    assert_eq!(created.status, StatusCode::BAD_REQUEST);
    assert_eq!(created.json["error"]["code"], "item_locked");

    // Case-insensitive search/wear/edition/category params are accepted and
    // match lowercase results identically.
    let upper = get(
        &app,
        "/api/exchange/trade/items?search=KNIFE&wear=FN&edition=NORMAL,STATTRAK&categories=KNIVES,GLOVES&sort=default&per_page=60",
        None,
    )
    .await;
    let lower = get(
        &app,
        "/api/exchange/trade/items?search=knife&wear=fn&edition=normal,stattrak&categories=knives,gloves&sort=default&per_page=60",
        None,
    )
    .await;
    assert_eq!(upper.status, StatusCode::OK);
    assert_eq!(lower.status, StatusCode::OK);
    assert_eq!(upper.json["total"], lower.json["total"]);
    assert!(upper.json["total"].as_u64().is_some_and(|total| total > 0));
    // Additional validation errors.
    for uri in [
        "/api/exchange/trade/items?min_price_cents=100&max_price_cents=50",
        "/api/exchange/trade/items?float_min_micro=600000&float_max_micro=100000",
        "/api/exchange/trade/items?min_discount_bps=-1",
        "/api/exchange/trade/items?page=abc",
        "/api/exchange/trade/items?per_page=abc",
        "/api/exchange/trade/items?edition=weird",
        "/api/exchange/trade/items?wear=xx",
    ] {
        let bad = get(&app, uri, None).await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(bad.json["error"]["code"], "invalid_request", "{uri}");
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn trade_suggest_select_budget_favorites_lock_filters_and_booms_flow() {
    let (app, _state) = test_app_with_helpers(733).await;
    // Public boom hub API works without session/operator.
    let booms = get(&app, "/api/booms?limit=5", None).await;
    assert_eq!(booms.status, StatusCode::OK);
    assert!(
        booms.json["active"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );
    assert!(booms.json["history"].is_array());
    assert!(booms.json["gainers"].is_array());
    assert!(booms.json["upcoming"].is_array());
    assert!(booms.json["world_time_ms"].as_i64().is_some());
    let bad_booms = get(&app, "/api/booms?limit=abc", None).await;
    assert_eq!(bad_booms.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_booms.json["error"]["code"], "invalid_request");

    // Favorites require a session.
    let unauth = get(&app, "/api/exchange/trade/favorites", None).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    let alice = create_profile(&app, "Trade Plus Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let funds = post(
        &app,
        "/api/test/funds",
        Some(&cookie),
        json!({ "profile_id": alice, "wallet": "vault", "amount_cents": 1_000_000 }),
    )
    .await;
    assert_eq!(funds.status, StatusCode::OK);
    let granted = post(
        &app,
        "/api/test/items",
        Some(&cookie),
        json!({ "profile_id": alice, "sku": "sticker-34_stack", "quantity": 3 }),
    )
    .await;
    assert_eq!(granted.status, StatusCode::OK);

    // Suggestions: server preview math, auto-cover top-up, errors.
    let suggest = post(
        &app,
        "/api/exchange/trade/suggest",
        Some(&cookie),
        json!({
            "partner": "trade_desk",
            "give_stacks": [{ "sku": "sticker-34_stack", "qty": 1 }],
            "limit": 4
        }),
    )
    .await;
    assert_eq!(suggest.status, StatusCode::OK, "{:?}", suggest.json);
    assert_eq!(suggest.json["partner"]["id"], "trade_desk");
    assert!(suggest.json["give_value_cents"].as_i64().unwrap_or(0) > 0);
    let suggestions = suggest.json["suggestions"].as_array().expect("suggestions");
    assert!(!suggestions.is_empty());
    assert!(suggestions.len() <= 4);
    let first = &suggestions[0];
    for field in [
        "receive_instances",
        "receive_stacks",
        "receive_lines",
        "receive_items",
        "partner_value_cents",
        "commission_cents",
        "profile_topup_cents",
        "profile_required_vault_cents",
        "vault_balance_after_cents",
        "decision",
        "fit_bps",
        "score",
    ] {
        assert!(!first[field].is_null(), "missing suggestion field {field}");
    }
    assert_eq!(first["decision"], "accept");
    let preview = post(
        &app,
        "/api/exchange/preview",
        Some(&cookie),
        json!({
            "partner_id": "trade_desk",
            "give_stacks": [{ "sku": "sticker-34_stack", "qty": 1 }],
            "receive_instances": first["receive_instances"],
            "receive_stacks": first["receive_stacks"],
            "profile_topup_cents": first["profile_topup_cents"],
            "partner_topup_cents": 0
        }),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["decision"], "accept");
    assert_eq!(
        preview.json["partner_gives_value_cents"],
        first["partner_value_cents"]
    );
    assert_eq!(preview.json["commission_cents"], first["commission_cents"]);
    assert_eq!(
        preview.json["profile_required_vault_cents"],
        first["profile_required_vault_cents"]
    );
    assert_eq!(
        preview.json["profile_vault_balance_cents"]
            .as_i64()
            .unwrap_or(0)
            - preview.json["profile_required_vault_cents"]
                .as_i64()
                .unwrap_or(0),
        first["vault_balance_after_cents"].as_i64().unwrap_or(0)
    );
    let empty_suggest = post(
        &app,
        "/api/exchange/trade/suggest",
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(empty_suggest.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty_suggest.json["error"]["code"], "invalid_offer");
    let bad_partner = post(
        &app,
        "/api/exchange/trade/suggest",
        Some(&cookie),
        json!({
            "partner": "missing_partner",
            "give_stacks": [{ "sku": "sticker-34_stack", "qty": 1 }]
        }),
    )
    .await;
    assert_eq!(bad_partner.status, StatusCode::NOT_FOUND);
    assert_eq!(bad_partner.json["error"]["code"], "partner_not_found");

    // Select all within budget respects budget, category limit and category.
    let select = post(
        &app,
        "/api/exchange/trade/select-budget",
        Some(&cookie),
        json!({
            "partner": "trade_desk",
            "side": "receive",
            "budget_cents": 10_000,
            "max_per_category": 1,
            "categories": ["stickers"],
            "qty": 1
        }),
    )
    .await;
    assert_eq!(select.status, StatusCode::OK, "{:?}", select.json);
    assert_eq!(select.json["side"], "receive");
    assert_eq!(select.json["max_per_category"], 1);
    assert_eq!(select.json["budget_cents"], 10_000);
    assert!(
        select.json["total_value_cents"]
            .as_i64()
            .unwrap_or(i64::MAX)
            <= 10_000
    );
    assert!(
        select.json["per_category"]
            .as_object()
            .is_some_and(|map| map.values().all(|v| v.as_u64().unwrap_or(0) <= 1))
    );
    assert!(
        select.json["selected_items"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()
                && rows
                    .iter()
                    .all(|row| row["category"] == "stickers" && row["locked"] == false))
    );
    let bad_select = post(
        &app,
        "/api/exchange/trade/select-budget",
        Some(&cookie),
        json!({ "budget_cents": -5 }),
    )
    .await;
    assert_eq!(bad_select.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_select.json["error"]["code"], "invalid_amount");

    // Favorites persist and filter the inventory; cross-profile isolation.
    let initial = get(&app, "/api/exchange/trade/favorites", Some(&cookie)).await;
    assert_eq!(initial.status, StatusCode::OK);
    assert_eq!(initial.json["total"], 0);
    let favorited = post(
        &app,
        "/api/exchange/trade/favorites",
        Some(&cookie),
        json!({ "sku": "sticker-34_stack", "favorite": true }),
    )
    .await;
    assert_eq!(favorited.status, StatusCode::OK);
    assert_eq!(favorited.json["favorite"], true);
    let fav_items = get(&app, "/api/exchange/trade/favorites", Some(&cookie)).await;
    assert_eq!(fav_items.json["items"], json!(["sticker-34_stack"]));
    let fav_filtered = get(
        &app,
        "/api/exchange/trade/items?favorites_only=true&per_page=60",
        Some(&cookie),
    )
    .await;
    assert_eq!(fav_filtered.status, StatusCode::OK);
    let fav_rows = fav_filtered.json["items"].as_array().expect("items");
    assert!(!fav_rows.is_empty());
    assert!(fav_rows.iter().all(|row| row["sku"] == "sticker-34_stack"));
    let unfavorited = post(
        &app,
        "/api/exchange/trade/favorites",
        Some(&cookie),
        json!({ "sku": "sticker-34_stack", "favorite": false }),
    )
    .await;
    assert_eq!(unfavorited.json["favorite"], false);
    assert_eq!(unfavorited.json["total"], 0);
    let unknown = post(
        &app,
        "/api/exchange/trade/favorites",
        Some(&cookie),
        json!({ "sku": "nope", "favorite": true }),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "sku_not_found");

    // Lock filters: locked only, ending soon window/sort, instant only.
    let locked = get(
        &app,
        "/api/exchange/trade/items?lock=locked&per_page=60",
        None,
    )
    .await;
    assert_eq!(locked.status, StatusCode::OK);
    assert!(
        locked.json["items"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty() && rows.iter().all(|row| row["locked"] == true))
    );
    let ending = get(
        &app,
        "/api/exchange/trade/items?lock=ending_soon&ending_within_ms=86400000&sort=ending_soon&per_page=60",
        None,
    )
    .await;
    assert_eq!(ending.status, StatusCode::OK);
    let ending_rows = ending.json["items"].as_array().expect("ending rows");
    assert!(!ending_rows.is_empty());
    let world_now = ending.json["world_time_ms"].as_i64().expect("world now");
    assert!(ending_rows.iter().all(|row| {
        row["locked"] == true
            && row["unlock_at_ms"]
                .as_i64()
                .is_some_and(|ms| ms > world_now && ms <= world_now + 86_400_000)
    }));
    let unlocks: Vec<i64> = ending_rows
        .iter()
        .map(|row| row["unlock_at_ms"].as_i64().unwrap_or(0))
        .collect();
    assert!(unlocks.windows(2).all(|w| w[0] <= w[1]));
    let instant = get(
        &app,
        "/api/exchange/trade/items?lock=instant&per_page=60",
        None,
    )
    .await;
    assert_eq!(instant.status, StatusCode::OK);
    assert!(
        instant.json["items"]
            .as_array()
            .is_some_and(|rows| rows.iter().all(|row| row["locked"] == false))
    );
    // A stale ending window must be ignored for non-ending-soon modes.
    let instant_with_window = get(
        &app,
        "/api/exchange/trade/items?lock=instant&ending_within_ms=86400000&per_page=60",
        None,
    )
    .await;
    assert_eq!(instant_with_window.status, StatusCode::OK);
    assert!(
        instant_with_window.json["items"]
            .as_array()
            .is_some_and(|rows| {
                !rows.is_empty() && rows.iter().all(|row| row["locked"] == false)
            })
    );
    let bad_window = get(
        &app,
        "/api/exchange/trade/items?lock=ending_soon&ending_within_ms=0",
        None,
    )
    .await;
    assert_eq!(bad_window.status, StatusCode::BAD_REQUEST);

    // Another profile sees no Alice favorites.
    let leave = post(&app, "/api/session/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK);
    let bob = create_profile(&app, "Trade Plus Bob", "casual").await;
    let (bob_cookie, _) = select_profile(&app, &bob, false).await;
    let bob_favs = get(&app, "/api/exchange/trade/favorites", Some(&bob_cookie)).await;
    assert_eq!(bob_favs.status, StatusCode::OK);
    assert_eq!(bob_favs.json["total"], 0);
}
