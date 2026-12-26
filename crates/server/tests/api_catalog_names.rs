//! Batch 2 (T05) HTTP tests: preview/history/offer/order/wanted payloads expose
//! catalog display names additively without using raw SKU ids as names.
#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app_full};
use engine::vault::IntakeState;
use engine::world::World;
use serde_json::{Value, json};
use server::state::AppState;

const STICKER: &str = "sticker-34_stack";
const STICKER_NAME: &str = "Sticker | Banana";
const CASE_SKU: &str = "crate-4669_stack";
const CASE_NAME: &str = "CS20 Case";
const SKIN_BASE: &str = "skin-24736fc09703";
const SKIN_BASE_NAME: &str = "AK-47 | Black Laminate";
const SKIN_FN: &str = "skin-24736fc09703_fn_normal";
const SKIN_FN_NAME: &str = "AK-47 | Black Laminate (Factory New)";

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

fn assert_display_name(value: &Value, expected: &str, raw_sku: &str) {
    assert_eq!(
        value.as_str(),
        Some(expected),
        "expected catalog display name for {raw_sku}, got {value}"
    );
    assert_ne!(
        value.as_str(),
        Some(raw_sku),
        "raw SKU must not be the name"
    );
}

async fn reset_buyback(state: &AppState, skus: &[String]) {
    let mut world = state.world.lock().await;
    let now = world.world_time_ms;
    for sku in skus {
        world.vault.stock_units.insert(sku.clone(), 0);
        if let Some(sku_state) = world.vault.skus.get_mut(sku) {
            sku_state.intake_state = IntakeState::Open;
            sku_state.state_since_ms = now;
        }
        let category = world
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let _ = world.refresh_vault_category_state(&category);
    }
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents.max(1);
}

fn mint_stack(world: &mut World, profile: &str, sku: &str, qty: u64, basis: i64) {
    world
        .mint_stack(profile, sku, qty, basis, "test", None, None)
        .expect("mint stack");
}

