//! Phase E1 server read-model and endpoint alignment tests for
//! platform-scoped trade locks: per-platform DTO flags, same-platform Market
//! relisting, cross-platform Market/Platform2 enforcement and Vault buyback
//! same-platform acceptance.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use domain::enums::{LockKind, LockScope};
use engine::vault::IntakeState;
use serde_json::{Value, json};
use server::state::AppState;

const STICKER: &str = "sticker-34_stack";
const OTHER_STICKER: &str = "sticker-103_stack";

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

fn open_buyback_capacity(state: &AppState, world: &mut engine::world::World, sku: &str) {
    let _ = state;
    world.vault.stock_units.insert(sku.to_string(), 0);
    if let Some(sku_state) = world.vault.skus.get_mut(sku) {
        sku_state.intake_state = IntakeState::Open;
        sku_state.state_since_ms = world.world_time_ms;
    }
    let category = world
        .catalog
        .sku(sku)
        .map(|meta| meta.category.clone())
        .unwrap_or_default();
    let _ = world.refresh_vault_category_state(&category);
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
}

#[tokio::test]
async fn inventory_dto_exposes_per_platform_lock_flags_and_same_platform_routes() {
    let (app, state) = test_app(91).await;
    let profile = create_profile(&app, "PlatformTrader", "standard").await;
    let (cookie, _) = select_profile(&app, &profile, false).await;
    {
        let mut world = state.world.lock().await;
        world
            .profile_mut(&profile)
            .expect("profile")
            .balances
            .market_cents = 1_000_000;
        let unlock = world.world_time_ms + 600_000;
        // Platform 2 acquisition: blocks Market only.
        world
            .mint_stack_scoped(
                &profile,
                STICKER,
                2,
                200,
                "vault",
                Some(unlock),
                Some(LockKind::Purchase),
                LockScope::Market,
            )
            .expect("market-locked stack");
        // Market acquisition: blocks Platform 2 only.
        world
            .mint_stack_scoped(
                &profile,
                OTHER_STICKER,
                2,
                200,
                "market",
                Some(unlock),
                Some(LockKind::Purchase),
                LockScope::NonMarket,
            )
            .expect("platform2-locked stack");
        // Legacy lock without explicit scope defaults to Both.
        world
            .mint_stack(
                &profile,
                "sticker-31_stack",
                1,
                100,
                "test",
                Some(unlock),
                Some(LockKind::Purchase),
            )
            .expect("legacy locked stack");
        open_buyback_capacity(&state, &mut world, STICKER);
        open_buyback_capacity(&state, &mut world, OTHER_STICKER);
    }

    let inventory = get(&app, "/api/inventory?per_page=100", Some(&cookie)).await;
    assert_eq!(inventory.status, StatusCode::OK);
    let rows = inventory.json["items"].as_array().expect("items");
    let market_locked = rows
        .iter()
        .find(|row| row["sku"] == STICKER && row["kind"] == "stack")
        .expect("STICKER row");
    assert_eq!(market_locked["lock_scope"], "market");
    assert_eq!(market_locked["locked_market"], true);
    assert_eq!(market_locked["locked_non_market"], false);
    assert_eq!(market_locked["locked"], true, "legacy locked stays active");
    let platform_locked = rows
        .iter()
        .find(|row| row["sku"] == OTHER_STICKER && row["kind"] == "stack")
        .expect("OTHER_STICKER row");
    assert_eq!(platform_locked["lock_scope"], "non_market");
    assert_eq!(platform_locked["locked_market"], false);
    assert_eq!(platform_locked["locked_non_market"], true);
    let legacy_locked = rows
        .iter()
        .find(|row| row["sku"] == "sticker-31_stack" && row["kind"] == "stack")
        .expect("legacy row");
    assert_eq!(legacy_locked["lock_scope"], "both");
    assert_eq!(legacy_locked["locked_market"], true);
    assert_eq!(legacy_locked["locked_non_market"], true);
    // Legacy derived status and `status=` filter keep any-active-lock
    // semantics; per-platform venue actions use locked_market/non_market.
    assert_eq!(market_locked["status"], "locked");
    assert_eq!(platform_locked["status"], "locked");
    assert_eq!(legacy_locked["status"], "locked");
    let available_only = get(&app, "/api/inventory?status=available", Some(&cookie)).await;
    assert_eq!(available_only.status, StatusCode::OK);
    assert_eq!(available_only.json["total"], 0);
    let locked_only = get(&app, "/api/inventory?status=locked", Some(&cookie)).await;
    assert_eq!(locked_only.status, StatusCode::OK);
    assert_eq!(locked_only.json["total"], 3);

    // Platform2-locked item cannot be listed on Market until expiry.
    let blocked = post(
        &app,
        "/api/market/orders",
        Some(&cookie),
        json!({ "kind": "limit", "side": "sell", "sku": STICKER, "price_cents": 200, "qty": 1 }),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::BAD_REQUEST);
    assert_eq!(blocked.json["error"]["code"], "item_locked");
    assert_eq!(blocked.json["error"]["lock_scope"], "market");
    // ...but the same item is accepted by Vault buyback (same platform).
    let buyback_allowed = post(
        &app,
        "/api/vault/buyback/preview",
        Some(&cookie),
        json!({ "items": [{ "sku": STICKER, "qty": 1 }] }),
    )
    .await;
    assert_eq!(
        buyback_allowed.status,
        StatusCode::OK,
        "{}",
        buyback_allowed.json
    );

    // Market-locked item can be listed on Market (same platform) separately.
    let listed = post(
        &app,
        "/api/market/orders",
        Some(&cookie),
        json!({ "kind": "limit", "side": "sell", "sku": OTHER_STICKER, "price_cents": 100_000, "qty": 1 }),
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.json);
    assert_eq!(listed.json["order"]["status"], "open");
    // ...but Platform 2 buyback rejects it while locked for Platform 2
    // (the other unit remains in inventory; one unit is in Market escrow).
    let buyback_blocked = post(
        &app,
        "/api/vault/buyback/preview",
        Some(&cookie),
        json!({ "items": [{ "sku": OTHER_STICKER, "qty": 1 }] }),
    )
    .await;
    assert_eq!(buyback_blocked.status, StatusCode::BAD_REQUEST);
    assert_eq!(buyback_blocked.json["error"]["code"], "item_locked");
    assert_eq!(buyback_blocked.json["error"]["lock_scope"], "non_market");
    let legacy_blocked = post(
        &app,
        "/api/vault/buyback/preview",
        Some(&cookie),
        json!({ "items": [{ "sku": "sticker-31_stack", "qty": 1 }] }),
    )
    .await;
    assert_eq!(legacy_blocked.status, StatusCode::BAD_REQUEST);
    assert_eq!(legacy_blocked.json["error"]["code"], "item_locked");
    assert_eq!(legacy_blocked.json["error"]["lock_scope"], "both");

    // Trade read model exposes the same per-platform lock fields; legacy
    // `locked` stays Platform 2 (NonMarket) semantics.
    let trade_locked = get(
        &app,
        "/api/exchange/trade/items?lock=locked&per_page=60",
        None,
    )
    .await;
    assert_eq!(trade_locked.status, StatusCode::OK);
    let trade_rows = trade_locked.json["items"].as_array().expect("trade items");
    assert!(!trade_rows.is_empty());
    for row in trade_rows {
        assert_eq!(row["locked"], true);
        assert_eq!(row["locked_non_market"], true);
        assert!(row["lock_scope"].is_string());
        assert!(row["locked_market"].is_boolean());
        assert!(row["lock_kind"].is_string() || row["lock_kind"].is_null());
    }
}

