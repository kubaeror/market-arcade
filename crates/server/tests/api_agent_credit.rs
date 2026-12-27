//! Task T13 HTTP tests: session-scoped interbank offer/draw/repay routes,
//! disabled-config no-delta and conservation.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use domain::enums::Wallet;
use engine::economy::{ExternalFundingKind, fund_external_contribution, money_supply};
use serde_json::json;

async fn get_with_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

async fn post_with_cookie(
    app: &Router,
    uri: &str,
    cookie: &str,
    body: serde_json::Value,
) -> TestResponse {
    send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await
}

#[tokio::test]
async fn interbank_disabled_returns_conflict_and_no_state_delta() {
    let (app, state) = test_app(131).await;
    let lender = create_profile(&app, "Lender", "standard").await;
    let (cookie, _) = select_profile(&app, &lender, false).await;
    let before = {
        let world = state.world.lock().await;
        (world.clone(), money_supply(&world))
    };
    let response = post_with_cookie(
        &app,
        "/api/credit/interbank/offer",
        &cookie,
        json!({"amount_cents": 10_000, "daily_rate_bps": 100, "tenor_days": 7}),
    )
    .await;
    assert_eq!(response.status, StatusCode::CONFLICT, "{:?}", response.json);
    assert_eq!(response.json["error"]["code"], "interbank_disabled");
    let after = {
        let world = state.world.lock().await;
        (world.clone(), money_supply(&world))
    };
    assert_eq!(after.0, before.0);
    assert_eq!(after.1, before.1);
}

#[tokio::test]
async fn interbank_offer_draw_repay_api_is_session_scoped_and_conserved() {
    let (app, state) = test_app(132).await;
    let lender = create_profile(&app, "Lender", "standard").await;
    let borrower = create_profile(&app, "Borrower", "standard").await;
    {
        let mut world = state.world.lock().await;
        let cfg = &mut world.rules.credit.interbank;
        cfg.enabled = true;
        cfg.require_collateral = false;
        cfg.min_daily_rate_bps = 10;
        cfg.max_daily_rate_bps = 1_000;
        cfg.max_risk_premium_bps = 0;
        cfg.min_principal_cents = 1_000;
        cfg.max_principal_cents = 100_000;
        cfg.max_tenor_days = 30;
        let wt = world.world_time_ms;
        fund_external_contribution(
            &mut world,
            &lender,
            Wallet::Vault,
            500_000,
            ExternalFundingKind::ExternalTopUp,
            None,
            "test lender funding",
            wt,
        )
        .expect("fund lender");
    }
    let (lender_cookie, _) = select_profile(&app, &lender, false).await;
    let offer_response = post_with_cookie(
        &app,
        "/api/credit/interbank/offer",
        &lender_cookie,
        json!({"amount_cents": 100_000, "daily_rate_bps": 100, "tenor_days": 10}),
    )
    .await;
    assert_eq!(
        offer_response.status,
        StatusCode::OK,
        "{:?}",
        offer_response.json
    );
    let offer_id = offer_response.json["offer"]["id"]
        .as_str()
        .expect("offer id")
        .to_string();
    assert_eq!(offer_response.json["offer"]["lender_label"], "Lender");

    let (borrower_cookie, _) = select_profile(&app, &borrower, true).await;
    // Reading is scoped to the session; offers are visible and no raw private
    // data leaks.
    let view = get_with_cookie(&app, "/api/credit/interbank", &borrower_cookie).await;
    assert_eq!(view.status, StatusCode::OK, "{:?}", view.json);
    assert_eq!(view.json["interbank"]["enabled"], true);
    assert_eq!(
        view.json["interbank"]["offers"].as_array().map(Vec::len),
        Some(1)
    );
    let draw_response = post_with_cookie(
        &app,
        "/api/credit/interbank/draw",
        &borrower_cookie,
        json!({"offer_id": offer_id, "principal_cents": 25_000}),
    )
    .await;
    assert_eq!(
        draw_response.status,
        StatusCode::OK,
        "{:?}",
        draw_response.json
    );
    let loan_id = draw_response.json["loan"]["id"]
        .as_str()
        .expect("loan id")
        .to_string();
    assert_eq!(draw_response.json["loan"]["principal_cents"], 25_000);
    assert_eq!(draw_response.json["loan"]["borrower_label"], "Borrower");
    let (engine_supply, conservation_residual) = {
        let world = state.world.lock().await;
        let snapshot = money_supply(&world);
        (snapshot.total_cents, snapshot.conservation_residual_cents)
    };
    assert_eq!(conservation_residual, 0);

    let repay_response = post_with_cookie(
        &app,
        "/api/credit/interbank/repay",
        &borrower_cookie,
        json!({"loan_id": loan_id}),
    )
    .await;
    assert_eq!(
        repay_response.status,
        StatusCode::OK,
        "{:?}",
        repay_response.json
    );
    assert_eq!(repay_response.json["loan"]["status"], "repaid");
    let after_supply = {
        let world = state.world.lock().await;
        money_supply(&world)
    };
    assert_eq!(after_supply.total_cents, engine_supply);
    assert_eq!(after_supply.conservation_residual_cents, 0);
    // Unauthenticated access is rejected.
    let unauth = send_json(&app, Method::GET, "/api/credit/interbank", &[], None).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
}
