//! Task 7 HTTP tests: Wanted Board board filters, For you, matches, create,
//! fulfill, cancel and auth.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

const STACK: &str = "sticker-34_stack";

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

#[tokio::test]
async fn wanted_board_http_flow_partial_fill_filters_and_cancel() {
    let (app, state) = test_app(31).await;
    let empty = get(&app, "/api/wanted", None).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json["total"], 0);
    let unauth = post(&app, "/api/wanted", None, json!({})).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let created = post(
        &app,
        "/api/wanted",
        Some(&alice_cookie),
        json!({
            "criteria": { "sku": STACK },
            "quantity": 3,
            "price_per_unit_cents": 100,
            "partial_fill": true,
            "duration_ms": 86_400_000,
            "title": "Need stickers"
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK);
    assert_eq!(created.json["escrow_remaining_cents"], 300);
    assert!(created.json["revision"].as_u64().unwrap_or(0) > 0);
    let ad_id = created.json["id"].as_str().expect("ad id").to_string();

    // Public board read + mine filter requires session.
    let board = get(&app, "/api/wanted?status=open", None).await;
    assert_eq!(board.status, StatusCode::OK);
    assert_eq!(board.json["total"], 1);
    let mine_unauth = get(&app, "/api/wanted?mine=true", None).await;
    assert_eq!(mine_unauth.status, StatusCode::UNAUTHORIZED);
    let mine = get(&app, "/api/wanted/my", Some(&alice_cookie)).await;
    assert_eq!(mine.status, StatusCode::OK);
    assert_eq!(mine.json["total"], 1);
    let detail = get(&app, &format!("/api/wanted/{ad_id}"), None).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["ad"]["id"], ad_id);

    // Bob gets inventory and sees the ad in For you + matches.
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&bob, STACK, 5, 200, "test", None, None)
            .expect("mint");
    }
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let for_you = get(&app, "/api/wanted?for_you=true", Some(&bob_cookie)).await;
    assert_eq!(for_you.status, StatusCode::OK);
    assert_eq!(for_you.json["total"], 1);
    assert_eq!(for_you.json["items"][0]["match_units"], 5);
    assert_eq!(for_you.json["items"][0]["for_you"], true);
    let matches = get(
        &app,
        &format!("/api/wanted/{ad_id}/matches"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(matches.status, StatusCode::OK);
    assert_eq!(matches.json["total_units"], 5);
    assert_eq!(matches.json["matches"][0]["kind"], "stack");
    let fulfill = post(
        &app,
        &format!("/api/wanted/{ad_id}/fulfill"),
        Some(&bob_cookie),
        json!({ "stacks": [{ "sku": STACK, "qty": 2 }] }),
    )
    .await;
    assert_eq!(fulfill.status, StatusCode::OK);
    assert_eq!(fulfill.json["qty"], 2);
    assert_eq!(fulfill.json["payout_cents"], 200);
    assert_eq!(fulfill.json["remaining_units"], 1);
    assert!(
        fulfill.json["tape_ids"]
            .as_array()
            .is_some_and(|t| t.len() == 1)
    );
    let tape = get(&app, "/api/tape?venue=wanted", None).await;
    assert_eq!(tape.json["total"], 1);
    assert_eq!(tape.json["items"][0]["gross_cents"], 200);
    // Wrong SKU criteria mismatch returns structured error.
    let mismatch = post(
        &app,
        &format!("/api/wanted/{ad_id}/fulfill"),
        Some(&bob_cookie),
        json!({ "stacks": [{ "sku": "key-..._stack", "qty": 1 }] }),
    )
    .await;
    assert!(mismatch.status == StatusCode::BAD_REQUEST || mismatch.status == StatusCode::NOT_FOUND);
    // Alice cancels the remainder.
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let cancelled = post(
        &app,
        &format!("/api/wanted/{ad_id}/cancel"),
        Some(&alice_cookie),
        json!({}),
    )
    .await;
    assert_eq!(cancelled.status, StatusCode::OK);
    assert_eq!(cancelled.json["status"], "cancelled");
    assert_eq!(cancelled.json["escrow_remaining_cents"], 0);
    let missing = get(&app, "/api/wanted/nope", None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "wanted_ad_not_found");
}