#[tokio::test]
async fn lock_expiry_notifications_expose_platform_scope_and_copy() {
    let (app, state) = test_app(92).await;
    let profile = create_profile(&app, "NotifyPlatform", "standard").await;
    let (cookie, _) = select_profile(&app, &profile, false).await;
    let unlock;
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        unlock = now + 1_000;
        for (sku, scope) in [
            (STICKER, LockScope::Market),
            (OTHER_STICKER, LockScope::NonMarket),
            ("sticker-31_stack", LockScope::Both),
        ] {
            world
                .mint_stack_scoped(
                    &profile,
                    sku,
                    1,
                    100,
                    "test",
                    Some(unlock),
                    Some(LockKind::Purchase),
                    scope,
                )
                .expect("mint scoped stack");
        }
        world.world_time_ms = unlock + 1;
        assert_eq!(world.sweep_trade_lock_notifications(unlock + 1), 3);
    }
    let me = get(&app, "/api/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    let notes = me.json["recent_notifications"]
        .as_array()
        .expect("notifications");
    for (sku, scope, title, destination) in [
        (
            STICKER,
            "market",
            "Market lock expired",
            "available on Market.",
        ),
        (
            OTHER_STICKER,
            "non_market",
            "Vault/Trade lock expired",
            "available on Vault/Trade.",
        ),
        (
            "sticker-31_stack",
            "both",
            "Trade lock expired",
            "available on Market and Vault/Trade.",
        ),
    ] {
        let note = notes
            .iter()
            .find(|note| {
                note["kind"] == "trade_lock_expired"
                    && note["message"]
                        .as_str()
                        .is_some_and(|message| message.contains(sku))
            })
            .unwrap_or_else(|| panic!("missing notification for {sku}"));
        assert_eq!(note["lock_scope"], scope);
        assert_eq!(note["title"], title);
        assert!(
            note["message"]
                .as_str()
                .is_some_and(|message| message.contains(destination)),
            "unexpected notification message: {}",
            note["message"]
        );
    }
}
