//! Phase C API contract tests: Market best bid/ask quantities and Vault
//! effective promo availability across read models, campaigns/deals,
//! checkout previews, cache responses and non-tradable exclusions.

#![allow(clippy::too_many_lines, clippy::too_many_arguments)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};
use engine::vault::HOUSE_RETAIL_ACTOR;
use engine::vault::state::Promo;
use engine::world::World;
use serde_json::{Value, json};

const STACK: &str = "sticker-34_stack";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";
const KEY: &str = "key-1385_stack";
const DAY: i64 = 86_400_000;

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn get_with_headers(app: &Router, uri: &str, headers: &[(&str, &str)]) -> TestResponse {
    send_json(app, Method::GET, uri, headers, None).await
}

async fn post(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await
}

fn insert_order(
    world: &mut World,
    serial: u64,
    sku: &str,
    side: OrderSide,
    price: i64,
    qty: u64,
    owner: &str,
    status: OrderStatus,
) {
    let now = world.world_time_ms;
    let id = format!("ord_qty_{serial:08}");
    world.market.orders.insert(
        id.clone(),
        Order {
            id,
            owner_id: owner.to_string(),
            sku: sku.to_string(),
            side,
            kind: OrderKind::Limit,
            price_cents: Some(price),
            qty,
            remaining_qty: if status.is_open() { qty } else { 0 },
            filled_qty: if status.is_open() { 0 } else { qty },
            filled_notional_cents: 0,
            status,
            created_at_ms: now.saturating_add(
                i64::try_from(serial)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(1_000),
            ),
            updated_at_ms: now,
            seq: serial,
            ladder_id: None,
            iceberg_id: None,
            escrow: OrderEscrow::default(),
            budget_charged_cents: 0,
            budget_week: 0,
        },
    );
    world.market.rebuild_book_index();
}

fn reset_market_orders_for(world: &mut World, sku: &str) {
    world.market.orders.retain(|_, order| order.sku != sku);
    world.market.rebuild_book_index();
}

fn find_item<'a>(response: &'a Value, sku: &str) -> &'a Value {
    response["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["sku"] == sku))
        .unwrap_or_else(|| panic!("missing item {sku} in {response}"))
}

fn etag_of(response: &TestResponse) -> String {
    response
        .headers
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("etag header")
        .to_string()
}

