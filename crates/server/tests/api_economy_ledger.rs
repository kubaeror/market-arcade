//! Task T14 HTTP tests: profile-scoped `/api/me/economy/ledger` and
//! operator-auth `/api/operator/economy/ledger` pagination, filtering,
//! redaction and auth boundaries.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    OPERATOR_KEY, TestResponse, bearer, create_profile, select_profile, send_json, test_app,
};
use domain::enums::Wallet;
use engine::economy::{ExternalFundingKind, fund_external_contribution, post_transfer};
use engine::ledger::LedgerKind;

async fn get(app: &Router, uri: &str, headers: &[(&str, &str)]) -> TestResponse {
    send_json(app, Method::GET, uri, headers, None).await
}

#[tokio::test]
async fn profile_ledger_requires_session_is_scoped_redacted_and_paginated() {
    let (app, state) = test_app(141).await;
    let alice = create_profile(&app, "Alice Ledger", "standard").await;
    let bob = create_profile(&app, "Bob Secret", "standard").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        let wt = world.world_time_ms;
        fund_external_contribution(
            &mut world,
            &alice,
            Wallet::Vault,
            50_000,
            ExternalFundingKind::ExternalTopUp,
            None,
            "test ledger funding",
            wt,
        )
        .expect("fund alice");
        for index in 0..4 {
            post_transfer(
                &mut world,
                &alice,
                &bob,
                Wallet::Vault,
                1_000 + index * 100,
                LedgerKind::ExchangeSettlement,
                Some(format!("test_ref_{index}")),
                "ledger pagination test",
                wt,
            )
            .expect("alice -> bob");
        }
        post_transfer(
            &mut world,
            &bob,
            &alice,
            Wallet::Vault,
            500,
            LedgerKind::ExternalFlow,
            Some("bob_ref".to_string()),
            "bob -> alice",
            wt,
        )
        .expect("bob -> alice");
    }
    let unauth = get(&app, "/api/me/economy/ledger", &[]).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let response = get(
        &app,
        "/api/me/economy/ledger?limit=2",
        &[("Cookie", alice_cookie.as_str())],
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    let body = &response.json;
    assert_eq!(body["profile_id"], alice);
    assert_eq!(body["limit"], 2);
    let items = body["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);
    assert!(body["total"].as_u64().is_some_and(|total| total >= 6));
    let next_cursor = body["next_cursor"]
        .as_str()
        .expect("next cursor")
        .to_string();
    assert_eq!(body["has_more"], true);
    for item in items {
        assert!(item.get("profile_id").is_none());
        assert!(
            item.get("reference").is_none(),
            "raw references are not exposed"
        );
        assert!(item["counterparty"].as_str().is_some());
        assert!(item["note"].as_str().is_some_and(|note| note.contains('$')));
        assert_eq!(item["wallet"], "vault");
    }
    let text = body.to_string();
    assert!(!text.contains(&bob));
    assert!(
        text.contains("Bob Secret"),
        "own ledger shows the counterparty public name, not its raw id"
    );
    assert!(!text.contains("test_ref_"));
    assert!(!text.contains(&alice_cookie));

    let page2 = get(
        &app,
        &format!("/api/me/economy/ledger?limit=2&cursor={next_cursor}"),
        &[("Cookie", alice_cookie.as_str())],
    )
    .await;
    assert_eq!(page2.status, StatusCode::OK, "{:?}", page2.json);
    let ids1: Vec<u64> = items
        .iter()
        .filter_map(|item| item["id"].as_u64())
        .collect();
    let ids2: Vec<u64> = page2.json["items"]
        .as_array()
        .expect("page2 items")
        .iter()
        .filter_map(|item| item["id"].as_u64())
        .collect();
    assert_eq!(ids2.len(), 2);
    assert!(
        ids1.iter().all(|id| !ids2.contains(id)),
        "pages do not overlap"
    );

    let filtered = get(
        &app,
        "/api/me/economy/ledger?kind=exchange_settlement&wallet=vault&limit=50",
        &[("Cookie", alice_cookie.as_str())],
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK, "{:?}", filtered.json);
    let filtered_items = filtered.json["items"].as_array().expect("filtered");
    assert_eq!(filtered_items.len(), 4);
    assert!(filtered_items.iter().all(|item| {
        item["kind"] == "exchange_settlement"
            && item["amount_cents"].as_i64().is_some_and(|a| a < 0)
    }));

    // Invalid filters/cursors/limits are structured 400 errors.
    for uri in [
        "/api/me/economy/ledger?limit=0",
        "/api/me/economy/ledger?cursor=bad_cursor",
        "/api/me/economy/ledger?kind=not_a_kind",
        "/api/me/economy/ledger?wallet=bank",
    ] {
        let bad = get(&app, uri, &[("Cookie", alice_cookie.as_str())]).await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST, "{uri}: {:?}", bad.json);
        assert_eq!(bad.json["error"]["code"], "invalid_request");
    }
    let capped = get(
        &app,
        "/api/me/economy/ledger?limit=9999",
        &[("Cookie", alice_cookie.as_str())],
    )
    .await;
    assert_eq!(capped.status, StatusCode::OK);
    assert_eq!(capped.json["limit"], 200);
}

#[tokio::test]
async fn operator_ledger_requires_operator_auth_and_supports_full_view_filters() {
    let (app, state) = test_app(142).await;
    let alice = create_profile(&app, "Alice Ledger", "standard").await;
    let bob = create_profile(&app, "Bob Secret", "standard").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        let wt = world.world_time_ms;
        post_transfer(
            &mut world,
            &alice,
            &bob,
            Wallet::Vault,
            2_000,
            LedgerKind::ExchangeSettlement,
            None,
            "operator ledger transfer",
            wt,
        )
        .expect("transfer");
    }
    let unauth = get(&app, "/api/operator/economy/ledger", &[]).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let wrong = get(
        &app,
        "/api/operator/economy/ledger",
        &[("Authorization", "Bearer nope")],
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    let good = bearer(OPERATOR_KEY);
    let all = get(
        &app,
        "/api/operator/economy/ledger?limit=50",
        &[("Authorization", good.as_str())],
    )
    .await;
    assert_eq!(all.status, StatusCode::OK, "{:?}", all.json);
    let items = all.json["items"].as_array().expect("items");
    assert!(items.iter().any(|item| item["profile_id"] == alice));
    assert!(items.iter().any(|item| item["profile_id"] == bob));
    assert!(
        items
            .iter()
            .any(|item| item["profile_name"] == "Bob Secret")
    );
    for item in items {
        assert!(item.get("reference").is_none());
        assert!(item.get("session_cookie").is_none());
    }
    let text = all.json.to_string();
    assert!(!text.contains(OPERATOR_KEY));
    assert!(!text.contains(&alice_cookie));
    let filtered = get(
        &app,
        &format!(
            "/api/operator/economy/ledger?profile_id={bob}&kind=exchange_settlement&wallet=vault"
        ),
        &[("Authorization", good.as_str())],
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK, "{:?}", filtered.json);
    let filtered_items = filtered.json["items"].as_array().expect("filtered");
    assert_eq!(filtered_items.len(), 1);
    assert_eq!(filtered_items[0]["profile_id"], bob);
    assert_eq!(filtered_items[0]["amount_cents"], 2_000);
    let bad_wallet = get(
        &app,
        "/api/operator/economy/ledger?wallet=nope",
        &[("Authorization", good.as_str())],
    )
    .await;
    assert_eq!(bad_wallet.status, StatusCode::BAD_REQUEST);
}
