//! Integration tests for shared deterministic float percentile / rare-float
//! badge DTO projection across Market, Vault, Inventory and Hall of Fame.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use engine::vault::HOUSE_RETAIL_ACTOR;
use serde_json::{Value, json};

const SKU: &str = "skin-67b936c9cb52_mw_normal";

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    let headers = cookie.map_or_else(Vec::new, |cookie| vec![("Cookie", cookie)]);
    let headers: Vec<(&str, &str)> = headers;
    send_json(app, Method::GET, uri, &headers, None).await
}

async fn post(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await
}

fn mint(world: &mut engine::world::World, owner: &str, float_micro: i64) -> String {
    world
        .mint_instance(
            owner,
            SKU,
            float_micro,
            Some("mw".to_string()),
            Some("normal".to_string()),
            1_000,
            "test",
            None,
            None,
        )
        .expect("mint instance")
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn float_percentile_badges_are_projected_consistently_across_read_models() {
    let (app, state) = test_app(42).await;
    let alice = create_profile(&app, "Float Reader", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let (alice_min, alice_top1, alice_none, house_preview, reference_cents) = {
        let mut world = state.world.lock().await;
        // Isolate read models to the instances created by this test.
        world.inventory = engine::inventory::InventoryState::default().into();
        let alice_min = mint(&mut world, &alice, 100_000);
        let alice_top1 = mint(&mut world, &alice, 101_000);
        let alice_none = mint(&mut world, &alice, 110_010);
        let house_preview = mint(&mut world, HOUSE_RETAIL_ACTOR, 100_010);
        let reference = world.quote(SKU, None).expect("quote").reference_price_cents;
        (alice_min, alice_top1, alice_none, house_preview, reference)
    };

    // Market list preview: cheapest ask escrows the top-1% instance.
    let ask_cents = (reference_cents * 80 / 100).max(1);
    let order = post(
        &app,
        "/api/market/orders",
        &cookie,
        json!({
            "kind": "limit",
            "side": "sell",
            "sku": SKU,
            "price_cents": ask_cents,
            "qty": 1,
            "instance_ids": [alice_top1.clone()]
        }),
    )
    .await;
    assert_eq!(order.status, StatusCode::OK, "{:?}", order.json);
    let market = get(
        &app,
        "/api/market/items?only_listed=true&per_page=100",
        None,
    )
    .await;
    assert_eq!(market.status, StatusCode::OK);
    let row = market.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["sku"] == SKU)
        .expect("listed SKU row");
    assert_eq!(row["preview_float_micro"], 101_000);
    assert_eq!(row["preview_float_percentile_bps"], 100);
    assert_eq!(row["preview_float_tier"], "top_1_pct");
    assert_eq!(row["preview_float_badges"], json!(["top_1_pct"]));

    // Vault detail: exact-min vs rounded-zero non-min distinction.
    let vault_detail = get(&app, &format!("/api/vault/items/{SKU}"), None).await;
    assert_eq!(vault_detail.status, StatusCode::OK);
    let vault_preview = get(&app, "/api/vault/items?category=rifles&per_page=500", None).await;
    if vault_preview.status == StatusCode::OK
        && let Some(summary) = vault_preview.json["items"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["sku"] == SKU))
    {
        assert_eq!(summary["preview_float_micro"], 100_010);
        assert_eq!(summary["preview_float_percentile_bps"], 1);
        assert_eq!(summary["preview_float_tier"], "top_0_01_pct");
        assert_eq!(summary["preview_float_badges"], json!(["top_0_01_pct"]));
    }
    let instance = vault_detail.json["instances"]
        .as_array()
        .expect("instances")
        .iter()
        .find(|row| row["id"] == house_preview.as_str())
        .expect("house preview instance");
    assert_eq!(instance["float_micro"], 100_010);
    assert_eq!(instance["min_float_micro"], 100_000);
    assert_eq!(instance["max_float_micro"], 200_000);
    assert_eq!(instance["float_percentile_bps"], 1);
    assert_eq!(instance["float_tier"], "top_0_01_pct");
    assert_eq!(instance["float_badges"], json!(["top_0_01_pct"]));

    // Inventory list: min, top-1% and ordinary float rows.
    let inventory = get(&app, "/api/inventory?per_page=100", Some(&cookie)).await;
    assert_eq!(inventory.status, StatusCode::OK);
    let items = inventory.json["items"].as_array().expect("items");
    let find = |id: &str| {
        items
            .iter()
            .find(|row| row["id"] == id)
            .expect("inventory row")
    };
    let min_row = find(&alice_min);
    assert_eq!(min_row["float_percentile_bps"], 0);
    assert_eq!(min_row["float_tier"], "min_float");
    assert_eq!(
        min_row["float_badges"],
        json!(["min_float", "top_0_01_pct"])
    );
    assert_eq!(min_row["min_float_micro"], 100_000);
    assert_eq!(min_row["max_float_micro"], 200_000);
    let top1_row = find(&alice_top1);
    assert_eq!(top1_row["float_percentile_bps"], 100);
    assert_eq!(top1_row["float_tier"], "top_1_pct");
    assert_eq!(top1_row["float_badges"], json!(["top_1_pct"]));
    let none_row = find(&alice_none);
    assert_eq!(none_row["float_percentile_bps"], 1_001);
    assert!(none_row["float_tier"].is_null());
    assert_eq!(none_row["float_badges"], json!([]));

    // Hall of Fame reuses the same helper/badges and exposes float_tier.
    let hall = get(&app, "/api/hall-of-fame?limit=25", None).await;
    assert_eq!(hall.status, StatusCode::OK);
    let floats = hall.json["float_museum"].as_array().expect("floats");
    let hall_find = |id: &str| {
        floats
            .iter()
            .find(|row| row["instance_id"] == id)
            .expect("hall float row")
    };
    let hall_min = hall_find(&alice_min);
    assert_eq!(hall_min["float_percentile_bps"], 0);
    assert_eq!(hall_min["float_tier"], "min_float");
    assert_eq!(hall_min["badges"], json!(["min_float", "top_0_01_pct"]));
    let hall_top1 = hall_find(&alice_top1);
    assert_eq!(hall_top1["float_percentile_bps"], 100);
    assert_eq!(hall_top1["float_tier"], "top_1_pct");
    assert_eq!(hall_top1["badges"], json!(["top_1_pct"]));
    let hall_none = hall_find(&alice_none);
    assert_eq!(hall_none["float_percentile_bps"], 1_001);
    assert!(hall_none["float_tier"].is_null());
    assert_eq!(hall_none["badges"], json!([]));
}
