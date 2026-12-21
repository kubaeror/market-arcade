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