#[tokio::test]
async fn market_summaries_expose_aggregate_best_quantities_across_list_detail_lookup_and_cache() {
    let (app, state) = test_app(811).await;
    {
        let mut world = state.world.lock().await;
        reset_market_orders_for(&mut world, STACK);
        // Best bid 95: two orders aggregate to 3 + 6 = 9; worse bid ignored.
        insert_order(
            &mut world,
            1,
            STACK,
            OrderSide::Buy,
            95,
            3,
            "bot_a",
            OrderStatus::Open,
        );
        insert_order(
            &mut world,
            2,
            STACK,
            OrderSide::Buy,
            95,
            6,
            "bot_b",
            OrderStatus::Open,
        );
        insert_order(
            &mut world,
            3,
            STACK,
            OrderSide::Buy,
            90,
            20,
            "bot_c",
            OrderStatus::Open,
        );
        // Best ask 120: two orders aggregate to 2 + 5 = 7; worse ask and terminal ignored.
        insert_order(
            &mut world,
            4,
            STACK,
            OrderSide::Sell,
            120,
            2,
            "bot_d",
            OrderStatus::Open,
        );
        insert_order(
            &mut world,
            5,
            STACK,
            OrderSide::Sell,
            120,
            5,
            "bot_e",
            OrderStatus::Open,
        );
        insert_order(
            &mut world,
            6,
            STACK,
            OrderSide::Sell,
            130,
            9,
            "bot_f",
            OrderStatus::Open,
        );
        insert_order(
            &mut world,
            7,
            STACK,
            OrderSide::Sell,
            100,
            99,
            "bot_g",
            OrderStatus::Filled,
        );
        world.revision = world.revision.saturating_add(1);
    }

    let list = get(
        &app,
        "/api/market/items?search=sticker-34_stack&per_page=10",
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.json);
    let item = find_item(&list.json, STACK);
    assert_eq!(item["best_bid_cents"], 95);
    assert_eq!(item["best_bid_qty"], 9);
    assert_eq!(item["best_ask_cents"], 120);
    assert_eq!(item["best_ask_qty"], 7);

    let detail = get(&app, &format!("/api/market/items/{STACK}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["best_bid_qty"], 9);
    assert_eq!(detail.json["best_ask_qty"], 7);

    let lookup = get(&app, &format!("/api/catalog/lookup?skus={STACK}")).await;
    assert_eq!(lookup.status, StatusCode::OK);
    assert_eq!(lookup.json["items"][0]["best_bid_qty"], 9);
    assert_eq!(lookup.json["items"][0]["best_ask_qty"], 7);

    // Viewer-scoped reads still expose public top-of-book quantities.
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let viewer = get_with_headers(
        &app,
        &format!("/api/market/items/{STACK}"),
        &[("Cookie", &cookie)],
    )
    .await;
    assert_eq!(viewer.status, StatusCode::OK);
    assert_eq!(viewer.json["best_bid_qty"], 9);
    assert_eq!(viewer.json["best_ask_qty"], 7);

    // Cached body carries the quantities; changing public qty changes the ETag/body.
    // Re-read after profile creation (profile mutations bump the world revision).
    let list_after_profile = get(
        &app,
        "/api/market/items?search=sticker-34_stack&per_page=10",
    )
    .await;
    assert_eq!(list_after_profile.status, StatusCode::OK);
    assert_eq!(
        find_item(&list_after_profile.json, STACK)["best_ask_qty"],
        7
    );
    assert_eq!(
        find_item(&list_after_profile.json, STACK)["best_bid_qty"],
        9
    );
    let first_etag = etag_of(&list_after_profile);
    let cached = get_with_headers(
        &app,
        "/api/market/items?search=sticker-34_stack&per_page=10",
        &[("If-None-Match", &first_etag)],
    )
    .await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    {
        let mut world = state.world.lock().await;
        let ask = world
            .market
            .orders
            .values_mut()
            .find(|order| {
                order.sku == STACK
                    && order.side == OrderSide::Sell
                    && order.price_cents == Some(120)
                    && order.remaining_qty == 2
            })
            .expect("best ask order");
        ask.remaining_qty = 1;
        world.revision = world.revision.saturating_add(1);
    }
    let refreshed = get_with_headers(
        &app,
        "/api/market/items?search=sticker-34_stack&per_page=10",
        &[("If-None-Match", &first_etag)],
    )
    .await;
    assert_eq!(refreshed.status, StatusCode::OK);
    let item = find_item(&refreshed.json, STACK);
    assert_eq!(item["best_ask_qty"], 6);
    assert_eq!(item["best_bid_qty"], 9);
    assert_ne!(etag_of(&refreshed), first_etag);
}

#[tokio::test]
async fn market_summary_quantities_are_none_for_empty_sides() {
    let (app, state) = test_app(812).await;
    {
        let mut world = state.world.lock().await;
        reset_market_orders_for(&mut world, STACK);
        world.revision = world.revision.saturating_add(1);
    }
    let detail = get(&app, &format!("/api/market/items/{STACK}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["best_bid_cents"], Value::Null);
    assert_eq!(detail.json["best_bid_qty"], Value::Null);
    assert_eq!(detail.json["best_ask_cents"], Value::Null);
    assert_eq!(detail.json["best_ask_qty"], Value::Null);

    {
        let mut world = state.world.lock().await;
        insert_order(
            &mut world,
            1,
            STACK,
            OrderSide::Buy,
            80,
            4,
            "bot_a",
            OrderStatus::Open,
        );
        world.revision = world.revision.saturating_add(1);
    }
    let detail = get(&app, &format!("/api/market/items/{STACK}")).await;
    assert_eq!(detail.json["best_bid_cents"], 80);
    assert_eq!(detail.json["best_bid_qty"], 4);
    assert_eq!(detail.json["best_ask_cents"], Value::Null);
    assert_eq!(detail.json["best_ask_qty"], Value::Null);
}

fn reset_vault_promos(world: &mut World) {
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
}

fn create_active_promo(world: &mut World, sku: &str, qty_limit: u64) -> Promo {
    let now = world.world_time_ms;
    world
        .create_vault_promo(sku, "scheduled", 3_000, qty_limit, now, now + DAY)
        .expect("promo")
}

#[tokio::test]
async fn vault_effective_promo_units_across_items_detail_promos_campaigns_deals_and_preview() {
    let (app, state) = test_app(813).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let promo_id;
    let campaign_id = "camp_phase_c_server";
    {
        let mut world = state.world.lock().await;
        reset_vault_promos(&mut world);
        world.vault.stock_units.insert(STACK.to_string(), 3);
        let now = world.world_time_ms;
        let promo = create_active_promo(&mut world, STACK, 10);
        promo_id = promo.id.clone();
        world
            .vault
            .promos
            .iter_mut()
            .find(|row| row.id == promo.id)
            .expect("promo record")
            .campaign_id = Some(campaign_id.to_string());
        world
            .vault
            .promo_campaigns
            .push(engine::vault::state::PromoCampaign {
                id: campaign_id.to_string(),
                template_id: "camp_phase_c_server".to_string(),
                kind: "flash_sale".to_string(),
                title: "Phase C Server Promo".to_string(),
                subtitle: "Effective quantities".to_string(),
                featured_skus: vec![STACK.to_string()],
                starts_at_ms: now,
                ends_at_ms: now + DAY,
                ..engine::vault::state::PromoCampaign::default()
            });
        // Profile needs funds only for preview balance display, not line validity.
        world
            .profile_mut(&alice)
            .expect("profile")
            .balances
            .vault_cents = 1_000_000;
    }

    // List summary: stock < remaining (3 < 10).
    let list = get(&app, "/api/vault/items?search=sticker-34_stack&per_page=10").await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.json);
    let item = find_item(&list.json, STACK);
    assert_eq!(item["stock_units"], 3);
    assert_eq!(item["promo"]["remaining_qty"], 10);
    assert_eq!(item["promo"]["promo_available_units"], 3);
    assert_eq!(item["promo_available_units"], 3);

    // Detail flattens summary and repeats effective units in quote.
    let detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["promo_available_units"], 3);
    assert_eq!(detail.json["promo"]["promo_available_units"], 3);
    assert_eq!(detail.json["quote"]["promo_available_units"], 3);
    assert_eq!(detail.json["quote"]["promo"]["promo_available_units"], 3);

    // Promo read model.
    let promos = get(&app, "/api/vault/promos").await;
    assert_eq!(promos.status, StatusCode::OK);
    let promo_row = promos.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["id"] == promo_id.as_str()))
        .expect("active promo row");
    assert_eq!(promo_row["remaining_qty"], 10);
    assert_eq!(promo_row["promo_available_units"], 3);

    // Campaign and deals payloads carry effective fields alongside raw counters.
    let campaigns = get(&app, "/api/vault/campaigns").await;
    assert_eq!(campaigns.status, StatusCode::OK);
    let campaign = campaigns.json["active"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["id"] == campaign_id))
        .expect("active campaign");
    assert_eq!(campaign["stock_total"], 10);
    assert_eq!(campaign["stock_left"], 10);
    assert_eq!(campaign["promo_available_units"], 3);
    let campaign_item = campaign["items"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["sku"] == STACK))
        .expect("campaign item");
    assert_eq!(campaign_item["promo_remaining"], 10);
    assert_eq!(campaign_item["promo_available_units"], 3);
    assert_eq!(campaign_item["promo_qty_limit"], 10);

    let deals = get(&app, "/api/vault/deals?limit=20").await;
    assert_eq!(deals.status, StatusCode::OK);
    let campaign_section = deals.json["sections"]
        .as_array()
        .and_then(|sections| {
            sections
                .iter()
                .find(|section| section["id"] == format!("campaign:{campaign_id}"))
        })
        .expect("campaign deals section");
    let deal_item = campaign_section["items"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["sku"] == STACK))
        .expect("campaign deal row");
    assert_eq!(deal_item["promo_available_units"], 3);
    assert_eq!(deal_item["promo_qty_limit"], 10);
    let best = deals.json["sections"]
        .as_array()
        .and_then(|sections| {
            sections
                .iter()
                .find(|section| section["id"] == "best_deals")
        })
        .expect("best deals");
    let best_item = best["items"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["sku"] == STACK))
        .expect("best deals row");
    assert_eq!(best_item["promo_available_units"], 3);

    // Checkout preview exposes the effective cap rather than raw remaining.
    let preview = post(
        &app,
        "/api/vault/checkout/preview",
        &cookie,
        json!({ "items": [{ "sku": STACK, "qty": 2 }] }),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    let line = &preview.json["lines"][0];
    assert_eq!(line["promo_id"], promo_id.as_str());
    assert_eq!(line["promo_available_units"], 3);
    assert_eq!(line["promo_qty_limit"], 10);
    assert_eq!(line["available"], 3);
    assert_eq!(line["valid"], true);

    // remaining < stock: effective is remaining.
    {
        let mut world = state.world.lock().await;
        world.vault.stock_units.insert(STACK.to_string(), 20);
        let promo = world
            .vault
            .promos
            .iter_mut()
            .find(|row| row.id == promo_id)
            .expect("promo record");
        promo.qty_limit = 5;
        promo.qty_sold = 0;
        world.revision = world.revision.saturating_add(1);
    }
    let detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(detail.json["promo_available_units"], 5);
    assert_eq!(detail.json["promo"]["remaining_qty"], 5);
    assert_eq!(detail.json["promo"]["promo_available_units"], 5);

    // Exhausted promo is inactive and no longer exposes a promo or effective units.
    {
        let mut world = state.world.lock().await;
        world.consume_vault_promo(&promo_id, 5);
        world.revision = world.revision.saturating_add(1);
    }
    let detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(detail.json["promo"], Value::Null);
    assert_eq!(detail.json["promo_available_units"], Value::Null);
    assert_eq!(detail.json["promo_purchase"], false);
    let history = get(&app, "/api/vault/promos?include_history=true").await;
    let exhausted = history.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["id"] == promo_id.as_str()))
        .expect("history row");
    assert_eq!(exhausted["active"], false);
    assert_eq!(exhausted["promo_available_units"], Value::Null);
}

