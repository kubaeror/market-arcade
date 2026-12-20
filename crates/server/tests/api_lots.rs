//! Task 7 HTTP tests: Lot House bundles, auctions, liquidation gating,
//! watchers, My lots and operator cancel.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    OPERATOR_KEY, TestResponse, bearer, create_profile, select_profile, send_json, test_app,
};
use domain::enums::ContactId;
use engine::lots::CreateLiquidationRequest;
use engine::venues::StackLine;
use serde_json::{Value, json};
use server::state::AppState;

const STACK: &str = "sticker-34_stack";
const SIX_HOURS_MS: i64 = 21_600_000;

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

async fn unlock(state: &AppState, profile: &str, contact: ContactId, level: u8) {
    let mut world = state.world.lock().await;
    let entry = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    entry.unlocked = true;
    entry.level = level;
}

#[tokio::test]
async fn lot_house_http_bundle_auction_watchers_operator_cancel_and_liquidation_gate() {
    let (app, state) = test_app(51).await;
    let empty = get(&app, "/api/lots", None).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json["total"], 0);
    for endpoint in [
        "/api/lots/preview",
        "/api/lots/bundles",
        "/api/lots/auctions",
        "/api/lots/x/bids",
        "/api/lots/x/buy-now",
        "/api/lots/x/cancel",
        "/api/lots/x/watch",
    ] {
        let response = post(&app, endpoint, None, json!({})).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{endpoint}");
    }
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, STACK, 10, 500, "test", None, None)
            .expect("mint");
    }
    let preview = post(
        &app,
        "/api/lots/preview",
        Some(&alice_cookie),
        json!({
            "stacks": [{ "sku": STACK, "qty": 2 }],
            "price_cents": 1000,
            "duration_days": 3
        }),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert!(preview.json["suggested_price_cents"].as_i64().unwrap_or(0) > 0);
    let bundle = post(
        &app,
        "/api/lots/bundles",
        Some(&alice_cookie),
        json!({
            "stacks": [{ "sku": STACK, "qty": 2 }],
            "price_cents": 1000,
            "duration_days": 3,
            "title": "Two stickers"
        }),
    )
    .await;
    assert_eq!(bundle.status, StatusCode::OK);
    assert_eq!(bundle.json["kind"], "bundle_buy_now");
    assert_eq!(
        bundle.json["items"]
            .as_array()
            .filter(|i| !i.is_empty())
            .map(Vec::len),
        Some(1)
    );
    let bundle_id = bundle.json["id"].as_str().expect("id").to_string();
    // Watch read marker.
    let watched = post(
        &app,
        &format!("/api/lots/{bundle_id}/watch"),
        Some(&alice_cookie),
        json!({ "watching": true }),
    )
    .await;
    assert_eq!(watched.status, StatusCode::OK);
    assert_eq!(watched.json["watching"], true);
    assert_eq!(watched.json["watcher_count"], 1);

    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let bought = post(
        &app,
        &format!("/api/lots/{bundle_id}/buy-now"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(bought.status, StatusCode::OK);
    assert_eq!(bought.json["status"], "settled");
    assert_eq!(bought.json["settlement"]["hammer_cents"], 1000);
    let tape = get(&app, "/api/tape?venue=bundle", None).await;
    assert_eq!(tape.json["total"], 1);
    assert_eq!(tape.json["items"][0]["gross_cents"], 1000);
    let my = get(&app, "/api/lots/my", Some(&bob_cookie)).await;
    assert_eq!(my.status, StatusCode::OK);
    assert_eq!(my.json["lots"].as_array().map(Vec::len), Some(0));

    // Consignment gate: Alice has no Iris/Mira access yet.
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let gated = post(
        &app,
        "/api/lots/auctions",
        Some(&alice_cookie),
        json!({
            "title": "Auction",
            "stacks": [{ "sku": STACK, "qty": 1 }],
            "start_price_cents": 1000,
            "duration_ms": SIX_HOURS_MS
        }),
    )
    .await;
    assert_eq!(gated.status, StatusCode::FORBIDDEN);
    assert_eq!(gated.json["error"]["code"], "contact_locked");
    assert_eq!(gated.json["error"]["contact"], "iris_chen");
    unlock(&state, &alice, ContactId::IrisChen, 3).await;
    let auction = post(
        &app,
        "/api/lots/auctions",
        Some(&alice_cookie),
        json!({
            "title": "Collector auction",
            "description": "One sticker",
            "stacks": [{ "sku": STACK, "qty": 1 }],
            "start_price_cents": 1000,
            "reserve_price_cents": 1200,
            "buy_now_cents": 3000,
            "duration_ms": SIX_HOURS_MS
        }),
    )
    .await;
    assert_eq!(auction.status, StatusCode::OK);
    assert_eq!(auction.json["kind"], "collector_auction");
    assert_eq!(auction.json["listing_fee_cents"], 200);
    let auction_id = auction.json["id"].as_str().expect("id").to_string();
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let too_low = post(
        &app,
        &format!("/api/lots/{auction_id}/bids"),
        Some(&bob_cookie),
        json!({ "amount_cents": 500 }),
    )
    .await;
    assert_eq!(too_low.status, StatusCode::BAD_REQUEST);
    assert_eq!(too_low.json["error"]["code"], "lot_bid_too_low");
    assert_eq!(too_low.json["error"]["minimum_cents"], 1000);
    let bid = post(
        &app,
        &format!("/api/lots/{auction_id}/bids"),
        Some(&bob_cookie),
        json!({ "amount_cents": 1000 }),
    )
    .await;
    assert_eq!(bid.status, StatusCode::OK);
    assert_eq!(bid.json["highest_bid_cents"], 1000);
    assert_eq!(bid.json["bids"].as_array().map(Vec::len), Some(1));
    let buy_now = post(
        &app,
        &format!("/api/lots/{auction_id}/buy-now"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(buy_now.status, StatusCode::OK);
    assert_eq!(buy_now.json["status"], "settled");
    assert_eq!(buy_now.json["settlement"]["hammer_cents"], 3000);
    let auction_tape = get(&app, "/api/tape?venue=auction", None).await;
    assert_eq!(auction_tape.json["total"], 1);

    // Alice's My lots includes the sold bundle/auction; bids list for Bob.
    let my_bob = get(&app, "/api/lots/my", Some(&bob_cookie)).await;
    assert_eq!(my_bob.json["bids"].as_array().map(Vec::len), Some(1));
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let my_alice = get(&app, "/api/lots/my", Some(&alice_cookie)).await;
    assert_eq!(my_alice.status, StatusCode::OK);
    assert!(my_alice.json["lots"].as_array().map_or(0, Vec::len) >= 2);

    // Operator cancel: auth required, then cancels a live bundle and returns items.
    let bundle2 = post(
        &app,
        "/api/lots/bundles",
        Some(&alice_cookie),
        json!({
            "stacks": [{ "sku": STACK, "qty": 1 }],
            "price_cents": 500,
            "duration_days": 1
        }),
    )
    .await;
    assert_eq!(bundle2.status, StatusCode::OK);
    let bundle2_id = bundle2.json["id"].as_str().expect("id").to_string();
    let unauth_op = post(
        &app,
        &format!("/api/operator/lots/{bundle2_id}/cancel"),
        None,
        json!({ "reason": "audit" }),
    )
    .await;
    assert_eq!(unauth_op.status, StatusCode::UNAUTHORIZED);
    let op = send_json(
        &app,
        Method::POST,
        &format!("/api/operator/lots/{bundle2_id}/cancel"),
        &[("Authorization", &bearer(OPERATOR_KEY))],
        Some(json!({ "reason": "service audit" })),
    )
    .await;
    assert_eq!(op.status, StatusCode::OK);
    assert_eq!(op.json["status"], "cancelled");

    // Liquidation lot via engine hook: public preview locked, Elias L2 unlocks.
    let liquidation_id = {
        let mut world = state.world.lock().await;
        world
            .mint_stack("firm_http_1", STACK, 3, 100, "firm", None, None)
            .expect("mint firm");
        let lot = world
            .create_liquidation_lot(
                "firm_http_1",
                &CreateLiquidationRequest {
                    title: "Firm liquidation".to_string(),
                    stacks: vec![StackLine {
                        sku: STACK.to_string(),
                        qty: 2,
                    }],
                    start_price_cents: 800,
                    buy_now_cents: Some(2000),
                    duration_ms: SIX_HOURS_MS,
                    source: "liquidation:firm_http_1".to_string(),
                    ..CreateLiquidationRequest::default()
                },
                1,
            )
            .expect("lot");
        lot.id
    };
    let public_detail = get(&app, &format!("/api/lots/{liquidation_id}"), None).await;
    assert_eq!(public_detail.status, StatusCode::OK);
    assert_eq!(public_detail.json["preview_locked"], true);
    assert!(
        public_detail.json["items"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    // Bob is active with no Elias access yet => bid rejected with contact_locked.
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let blocked = post(
        &app,
        &format!("/api/lots/{liquidation_id}/bids"),
        Some(&bob_cookie),
        json!({ "amount_cents": 800 }),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::FORBIDDEN);
    assert_eq!(blocked.json["error"]["code"], "contact_locked");
    unlock(&state, &bob, ContactId::EliasWard, 2).await;
    let visible = get(
        &app,
        &format!("/api/lots/{liquidation_id}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(visible.json["preview_locked"], false);
    assert_eq!(visible.json["items"].as_array().map(Vec::len), Some(1));
    let hidden_search = get(
        &app,
        &format!("/api/lots?kind=liquidation&search={STACK}"),
        None,
    )
    .await;
    assert_eq!(hidden_search.status, StatusCode::OK);
    assert_eq!(hidden_search.json["total"], 0);
    let visible_search = get(
        &app,
        &format!("/api/lots?kind=liquidation&search={STACK}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(visible_search.status, StatusCode::OK);
    assert_eq!(visible_search.json["total"], 1);
    let bid = post(
        &app,
        &format!("/api/lots/{liquidation_id}/bids"),
        Some(&bob_cookie),
        json!({ "amount_cents": 800 }),
    )
    .await;
    assert_eq!(bid.status, StatusCode::OK);
    assert_eq!(bid.json["highest_bid_cents"], 800);
    let bought_liq = post(
        &app,
        &format!("/api/lots/{liquidation_id}/buy-now"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(bought_liq.status, StatusCode::OK);
    assert_eq!(bought_liq.json["status"], "settled");
    let public_settled = get(&app, &format!("/api/lots/{liquidation_id}"), None).await;
    assert_eq!(public_settled.status, StatusCode::OK);
    assert_eq!(public_settled.json["preview_locked"], true);
    assert!(
        public_settled.json["items"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    assert!(public_settled.json["settlement"].is_null());
    let viewer_settled = get(
        &app,
        &format!("/api/lots/{liquidation_id}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(viewer_settled.status, StatusCode::OK);
    assert_eq!(viewer_settled.json["preview_locked"], false);
    assert!(
        viewer_settled.json["settlement"]["allocations"]
            .as_array()
            .is_some_and(|allocations| allocations.len() == 1)
    );
    let filtered = get(&app, "/api/lots?kind=liquidation&status=live", None).await;
    assert_eq!(filtered.status, StatusCode::OK);
}