#[tokio::test]
async fn catalog_names_are_exposed_on_preview_history_offer_and_wanted_payloads() {
    let (app, state) = test_app_full(731).await;
    let alice = create_profile(&app, "Names Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        mint_stack(&mut world, &alice, STICKER, 4, 60);
        if let Some(profile) = world.profile_mut(&alice) {
            profile.balances.vault_cents = 100_000_000;
        }
    }

    // Catalog lookup directory payload already resolves real names.
    let lookup = get(
        &app,
        &format!("/api/catalog/lookup?skus={STICKER},{CASE_SKU},{SKIN_FN}"),
        None,
    )
    .await;
    assert_eq!(lookup.status, StatusCode::OK);
    let items = lookup.json["items"].as_array().expect("lookup items");
    assert_eq!(items.len(), 3);
    let names: std::collections::BTreeMap<&str, &str> = items
        .iter()
        .filter_map(|item| Some((item["sku"].as_str()?, item["name"].as_str()?)))
        .collect();
    assert_eq!(names.get(STICKER), Some(&STICKER_NAME));
    assert_eq!(names.get(CASE_SKU), Some(&CASE_NAME));
    assert_eq!(names.get(SKIN_FN), Some(&SKIN_FN_NAME));

    // Exchange partner directory + exchange preview lines include resolved names.
    let partner = get(&app, "/api/exchange/partners/trade_desk", None).await;
    assert_eq!(partner.status, StatusCode::OK);
    let inventory = partner.json["inventory"].as_array().expect("inventory");
    assert!(!inventory.is_empty());
    for item in inventory {
        let sku = item["sku"].as_str().expect("sku");
        let name = item["name"].as_str().expect("name");
        assert!(!name.is_empty(), "partner item {sku} needs a name");
        assert_ne!(name, sku, "partner item name must not be raw SKU");
    }
    let stack = inventory
        .iter()
        .find(|item| item["kind"] == "stack" && item["qty"].as_u64().unwrap_or(0) > 0)
        .expect("trade desk stack");
    let stack_sku = stack["sku"].as_str().expect("sku").to_string();
    let stack_name = stack["name"].as_str().expect("name").to_string();
    let unit_value = stack["fvm_cents"].as_i64().expect("fvm");
    let preview = post(
        &app,
        "/api/exchange/preview",
        Some(&cookie),
        json!({
            "partner_id": "trade_desk",
            "receive_stacks": [{ "sku": stack_sku, "qty": 1 }],
            "profile_topup_cents": unit_value * 120 / 100,
        }),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    let receive_line = &preview.json["receive_lines"][0];
    assert_eq!(receive_line["sku"], stack_sku.as_str());
    assert_eq!(receive_line["display_name"], stack_name.as_str());
    assert_ne!(receive_line["display_name"], receive_line["sku"]);

    // Offer payloads resolve partner unique instances (name/attrs) without
    // requiring the viewer to own those instances.
    let partner_item = inventory
        .iter()
        .find(|item| item["kind"] == "instance")
        .expect("trade desk instance");
    let partner_instance_id = partner_item["instance_id"]
        .as_str()
        .expect("instance id")
        .to_string();
    let partner_instance_sku = partner_item["sku"]
        .as_str()
        .expect("instance sku")
        .to_string();
    let partner_instance_value = partner_item["partner_value_cents"]
        .as_i64()
        .expect("partner value");
    let instance_offer = post(
        &app,
        "/api/exchange/offers",
        Some(&cookie),
        json!({
            "partner_id": "trade_desk",
            "receive_instances": [partner_instance_id],
            "profile_topup_cents": partner_instance_value * 120 / 100,
        }),
    )
    .await;
    assert_eq!(
        instance_offer.status,
        StatusCode::OK,
        "{:?}",
        instance_offer.json
    );
    let details = instance_offer.json["instance_details"]
        .as_array()
        .expect("instance_details");
    let summary = details
        .iter()
        .find(|detail| detail["instance_id"] == partner_instance_id.as_str())
        .expect("offer instance summary");
    assert_eq!(summary["sku"], partner_instance_sku.as_str());
    let detail_name = summary["display_name"]
        .as_str()
        .expect("detail display_name");
    assert!(!detail_name.is_empty());
    assert_ne!(detail_name, partner_instance_sku.as_str());
    assert!(summary.get("float_micro").is_some());
    assert!(summary.get("edition").is_some());
    assert!(summary.get("pattern_tier").is_some());

    // Vault buyback preview lines include resolved catalog names.
    reset_buyback(&state, &[STICKER.to_string()]).await;
    let buyback = post(
        &app,
        "/api/vault/buyback/preview",
        Some(&cookie),
        json!({ "items": [{ "sku": STICKER, "qty": 1 }] }),
    )
    .await;
    assert_eq!(buyback.status, StatusCode::OK, "{:?}", buyback.json);
    assert_display_name(
        &buyback.json["lines"][0]["display_name"],
        STICKER_NAME,
        STICKER,
    );

    // Owner order list lines include resolved catalog names.
    let order = post(
        &app,
        "/api/market/orders",
        Some(&cookie),
        json!({ "kind": "limit", "side": "sell", "sku": STICKER, "price_cents": 100, "qty": 1 }),
    )
    .await;
    assert_eq!(order.status, StatusCode::OK, "{:?}", order.json);
    let my_orders = get(&app, "/api/market/orders", Some(&cookie)).await;
    assert_eq!(my_orders.status, StatusCode::OK, "{:?}", my_orders.json);
    let orders = my_orders.json["items"].as_array().expect("orders");
    let sticker_order = orders
        .iter()
        .find(|row| row["sku"] == STICKER)
        .expect("sticker order");
    assert_display_name(&sticker_order["display_name"], STICKER_NAME, STICKER);

    // Wanted board criteria carry resolved names for container/base/sticker.
    let create_wanted = |sku: Option<&str>, base: Option<&str>, sticker: Option<&str>| {
        let mut criteria = json!({});
        if let Some(sku) = sku {
            criteria["sku"] = json!(sku);
        }
        if let Some(base) = base {
            criteria["base_id"] = json!(base);
        }
        if let Some(sticker) = sticker {
            criteria["required_sticker_sku"] = json!(sticker);
        }
        json!({
            "criteria": criteria,
            "quantity": 1,
            "price_per_unit_cents": 100,
            "partial_fill": true,
            "duration_ms": 86_400_000,
        })
    };
    for body in [
        create_wanted(Some(CASE_SKU), None, None),
        create_wanted(None, Some(SKIN_BASE), None),
        create_wanted(Some(STICKER), None, Some(STICKER)),
    ] {
        let created = post(&app, "/api/wanted", Some(&cookie), body).await;
        assert_eq!(created.status, StatusCode::OK, "{:?}", created.json);
    }
    let board = get(&app, "/api/wanted?status=open", None).await;
    assert_eq!(board.status, StatusCode::OK, "{:?}", board.json);
    let ads = board.json["items"].as_array().expect("ads");
    let case_ad = ads
        .iter()
        .find(|ad| ad["criteria"]["sku"] == CASE_SKU)
        .expect("case ad");
    assert_eq!(case_ad["sku_display_name"], CASE_NAME);
    let base_ad = ads
        .iter()
        .find(|ad| ad["criteria"]["base_id"] == SKIN_BASE)
        .expect("base ad");
    assert_eq!(base_ad["base_display_name"], SKIN_BASE_NAME);
    let sticker_ad = ads
        .iter()
        .find(|ad| {
            ad["criteria"]["sku"] == STICKER && ad["criteria"]["required_sticker_sku"] == STICKER
        })
        .expect("sticker ad");
    assert_eq!(sticker_ad["sku_display_name"], STICKER_NAME);
    assert_eq!(sticker_ad["required_sticker_display_name"], STICKER_NAME);
    for ad in ads {
        let criteria = &ad["criteria"];
        for (field, raw_field) in [
            ("sku_display_name", "sku"),
            ("base_display_name", "base_id"),
            ("required_sticker_display_name", "required_sticker_sku"),
        ] {
            if let Some(name) = ad[field].as_str() {
                assert!(!name.is_empty());
                assert_ne!(Some(name), criteria[raw_field].as_str());
            }
        }
    }
}

#[tokio::test]
async fn game_result_outcomes_and_sell_preview_lines_include_display_names() {
    let (app, state) = test_app_full(732).await;
    let alice = create_profile(&app, "Games Names", "standard").await;
    {
        let mut world = state.world.lock().await;
        if let Some(profile) = world.profile_mut(&alice) {
            profile.balances.vault_cents = 100_000_000;
        }
    }
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let opened = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "names-open-1"),
        ],
        Some(json!({ "qty": 3 })),
    )
    .await;
    assert_eq!(opened.status, StatusCode::OK, "{:?}", opened.json);
    let outcomes = opened.json["outcomes"].as_array().expect("outcomes");
    assert_eq!(outcomes.len(), 3);
    for outcome in outcomes {
        let sku = outcome["sku"].as_str().expect("outcome sku");
        let name = outcome["display_name"]
            .as_str()
            .expect("outcome display_name");
        assert!(!name.is_empty(), "outcome {sku} missing display name");
        assert_ne!(name, sku, "outcome name must not be raw SKU");
        assert!(!name.starts_with("skin-"), "outcome name looks raw: {name}");
        assert!(
            !name.starts_with("sticker-"),
            "outcome name looks raw: {name}"
        );
        assert!(
            !name.starts_with("crate-"),
            "outcome name looks raw: {name}"
        );
    }
    let skus: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| outcome["sku"].as_str().map(str::to_string))
        .collect();
    reset_buyback(&state, &skus).await;
    let refs: Vec<Value> = outcomes
        .iter()
        .map(|outcome| json!({ "kind": outcome["kind"], "item_id": outcome["item_id"] }))
        .collect();
    let preview = post(
        &app,
        "/api/games/result-actions/sell-to-vault/preview",
        Some(&cookie),
        json!({ "items": refs, "threshold_cents": 1_000_000_000_i64 }),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    let lines = preview.json["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), 3);
    for line in lines {
        let sku = line["sku"].as_str().expect("line sku");
        let name = line["display_name"].as_str().expect("line display_name");
        assert!(!name.is_empty(), "line {sku} missing display name");
        assert_ne!(name, sku, "line name must not be raw SKU");
        assert!(!name.starts_with("skin-"), "line name looks raw: {name}");
        assert!(!name.starts_with("sticker-"), "line name looks raw: {name}");
        assert!(!name.starts_with("crate-"), "line name looks raw: {name}");
    }
}