#[tokio::test]
async fn vault_zero_promo_stock_and_expiry_clear_discounted_availability() {
    let (app, state) = test_app(814).await;
    let promo_id;
    {
        let mut world = state.world.lock().await;
        reset_vault_promos(&mut world);
        // Promo creation requires positive stock under the scarcity guard;
        // stock then drops to zero while the promo remains active.
        world.vault.stock_units.insert(STACK.to_string(), 1);
        promo_id = create_active_promo(&mut world, STACK, 10).id;
        world.vault.stock_units.insert(STACK.to_string(), 0);
        world.revision = world.revision.saturating_add(1);
    }
    let detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["promo_available_units"], 0);
    assert_eq!(detail.json["promo"]["promo_available_units"], 0);
    assert_eq!(detail.json["promo"]["remaining_qty"], 10);
    assert_eq!(detail.json["quote"]["promo_available_units"], 0);

    // Expired/future window is inactive at projected read time.
    {
        let mut world = state.world.lock().await;
        world.vault.stock_units.insert(STACK.to_string(), 4);
        let now = world.world_time_ms;
        let promo = world
            .vault
            .promos
            .iter_mut()
            .find(|row| row.id == promo_id)
            .expect("promo record");
        promo.start_at_ms = now + DAY;
        promo.end_at_ms = now + 2 * DAY;
        world.revision = world.revision.saturating_add(1);
    }
    let detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(detail.json["promo"], Value::Null);
    assert_eq!(detail.json["promo_available_units"], Value::Null);
    let active = get(&app, "/api/vault/promos").await;
    assert!(active.json["items"].as_array().is_some_and(Vec::is_empty));
    let history = get(&app, "/api/vault/promos?include_history=true").await;
    let row = history.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["id"] == promo_id.as_str()))
        .expect("future history row");
    assert_eq!(row["active"], false);
    assert_eq!(row["promo_available_units"], Value::Null);

    // A genuinely past-expired window is equally inactive across reads and
    // preview.
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        let promo = world
            .vault
            .promos
            .iter_mut()
            .find(|row| row.id == promo_id)
            .expect("promo record");
        promo.start_at_ms = now - 2 * DAY;
        promo.end_at_ms = now - DAY;
        promo.qty_limit = 10;
        promo.qty_sold = 0;
        world.revision = world.revision.saturating_add(1);
    }
    let detail = get(&app, &format!("/api/vault/items/{STACK}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["promo"], Value::Null);
    assert_eq!(detail.json["promo_available_units"], Value::Null);
    assert_eq!(detail.json["quote"]["promo"], Value::Null);
    assert_eq!(detail.json["quote"]["promo_available_units"], Value::Null);
    let active = get(&app, "/api/vault/promos").await;
    assert!(active.json["items"].as_array().is_some_and(Vec::is_empty));
    let history = get(&app, "/api/vault/promos?include_history=true").await;
    let row = history.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|row| row["id"] == promo_id.as_str()))
        .expect("past-expired history row");
    assert_eq!(row["active"], false);
    assert_eq!(row["promo_available_units"], Value::Null);
    let alice = create_profile(&app, "Past Promo Buyer", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let preview = post(
        &app,
        "/api/vault/checkout/preview",
        &cookie,
        json!({ "items": [{ "sku": STACK, "qty": 1 }] }),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    let line = &preview.json["lines"][0];
    assert_eq!(line["promo_id"], Value::Null);
    assert_eq!(line["promo_available_units"], Value::Null);
    assert_eq!(line["available"], 4);
    assert_eq!(line["valid"], true);
}

#[tokio::test]
async fn vault_detail_etag_cache_hit_and_changed_body_returns_fresh_response() {
    let (app, state) = test_app(816).await;
    let promo_id;
    {
        let mut world = state.world.lock().await;
        reset_vault_promos(&mut world);
        world.vault.stock_units.insert(STACK.to_string(), 5);
        promo_id = create_active_promo(&mut world, STACK, 10).id;
        world.revision = world.revision.saturating_add(1);
    }
    let uri = format!("/api/vault/items/{STACK}");
    let first = get(&app, &uri).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    assert_eq!(first.json["promo_available_units"], 5);
    assert_eq!(first.json["stock_units"], 5);
    assert_eq!(first.json["promo"]["remaining_qty"], 10);
    assert_eq!(first.json["quote"]["promo_available_units"], 5);
    let first_etag = etag_of(&first);
    let cached = get_with_headers(&app, &uri, &[("If-None-Match", &first_etag)]).await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);

    // Mutating the effective promo quantity changes the detail body/ETag.
    {
        let mut world = state.world.lock().await;
        let promo = world
            .vault
            .promos
            .iter_mut()
            .find(|row| row.id == promo_id)
            .expect("promo record");
        promo.qty_limit = 2;
        promo.qty_sold = 0;
        world.revision = world.revision.saturating_add(1);
    }
    let refreshed = get_with_headers(&app, &uri, &[("If-None-Match", &first_etag)]).await;
    assert_eq!(refreshed.status, StatusCode::OK, "{:?}", refreshed.json);
    assert_eq!(refreshed.json["promo_available_units"], 2);
    assert_eq!(refreshed.json["stock_units"], 5);
    assert_eq!(refreshed.json["promo"]["remaining_qty"], 2);
    assert_eq!(refreshed.json["quote"]["promo_available_units"], 2);
    let refreshed_etag = etag_of(&refreshed);
    assert_ne!(refreshed_etag, first_etag);
    let cached_again = get_with_headers(&app, &uri, &[("If-None-Match", &refreshed_etag)]).await;
    assert_eq!(cached_again.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn unique_instance_checkout_preview_reports_sku_level_effective_promo_units() {
    let (app, state) = test_app(817).await;
    let alice = create_profile(&app, "Unique Preview Buyer", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let locked_id;
    let available_id;
    let promo_id;
    let promo_qty_limit;
    let expected_sku_units;
    {
        let mut world = state.world.lock().await;
        reset_vault_promos(&mut world);
        let now = world.world_time_ms;
        let meta = world.catalog.sku(KNIFE).expect("knife meta").clone();
        let mut house_ids: Vec<String> = world
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == HOUSE_RETAIL_ACTOR
                    && instance.sku == KNIFE
                    && instance.unlock_at_ms.is_none_or(|unlock| unlock <= now)
                    && instance.escrow_order_id.is_none()
                    && instance.collateral_id.is_none()
            })
            .map(|instance| instance.id.clone())
            .collect();
        house_ids.sort();
        while house_ids.len() < 3 {
            let extra = world
                .mint_instance(
                    HOUSE_RETAIL_ACTOR,
                    KNIFE,
                    meta.min_float_micro.unwrap_or(0),
                    meta.wear.clone(),
                    meta.edition.clone(),
                    meta.seed_price_cents.max(1),
                    "vault_initial",
                    None,
                    None,
                )
                .expect("extra house knife");
            house_ids.push(extra);
            house_ids.sort();
        }
        let total = u64::try_from(house_ids.len()).expect("count");
        assert!(total >= 3);
        locked_id = house_ids[0].clone();
        available_id = house_ids[1].clone();
        let locked = world
            .inventory
            .instances
            .get_mut(&locked_id)
            .expect("house knife");
        locked.unlock_at_ms = Some(now + DAY);
        locked.lock_kind = Some(domain::enums::LockKind::Purchase);
        let promo = create_active_promo(&mut world, KNIFE, total + 5);
        promo_id = promo.id.clone();
        promo_qty_limit = promo.qty_limit;
        expected_sku_units = total - 1;
        assert!(expected_sku_units > 1);
        world
            .profile_mut(&alice)
            .expect("profile")
            .balances
            .vault_cents = 1_000_000;
        world.revision = world.revision.saturating_add(1);
    }
    let locked = post(
        &app,
        "/api/vault/checkout/preview",
        &cookie,
        json!({ "items": [{ "instance_id": locked_id, "qty": 1 }] }),
    )
    .await;
    assert_eq!(locked.status, StatusCode::OK, "{:?}", locked.json);
    let line = &locked.json["lines"][0];
    assert_eq!(line["kind"], "instance");
    assert_eq!(line["available"], 0);
    assert_eq!(line["valid"], false);
    assert_eq!(line["reason"], "instance_unavailable");
    assert_eq!(line["promo_id"], promo_id.as_str());
    assert_eq!(line["promo_available_units"], expected_sku_units);
    assert_eq!(line["promo_qty_limit"], promo_qty_limit);

    let available = post(
        &app,
        "/api/vault/checkout/preview",
        &cookie,
        json!({ "items": [{ "instance_id": available_id, "qty": 1 }] }),
    )
    .await;
    assert_eq!(available.status, StatusCode::OK, "{:?}", available.json);
    let line = &available.json["lines"][0];
    assert_eq!(line["kind"], "instance");
    assert_eq!(line["available"], 1);
    assert_eq!(line["valid"], true);
    assert_eq!(line["reason"], Value::Null);
    assert_eq!(line["promo_id"], promo_id.as_str());
    assert_eq!(line["promo_available_units"], expected_sku_units);
    assert_eq!(line["promo_qty_limit"], promo_qty_limit);
}

#[tokio::test]
async fn unique_effective_promo_units_and_keys_exclude_non_purchasable_slots() {
    let (app, state) = test_app(815).await;
    let expected_after_lock;
    {
        let mut world = state.world.lock().await;
        reset_vault_promos(&mut world);
        let now = world.world_time_ms;
        let offers = world.vault_available_offer_instances(KNIFE);
        let total = u64::try_from(offers.len()).expect("count");
        assert!(total >= 1, "fixture needs available knife offers");
        let first_id = offers[0].id.clone();
        let first = world
            .inventory
            .instances
            .get_mut(&first_id)
            .expect("house knife instance");
        first.unlock_at_ms = Some(now + DAY);
        expected_after_lock = total - 1;
        create_active_promo(&mut world, KNIFE, total + 5);

        // Legacy non-tradable key promo must be ignored by every read model.
        world.vault.promos.push(Promo {
            id: "promo_legacy_key".to_string(),
            kind: "scheduled".to_string(),
            sku: KEY.to_string(),
            discount_bps: 5_000,
            qty_limit: 10,
            qty_sold: 0,
            start_at_ms: now,
            end_at_ms: now + DAY,
            created_at_ms: now,
            campaign_id: None,
            campaign_kind: None,
        });
        world.revision = world.revision.saturating_add(1);
    }
    let knife_detail = get(&app, &format!("/api/vault/items/{KNIFE}")).await;
    assert_eq!(knife_detail.status, StatusCode::OK);
    assert_eq!(
        knife_detail.json["promo_available_units"].as_u64(),
        Some(expected_after_lock)
    );
    assert_eq!(
        knife_detail.json["promo"]["promo_available_units"].as_u64(),
        Some(expected_after_lock)
    );
    assert!(
        knife_detail.json["promo"]["remaining_qty"]
            .as_u64()
            .unwrap_or(0)
            > expected_after_lock
    );

    let key_list = get(&app, "/api/vault/items?search=key-1385_stack&per_page=10").await;
    assert_eq!(key_list.status, StatusCode::OK);
    let key_item = find_item(&key_list.json, KEY);
    assert_eq!(key_item["tradable"], false);
    assert_eq!(key_item["promo"], Value::Null);
    assert_eq!(key_item["promo_available_units"], Value::Null);
    assert_eq!(key_item["promo_purchase"], false);
    let promos = get(&app, "/api/vault/promos?include_history=true").await;
    assert!(
        promos.json["items"]
            .as_array()
            .is_some_and(|items| items.iter().all(|row| row["sku"] != KEY))
    );
    let deals = get(&app, "/api/vault/deals?limit=20").await;
    assert!(
        deals.json["sections"]
            .as_array()
            .is_some_and(|sections| sections.iter().all(|section| {
                section["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().all(|row| row["sku"] != KEY))
            }))
    );
}
