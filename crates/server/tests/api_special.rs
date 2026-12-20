#![allow(clippy::too_many_lines)]

//! Task 10 HTTP integration tests: predictions, credit/Lombard and office
//! routes with structured errors, DTO docs and end-to-end flows.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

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

async fn get(app: &Router, uri: &str) -> TestResponse {
    send(app, Method::GET, uri, None, None).await
}

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send(app, Method::GET, uri, Some(cookie), None).await
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    send(app, Method::POST, uri, cookie, Some(body)).await
}

async fn put(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send(app, Method::PUT, uri, Some(cookie), Some(body)).await
}

#[tokio::test]
async fn predictions_http_create_trade_resolve_caps_errors_and_net_worth() {
    let (app, state) = test_app(71).await;
    let alice = create_profile(&app, "Predictor", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    // Advance one tick so deterministic prediction markets exist.
    {
        let mut world = state.world.lock().await;
        world.advance_ticks(1);
    }
    let listed = get(&app, "/api/predictions").await;
    assert_eq!(listed.status, StatusCode::OK);
    let items = listed.json["items"].as_array().expect("items");
    assert!((3..=6).contains(&items.len()));
    assert!(listed.json["config"]["fee_bps"].is_number());
    let market_id = items[0]["market_id"]
        .as_str()
        .expect("market id")
        .to_string();
    let detail = get(&app, &format!("/api/predictions/{market_id}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["market_id"], market_id);
    assert!(detail.json["price_yes_cents"].as_i64().unwrap_or(0) >= 1);
    let missing = get(&app, "/api/predictions/nope").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "prediction_market_not_found");

    let unauth = post(
        &app,
        "/api/predictions/trade/preview",
        None,
        json!({"market_id": market_id, "side": "yes", "action": "buy", "amount_cents": 1000}),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    let preview = post(
        &app,
        "/api/predictions/trade/preview",
        Some(&cookie),
        json!({"market_id": market_id, "side": "yes", "action": "buy", "amount_cents": 1000}),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["preview"]["fee_cents"], 10);
    assert_eq!(preview.json["preview"]["total_debit_cents"], 1010);
    let me_before = get_cookie(&app, "/api/me", &cookie).await;
    let vault_before = me_before.json["balances"]["vault_cents"]
        .as_i64()
        .unwrap_or(0);
    let ext_before = me_before.json["external_inflow_cents"]
        .as_i64()
        .unwrap_or(0);
    let trade = post(
        &app,
        "/api/predictions/trade",
        Some(&cookie),
        json!({"market_id": market_id, "side": "yes", "action": "buy", "amount_cents": 1000}),
    )
    .await;
    assert_eq!(trade.status, StatusCode::OK, "{:?}", trade.json);
    assert_eq!(trade.json["result"]["preview"]["total_debit_cents"], 1010);
    let me_after = get_cookie(&app, "/api/me", &cookie).await;
    assert_eq!(
        me_after.json["balances"]["vault_cents"]
            .as_i64()
            .unwrap_or(0),
        vault_before - 1010
    );
    assert!(
        me_after.json["net_worth_cents"].as_i64().unwrap_or(0)
            <= me_before.json["net_worth_cents"].as_i64().unwrap_or(0)
    );
    assert_eq!(
        me_after.json["external_inflow_cents"].as_i64().unwrap_or(0),
        ext_before
    );
    let positions = get_cookie(&app, "/api/predictions/positions", &cookie).await;
    assert_eq!(positions.status, StatusCode::OK);
    assert_eq!(positions.json["total"], 1);
    let shares = positions.json["items"][0]["shares_micro"]
        .as_u64()
        .expect("shares");
    assert!(shares > 0);

    // Overselling shares returns structured `insufficient_shares`.
    let over = post(
        &app,
        "/api/predictions/trade",
        Some(&cookie),
        json!({"market_id": market_id, "side": "yes", "action": "sell", "shares_micro": shares + 1}),
    )
    .await;
    assert_eq!(over.status, StatusCode::BAD_REQUEST);
    assert_eq!(over.json["error"]["code"], "insufficient_shares");

    // Sell works and zeroes the position.
    let sell = post(
        &app,
        "/api/predictions/trade",
        Some(&cookie),
        json!({"market_id": market_id, "side": "yes", "action": "sell", "sell_all": true}),
    )
    .await;
    assert_eq!(sell.status, StatusCode::OK, "{:?}", sell.json);
    let positions = get_cookie(&app, "/api/predictions/positions", &cookie).await;
    assert_eq!(positions.json["total"], 0);

    // Force a deterministic winning resolution through the tick hook.
    let (sku, reference) = {
        let world = state.world.lock().await;
        let sku = world.market.seeds.keys().next().cloned().expect("sku");
        let reference = world
            .quote(&sku, None)
            .expect("quote")
            .reference_price_cents;
        (sku, reference)
    };
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let now = world.world_time_ms;
        let market = world
            .predictions
            .markets
            .get_mut(&market_id)
            .expect("market");
        market.resolve_kind = "reference_price_above".to_string();
        market.params = engine::predictions::PredictionResolveParams {
            sku: Some(sku),
            threshold_cents: Some((reference - 10).max(1)),
            ..Default::default()
        };
        market.close_at_ms = now;
        market.resolve_at_ms = now.saturating_add(tick_ms);
        world.advance_ticks(2);
    }
    let resolved = get(&app, &format!("/api/predictions/{market_id}")).await;
    assert_eq!(resolved.status, StatusCode::OK);
    assert_eq!(resolved.json["status"], "resolved");
    let history = get(&app, &format!("/api/predictions/{market_id}/history")).await;
    assert_eq!(history.status, StatusCode::OK);
    assert!(
        history.json["price_history"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );
    assert!(
        history.json["tape"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );
    // Trading after resolve is blocked with structured `market_closed`.
    let closed = post(
        &app,
        "/api/predictions/trade/preview",
        Some(&cookie),
        json!({"market_id": market_id, "side": "yes", "action": "buy", "amount_cents": 100}),
    )
    .await;
    assert_eq!(closed.status, StatusCode::CONFLICT);
    assert_eq!(closed.json["error"]["code"], "market_closed");
}

#[tokio::test]
async fn credit_http_flow_collateral_borrow_repay_and_errors() {
    let (app, state) = test_app(72).await;
    let alice = create_profile(&app, "Borrower", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let (instance, stack_id, stack_sku) = {
        let mut world = state.world.lock().await;
        let unique = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("unique sku");
        let stack_sku = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| meta.stackable)
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("stack sku");
        let instance = world
            .mint_instance(
                &alice, &unique, 100_000, None, None, 5_000, "test", None, None,
            )
            .expect("instance");
        let stack_id = world
            .mint_stack(&alice, &stack_sku, 5, 500, "test", None, None)
            .expect("stack");
        (instance, stack_id, stack_sku)
    };
    let summary = get_cookie(&app, "/api/credit", &cookie).await;
    assert_eq!(summary.status, StatusCode::OK);
    assert_eq!(summary.json["summary"]["collateral_value_cents"], 0);
    let rates = get(&app, "/api/credit/rates").await;
    assert_eq!(rates.status, StatusCode::OK);
    assert_eq!(rates.json["max_ltv_bps"], 5_000);
    let no_loan = get_cookie(&app, "/api/credit/loan", &cookie).await;
    assert_eq!(no_loan.json["loan"], Value::Null);

    let add = post(
        &app,
        "/api/credit/collateral/add",
        Some(&cookie),
        json!({"instance_ids": [instance], "stacks": [{"sku": stack_sku, "qty": 5}]}),
    )
    .await;
    assert_eq!(add.status, StatusCode::OK, "{:?}", add.json);
    let collateral_value = add.json["collateral"]["collateral_value_cents"]
        .as_i64()
        .unwrap_or(0);
    assert!(collateral_value > 0);
    let limit = get_cookie(&app, "/api/credit/limit", &cookie).await;
    let credit_limit = limit.json["credit_limit_cents"].as_i64().unwrap_or(0);
    assert!(credit_limit > 0);
    let preview = post(
        &app,
        "/api/credit/preview",
        Some(&cookie),
        json!({"action": "borrow", "principal_cents": credit_limit / 2}),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["preview"]["executable"], true);
    // LTV exceeded.
    let too_much = post(
        &app,
        "/api/credit/borrow",
        Some(&cookie),
        json!({"principal_cents": credit_limit + 1}),
    )
    .await;
    assert_eq!(too_much.status, StatusCode::CONFLICT);
    assert_eq!(too_much.json["error"]["code"], "ltv_exceeded");

    let principal = credit_limit / 2;
    let borrowed = post(
        &app,
        "/api/credit/borrow",
        Some(&cookie),
        json!({"principal_cents": principal}),
    )
    .await;
    assert_eq!(borrowed.status, StatusCode::OK, "{:?}", borrowed.json);
    assert_eq!(
        borrowed.json["borrowed"]["loan"]["principal_cents"],
        principal
    );
    let loan = get_cookie(&app, "/api/credit/loan", &cookie).await;
    assert_eq!(loan.json["loan"]["debt_cents"], principal);
    let me = get_cookie(&app, "/api/me", &cookie).await;
    assert_eq!(me.json["debt_cents"], principal);
    // Second loan rejected.
    let again = post(
        &app,
        "/api/credit/borrow",
        Some(&cookie),
        json!({"principal_cents": 100}),
    )
    .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.json["error"]["code"], "credit_loan_exists");
    // Collateral locked everywhere (market preview here).
    let locked = post(
        &app,
        "/api/market/orders/preview",
        Some(&cookie),
        json!({
            "kind": "limit",
            "side": "sell",
            "sku": state.world.lock().await.inventory.instances[&instance].sku.clone(),
            "price_cents": 100_000,
            "qty": 1,
            "instance_ids": [instance]
        }),
    )
    .await;
    assert_eq!(locked.status, StatusCode::CONFLICT);
    assert_eq!(locked.json["error"]["code"], "collateral_locked");
    // Repay full and verify collateral release.
    let repaid = post(
        &app,
        "/api/credit/repay",
        Some(&cookie),
        json!({"amount_cents": null}),
    )
    .await;
    assert_eq!(repaid.status, StatusCode::OK, "{:?}", repaid.json);
    assert_eq!(repaid.json["repaid"]["loan_closed"], true);
    let loan = get_cookie(&app, "/api/credit/loan", &cookie).await;
    assert_eq!(loan.json["loan"], Value::Null);
    let history = get_cookie(&app, "/api/credit/history", &cookie).await;
    assert_eq!(history.status, StatusCode::OK);
    assert!(history.json["total"].as_u64().unwrap_or(0) >= 3);
    let collateral = get_cookie(&app, "/api/credit/collateral", &cookie).await;
    assert_eq!(
        collateral.json["collateral"].as_array().map(Vec::len),
        Some(0)
    );
    let _ = stack_id;
}

#[tokio::test]
async fn office_http_layout_unlocks_display_guestbook_public_and_privacy() {
    let (app, state) = test_app(73).await;
    let alice = create_profile(&app, "Office Alice", "standard").await;
    let bob = create_profile(&app, "Office Bob", "standard").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let office = get_cookie(&app, "/api/office", &alice_cookie).await;
    assert_eq!(office.status, StatusCode::OK);
    let view = office.json["office"].clone();
    assert_eq!(view["theme"], "theme_default");
    let mut layout = json!({
        "theme": view["theme"],
        "furniture": view["furniture"],
        "wall": view["wall"],
        "floor": view["floor"],
        "trophies": view["trophies"],
        "display": view["display"],
    });
    // Locked theme rejected.
    layout["theme"] = json!("theme_architect");
    let locked = put(&app, "/api/office/layout", &alice_cookie, layout.clone()).await;
    assert_eq!(locked.status, StatusCode::CONFLICT);
    assert_eq!(locked.json["error"]["code"], "office_item_locked");
    // Declare path -> unlocked and persists.
    {
        let mut world = state.world.lock().await;
        world
            .ensure_progression_mut(&alice)
            .expect("progression")
            .active_path = Some("architect".to_string());
    }
    let saved = put(&app, "/api/office/layout", &alice_cookie, layout.clone()).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json);
    assert_eq!(saved.json["layout"]["theme"], "theme_architect");
    // Display owned inventory item.
    let (instance, sku) = {
        let mut world = state.world.lock().await;
        let sku = world
            .catalog
            .skus
            .iter()
            .find(|(_, meta)| !meta.stackable)
            .map(|(sku, _)| sku.clone())
            .expect("sku");
        let instance = world
            .mint_instance(&alice, &sku, 100_000, None, None, 5_000, "test", None, None)
            .expect("instance");
        (instance, sku)
    };
    layout["display"][0] = json!({"kind": "instance", "id": instance, "sku": sku});
    let saved = put(&app, "/api/office/layout", &alice_cookie, layout.clone()).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json);
    // Not-owned item rejected.
    let mut bad = layout.clone();
    bad["display"][1] = json!({"kind": "instance", "id": "inst_missing", "sku": sku});
    let bad_res = put(&app, "/api/office/layout", &alice_cookie, bad).await;
    assert_eq!(bad_res.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_res.json["error"]["code"], "office_item_not_owned");
    // Refresh guestbook.
    let notes = post(
        &app,
        "/api/office/refresh-guestbook",
        Some(&alice_cookie),
        json!({}),
    )
    .await;
    assert_eq!(notes.status, StatusCode::OK);
    assert!(
        notes.json["new_notes"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );
    // Public view works without auth and leaks no private/economic data.
    let public = get(&app, &format!("/api/office/public/{alice}")).await;
    assert_eq!(public.status, StatusCode::OK);
    assert_eq!(public.json["profile_id"], alice);
    assert_eq!(
        public.json["display_items"].as_array().map(Vec::len),
        Some(1)
    );
    let text = public.json.to_string();
    for forbidden in ["balances", "vault_cents", "market_cents", "quiet", "ledger"] {
        assert!(!text.contains(forbidden));
    }
    // Bob visits Alice's office (cosmetic visits counter).
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let visit = post(
        &app,
        "/api/office/visit",
        Some(&bob_cookie),
        json!({"profile_id": alice}),
    )
    .await;
    assert_eq!(visit.status, StatusCode::OK);
    assert_eq!(visit.json["visits"], 1);
    let unauth = post(
        &app,
        "/api/office/visit",
        None,
        json!({"profile_id": alice}),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn credit_get_views_are_pure_and_do_not_mutate_world_or_revision() {
    let (app, state) = test_app(74).await;
    let alice = create_profile(&app, "Pure Reader", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let instance = {
        let mut world = state.world.lock().await;
        let unique = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("unique sku");
        world
            .mint_instance(
                &alice, &unique, 100_000, None, None, 5_000, "test", None, None,
            )
            .expect("instance")
    };
    let add = post(
        &app,
        "/api/credit/collateral/add",
        Some(&cookie),
        json!({"instance_ids": [instance], "stacks": []}),
    )
    .await;
    assert_eq!(add.status, StatusCode::OK, "{:?}", add.json);
    let limit = get_cookie(&app, "/api/credit/limit", &cookie).await;
    let credit_limit = limit.json["credit_limit_cents"].as_i64().unwrap_or(0);
    let principal = (credit_limit / 2).max(1);
    let borrowed = post(
        &app,
        "/api/credit/borrow",
        Some(&cookie),
        json!({"principal_cents": principal}),
    )
    .await;
    assert_eq!(borrowed.status, StatusCode::OK, "{:?}", borrowed.json);
    let revision_before = {
        let mut world = state.world.lock().await;
        // Simulate pending (not yet accrued) interest since the last tick.
        let world_time = world.world_time_ms;
        let loan = world
            .credit
            .accounts
            .get_mut(&alice)
            .and_then(|account| account.loan.as_mut())
            .expect("loan");
        loan.last_accrual_ms = world_time.saturating_sub(86_400_000);
        if let Some(profile) = world.profile_mut(&alice) {
            profile.debt_cents = principal;
        }
        world.revision
    };
    let snapshot_before = {
        let world = state.world.lock().await;
        world.to_snapshot_value().expect("snapshot")
    };
    for uri in [
        "/api/credit",
        "/api/credit/limit",
        "/api/credit/loan",
        "/api/credit/collateral",
        "/api/credit/history",
    ] {
        let response = get_cookie(&app, uri, &cookie).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{uri}: {:?}",
            response.json
        );
    }
    let loan_view = get_cookie(&app, "/api/credit/loan", &cookie).await;
    let shown_debt = loan_view.json["loan"]["debt_cents"].as_i64().unwrap_or(0);
    assert!(
        shown_debt > principal,
        "pure GET should compute pending interest ({shown_debt} vs {principal})"
    );
    {
        let world = state.world.lock().await;
        assert_eq!(
            world.revision, revision_before,
            "GET must not bump revision"
        );
        assert_eq!(
            world.to_snapshot_value().expect("snapshot after"),
            snapshot_before,
            "GET must not mutate world snapshot"
        );
        assert_eq!(
            world.profile(&alice).expect("profile").debt_cents,
            principal,
            "GET must not persist accrued debt"
        );
    }
}
