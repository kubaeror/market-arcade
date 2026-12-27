//! Server read-model tests for additive `bulk_purchasable`/`floatless`
//! metadata and floatless float suppression across Vault, Market, Inventory,
//! Shop and Hall of Fame.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app_full};
use domain::enums::ContactId;
use engine::inventory::{AppliedSticker, InventoryState};
use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};
use engine::vault::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR};
use serde_json::{Value, json};
use server::state::AppState;

const FLOATLESS: &str = "skin-vanilla-weapon_bayonet_normal";
const STACKABLE: &str = "sticker-14_stack";

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

fn find_row<'a>(items: &'a [Value], sku: &str) -> &'a Value {
    items
        .iter()
        .find(|row| row["sku"] == sku)
        .unwrap_or_else(|| panic!("row for {sku} not found"))
}

#[tokio::test]
async fn floatless_metadata_suppresses_fake_floats_and_exposes_bulk_flags() {
    let (app, state): (Router, AppState) = test_app_full(91).await;
    let alice = create_profile(&app, "Floatless Reader", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    let (owned_id, house_id, trade_id, quiet_id, core_premium_bps) = {
        let mut world = state.world.lock().await;
        world.inventory = InventoryState::default().into();
        let owned_id = world
            .mint_instance(
                &alice,
                FLOATLESS,
                0,
                None,
                Some("normal".to_string()),
                10_000,
                "test",
                None,
                None,
            )
            .expect("mint owned floatless");
        let house_id = world
            .mint_instance(
                HOUSE_RETAIL_ACTOR,
                FLOATLESS,
                0,
                None,
                Some("normal".to_string()),
                10_000,
                "vault_initial",
                None,
                None,
            )
            .expect("mint house floatless");
        let trade_id = world
            .mint_instance(
                HOUSE_TRADE_DESK_ACTOR,
                FLOATLESS,
                0,
                None,
                Some("normal".to_string()),
                10_000,
                "test",
                None,
                None,
            )
            .expect("mint trade desk floatless");
        let quiet_id = world
            .mint_instance(
                "quiet_qc_1",
                FLOATLESS,
                0,
                None,
                Some("normal".to_string()),
                10_000,
                "test",
                None,
                None,
            )
            .expect("mint quiet floatless");
        if let Some(instance) = world.inventory.instances.get_mut(&owned_id) {
            instance.stickers.push(AppliedSticker {
                slot: 0,
                sticker_sku: STACKABLE.to_string(),
                applied_at_ms: 0,
                cost_basis_cents: 1_000,
            });
        }
        // Simulate legacy floatless rows that still carry random float/pattern
        // data; read models must suppress it consistently across every surface.
        for instance_id in [&owned_id, &house_id, &trade_id, &quiet_id] {
            if let Some(instance) = world.inventory.instances.get_mut(instance_id) {
                instance.float_micro = 654_321;
                instance.pattern_seed = Some(42);
                instance.pattern_tier = Some("ruby".to_string());
                instance.pattern_label = Some("Ruby".to_string());
            }
        }
        // The Vault house offer also carries the normalized floatless seed 0,
        // which must not leak as `pattern_seed: 0` in API reads.
        if let Some(instance) = world.inventory.instances.get_mut(&house_id) {
            instance.pattern_seed = Some(0);
        }
        let contact = world
            .profile_mut(&alice)
            .expect("profile")
            .contacts
            .get_mut(&ContactId::CipherNowak)
            .expect("cipher contact");
        contact.unlocked = true;
        contact.level = 1;
        let core_premium_bps = engine::vault::unique::core_attribute_premium_bps(
            &world,
            world
                .inventory
                .instances
                .get(&owned_id)
                .expect("owned floatless instance"),
        );
        // Seed an actual Market ask whose escrowed preview instance carries the
        // legacy non-zero raw float, so preview suppression is exercised.
        let now = world.world_time_ms;
        let order_id = "ord_floatless_preview".to_string();
        world.market.orders.insert(
            order_id.clone(),
            Order {
                id: order_id,
                owner_id: HOUSE_RETAIL_ACTOR.to_string(),
                sku: FLOATLESS.to_string(),
                side: OrderSide::Sell,
                kind: OrderKind::Limit,
                price_cents: Some(10_000),
                qty: 1,
                remaining_qty: 1,
                filled_qty: 0,
                filled_notional_cents: 0,
                status: OrderStatus::Open,
                created_at_ms: now,
                updated_at_ms: now,
                seq: 1,
                ladder_id: None,
                iceberg_id: None,
                escrow: OrderEscrow {
                    instance_ids: vec![owned_id.clone()],
                    ..OrderEscrow::default()
                },
                budget_charged_cents: 0,
                budget_week: 0,
            },
        );
        world.market.rebuild_book_index();
        (owned_id, house_id, trade_id, quiet_id, core_premium_bps)
    };
    assert_eq!(
        core_premium_bps, 0,
        "floatless instances carry no float/pattern premium"
    );

    // Vault list/detail: floatless suppresses fake floats and exposes bulk flag.
    let vault_list = get(
        &app,
        &format!("/api/vault/items?search={FLOATLESS}&per_page=10"),
        None,
    )
    .await;
    assert_eq!(vault_list.status, StatusCode::OK, "{:?}", vault_list.json);
    let vault_row = find_row(
        vault_list.json["items"].as_array().expect("vault items"),
        FLOATLESS,
    );
    assert_eq!(vault_row["stackable"], false);
    assert_eq!(vault_row["floatless"], true);
    assert_eq!(vault_row["bulk_purchasable"], true);
    assert!(vault_row["preview_float_micro"].is_null());
    assert!(vault_row["preview_float_percentile_bps"].is_null());
    assert!(vault_row["preview_float_tier"].is_null());
    assert_eq!(vault_row["preview_float_badges"], json!([]));

    let stack_vault = get(
        &app,
        &format!("/api/vault/items?search={STACKABLE}&per_page=10"),
        None,
    )
    .await;
    assert_eq!(stack_vault.status, StatusCode::OK);
    let stack_row = find_row(
        stack_vault.json["items"].as_array().expect("stack items"),
        STACKABLE,
    );
    assert_eq!(stack_row["stackable"], true);
    assert_eq!(stack_row["floatless"], false);
    assert_eq!(stack_row["bulk_purchasable"], true);

    let vault_detail = get(&app, &format!("/api/vault/items/{FLOATLESS}"), None).await;
    assert_eq!(vault_detail.status, StatusCode::OK);
    assert_eq!(vault_detail.json["floatless"], true);
    assert_eq!(vault_detail.json["bulk_purchasable"], true);
    assert!(vault_detail.json["preview_float_micro"].is_null());
    let vault_instances = vault_detail.json["instances"]
        .as_array()
        .expect("vault instances");
    assert_ne!(vault_instances.len(), 0);
    assert!(
        vault_instances
            .iter()
            .all(|row| row["floatless"] == true && row["float_micro"].is_null())
    );
    let house_row = vault_instances
        .iter()
        .find(|row| row["id"] == house_id.as_str())
        .expect("house floatless instance");
    assert_eq!(house_row["floatless"], true);
    assert!(house_row["float_micro"].is_null());
    assert!(house_row["min_float_micro"].is_null());
    assert!(house_row["max_float_micro"].is_null());
    assert!(house_row["float_percentile_bps"].is_null());
    assert!(house_row["float_tier"].is_null());
    assert_eq!(house_row["float_badges"], json!([]));
    assert!(house_row["pattern_seed"].is_null());
    assert!(house_row["pattern_label"].is_null());
    assert!(house_row["pattern_tier"].is_null());

    // Market list summary suppresses preview float fields for floatless SKUs.
    let market = get(
        &app,
        &format!("/api/market/items?search={FLOATLESS}&per_page=10"),
        None,
    )
    .await;
    assert_eq!(market.status, StatusCode::OK, "{:?}", market.json);
    let market_row = find_row(
        market.json["items"].as_array().expect("market items"),
        FLOATLESS,
    );
    assert_eq!(market_row["floatless"], true);
    assert_eq!(market_row["stackable"], false);
    assert_eq!(market_row["best_ask_cents"], 10_000);
    assert!(market_row["preview_float_micro"].is_null());
    assert!(market_row["preview_float_percentile_bps"].is_null());
    assert!(market_row["preview_float_tier"].is_null());
    assert_eq!(market_row["preview_float_badges"], json!([]));

    // Shop catalog: both stackable and floatless expose bulk_purchasable.
    let shop_floatless = get(
        &app,
        &format!("/api/exchange/shop/items?search={FLOATLESS}&per_page=60"),
        None,
    )
    .await;
    assert_eq!(
        shop_floatless.status,
        StatusCode::OK,
        "{:?}",
        shop_floatless.json
    );
    let shop_row = find_row(
        shop_floatless.json["items"].as_array().expect("shop items"),
        FLOATLESS,
    );
    assert_eq!(shop_row["stackable"], false);
    assert_eq!(shop_row["floatless"], true);
    assert_eq!(shop_row["bulk_purchasable"], true);

    let shop_stack = get(
        &app,
        &format!("/api/exchange/shop/items?search={STACKABLE}&per_page=60"),
        None,
    )
    .await;
    assert_eq!(shop_stack.status, StatusCode::OK);
    let shop_stack_row = find_row(
        shop_stack.json["items"].as_array().expect("shop items"),
        STACKABLE,
    );
    assert_eq!(shop_stack_row["stackable"], true);
    assert_eq!(shop_stack_row["floatless"], false);
    assert_eq!(shop_stack_row["bulk_purchasable"], true);

    // Inventory row suppresses float and exposes floatless metadata.
    let inventory = get(&app, "/api/inventory?per_page=100", Some(&cookie)).await;
    assert_eq!(inventory.status, StatusCode::OK, "{:?}", inventory.json);
    let inv_row = inventory.json["items"]
        .as_array()
        .expect("inventory items")
        .iter()
        .find(|row| row["id"] == owned_id.as_str())
        .expect("owned inventory row");
    assert_eq!(inv_row["floatless"], true);
    assert!(inv_row["float_micro"].is_null());
    assert!(inv_row["min_float_micro"].is_null());
    assert!(inv_row["max_float_micro"].is_null());
    assert!(inv_row["float_percentile_bps"].is_null());
    assert!(inv_row["float_tier"].is_null());
    assert_eq!(inv_row["float_badges"], json!([]));

    // Trade inventory DTO suppresses legacy float/pattern data for floatless.
    let trade = get(
        &app,
        &format!("/api/exchange/trade/items?search={FLOATLESS}&per_page=60"),
        None,
    )
    .await;
    assert_eq!(trade.status, StatusCode::OK, "{:?}", trade.json);
    let trade_row = trade.json["items"]
        .as_array()
        .expect("trade items")
        .iter()
        .find(|row| row["instance_id"] == trade_id.as_str())
        .expect("trade desk floatless row");
    assert_eq!(trade_row["floatless"], true);
    assert!(trade_row["float_micro"].is_null());
    assert!(trade_row["pattern_tier"].is_null());
    assert!(trade_row["pattern_label"].is_null());
    assert!(trade_row["pattern_seed"].is_null());

    // Quiet counterparty inventory view suppresses legacy float/pattern data.
    let quiet = get(&app, "/api/quiet/counterparties", Some(&cookie)).await;
    assert_eq!(quiet.status, StatusCode::OK, "{:?}", quiet.json);
    let quiet_item = quiet.json["items"]
        .as_array()
        .expect("quiet counterparties")
        .iter()
        .flat_map(|counterparty| {
            counterparty["items"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
        })
        .find(|item| item["instance_id"] == quiet_id.as_str())
        .expect("quiet floatless counterparty item");
    assert_eq!(quiet_item["floatless"], true);
    assert!(quiet_item["float_micro"].is_null());
    assert!(quiet_item["pattern_tier"].is_null());

    // Hall of Fame excludes floatless from the float board and labels crafts.
    let hall = get(&app, "/api/hall-of-fame?limit=25", None).await;
    assert_eq!(hall.status, StatusCode::OK, "{:?}", hall.json);
    let museum = hall.json["float_museum"].as_array().expect("float museum");
    assert!(
        museum.is_empty(),
        "floatless instances must not enter float ranking: {museum:?}"
    );
    assert!(hall.json["stats"]["best_float_micro"].is_null());
    assert!(hall.json["stats"]["best_float_percentile_bps"].is_null());
    let crafts = hall.json["top_crafts"].as_array().expect("top crafts");
    let craft = crafts
        .iter()
        .find(|row| row["instance_id"] == owned_id.as_str())
        .expect("floatless craft entry");
    assert_eq!(craft["floatless"], true);
    assert!(craft["float_micro"].is_null());
    assert!(craft["pattern_label"].is_null());
    assert!(craft["pattern_tier"].is_null());
    assert!(craft["display_value_cents"].as_i64().unwrap_or(0) > 0);
}
