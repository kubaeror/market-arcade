//! Task 12 full HTTP journey (part 2): Exchange, OTC, Wanted Board, Quiet
//! Desk privacy and Lot House (bundles, auctions, watchers).

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app_with_helpers};
use serde_json::{Value, json};

const STACK: &str = "sticker-34_stack";

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    let headers: Vec<(&str, &str)> = cookie.map(|c| vec![("Cookie", c)]).unwrap_or_default();
    send_json(app, method, uri, &headers, body).await
}

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    call(app, Method::GET, uri, cookie, None).await
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    call(app, Method::POST, uri, cookie, Some(body)).await
}

async fn helper(app: &Router, uri: &str, body: Value) -> TestResponse {
    let response = post(app, uri, None, body).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "helper {uri} failed: {:?}",
        response.json
    );
    response
}

#[tokio::test]
async fn journey_venues_exchange_wanted_quiet_lots_and_privacy() {
    let (app, _state) = test_app_with_helpers(911).await;
    let alice = create_profile(&app, "Venue Alice", "standard").await;
    let bob = create_profile(&app, "Venue Bob", "standard").await;
    helper(
        &app,
        "/api/test/funds",
        json!({ "profile_id": alice, "wallet": "vault", "amount_cents": 50_000 }),
    )
    .await;
    helper(
        &app,
        "/api/test/funds",
        json!({ "profile_id": alice, "wallet": "market", "amount_cents": 50_000 }),
    )
    .await;
    helper(
        &app,
        "/api/test/funds",
        json!({ "profile_id": bob, "wallet": "vault", "amount_cents": 50_000 }),
    )
    .await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;

    // Exchange partner reads and Trade Desk offer.
    let partners = get(&app, "/api/exchange/partners", None).await;
    assert_eq!(partners.status, StatusCode::OK);
    let desk = get(&app, "/api/exchange/partners/trade_desk", None).await;
    assert_eq!(desk.status, StatusCode::OK);
    let stack = desk.json["inventory"]
        .as_array()
        .expect("inventory")
        .iter()
        .find(|item| item["kind"] == "stack" && item["qty"].as_u64().unwrap_or(0) > 0)
        .expect("desk stack");
    let sku = stack["sku"].as_str().expect("sku").to_string();
    let unit_value = stack["fvm_cents"].as_i64().expect("fvm");
    let topup = unit_value.saturating_mul(120) / 100;
    let exchange_request = json!({
        "partner_id": "trade_desk",
        "receive_stacks": [{ "sku": sku, "qty": 1 }],
        "profile_topup_cents": topup,
    });
    let ex_preview = post(
        &app,
        "/api/exchange/preview",
        Some(&alice_cookie),
        exchange_request.clone(),
    )
    .await;
    assert_eq!(ex_preview.status, StatusCode::OK, "{:?}", ex_preview.json);
    let offer = post(
        &app,
        "/api/exchange/offers",
        Some(&alice_cookie),
        exchange_request,
    )
    .await;
    assert_eq!(offer.status, StatusCode::OK, "{:?}", offer.json);
    let offer_id = offer.json["id"].as_str().expect("offer").to_string();
    let offers = get(
        &app,
        "/api/exchange/offers?filter=outgoing",
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(offers.status, StatusCode::OK);
    let offer_detail = get(
        &app,
        &format!("/api/exchange/offers/{offer_id}"),
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(offer_detail.status, StatusCode::OK);

    // OTC desks and quote (Mara trust 3 via helper).
    helper(
        &app,
        "/api/test/contacts",
        json!({ "profile_id": alice, "contact": "mara_voss", "level": 3 }),
    )
    .await;
    let desks = get(&app, "/api/otc/desks", Some(&alice_cookie)).await;
    assert_eq!(desks.status, StatusCode::OK);
    assert_eq!(desks.json["total"], 2);
    let liquidity = desks.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|desk| desk["desk"] == "liquidity")
        .expect("liquidity desk");
    let min_ticket = liquidity["min_ticket_cents"].as_i64().unwrap_or(20_000);
    let mara = get(&app, "/api/exchange/partners/contact_mara_voss", None).await;
    assert_eq!(mara.status, StatusCode::OK);
    let mara_stack = mara.json["inventory"]
        .as_array()
        .expect("mara inventory")
        .iter()
        .filter(|item| item["kind"] == "stack" && item["qty"].as_u64().unwrap_or(0) > 0)
        .max_by_key(|item| item["fvm_cents"].as_i64().unwrap_or(0))
        .expect("mara stack");
    let otc_sku = mara_stack["sku"].as_str().expect("sku").to_string();
    let unit_fvm = mara_stack["fvm_cents"].as_i64().unwrap_or(1).max(1);
    let otc_qty = ((min_ticket + unit_fvm - 1) / unit_fvm).clamp(1, 500);
    let otc_quote = post(
        &app,
        "/api/otc/quote",
        Some(&alice_cookie),
        json!({ "desk": "liquidity", "side": "buy", "sku": otc_sku, "qty": otc_qty }),
    )
    .await;
    if otc_quote.status == StatusCode::OK && otc_quote.json["executable"] == true {
        let price = otc_quote.json["quote_price_cents"].as_i64().unwrap_or(1);
        let executed = post(
            &app,
            "/api/otc/execute",
            Some(&alice_cookie),
            json!({
                "desk": "liquidity", "side": "buy", "sku": otc_sku,
                "qty": otc_qty, "unit_price_cents": price
            }),
        )
        .await;
        assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json);
        let history = get(&app, "/api/otc/history", Some(&alice_cookie)).await;
        assert_eq!(history.status, StatusCode::OK);
        assert_eq!(history.json["total"], 1);
    }

    // Wanted Board: Alice posts, Bob fulfills, Alice cancels remainder.
    let wanted = post(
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
    assert_eq!(wanted.status, StatusCode::OK, "{:?}", wanted.json);
    let ad_id = wanted.json["id"].as_str().expect("ad id").to_string();
    let wanted_board = get(&app, "/api/wanted?status=open", None).await;
    assert_eq!(wanted_board.status, StatusCode::OK);
    let wanted_my = get(&app, "/api/wanted/my", Some(&alice_cookie)).await;
    assert_eq!(wanted_my.status, StatusCode::OK);
    let wanted_detail = get(&app, &format!("/api/wanted/{ad_id}"), None).await;
    assert_eq!(wanted_detail.status, StatusCode::OK);
    helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": bob, "sku": STACK, "quantity": 6 }),
    )
    .await;
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let for_you = get(&app, "/api/wanted?for_you=true", Some(&bob_cookie)).await;
    assert_eq!(for_you.status, StatusCode::OK);
    assert_eq!(for_you.json["total"], 1);
    let matches = get(
        &app,
        &format!("/api/wanted/{ad_id}/matches"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(matches.status, StatusCode::OK);
    let fulfilled = post(
        &app,
        &format!("/api/wanted/{ad_id}/fulfill"),
        Some(&bob_cookie),
        json!({ "stacks": [{ "sku": STACK, "qty": 2 }] }),
    )
    .await;
    assert_eq!(fulfilled.status, StatusCode::OK, "{:?}", fulfilled.json);
    assert_eq!(fulfilled.json["payout_cents"], 200);

    // Quiet Desk: gate before unlock (403), then private settlement.
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let locked_quiet = get(&app, "/api/quiet/indications", Some(&alice_cookie)).await;
    assert_eq!(locked_quiet.status, StatusCode::FORBIDDEN);
    assert_eq!(locked_quiet.json["error"]["code"], "contact_locked");
    helper(
        &app,
        "/api/test/contacts",
        json!({ "profile_id": alice, "contact": "cipher_nowak", "level": 2 }),
    )
    .await;
    let indications = get(&app, "/api/quiet/indications", Some(&alice_cookie)).await;
    assert_eq!(indications.status, StatusCode::OK);
    let ask = indications.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["side"] == "ask")
        .expect("ask indication");
    let indication_id = ask["id"].as_str().expect("id").to_string();
    let quiet_body = json!({ "indication_id": indication_id, "qty": 1 });
    let quiet_quote = post(
        &app,
        "/api/quiet/quote",
        Some(&alice_cookie),
        quiet_body.clone(),
    )
    .await;
    assert_eq!(quiet_quote.status, StatusCode::OK);
    assert_eq!(quiet_quote.json["cut_bps"], 350);
    let quiet_preview = post(
        &app,
        "/api/quiet/preview",
        Some(&alice_cookie),
        quiet_body.clone(),
    )
    .await;
    assert_eq!(quiet_preview.status, StatusCode::OK);
    let tape_before_quiet = get(&app, "/api/tape", None).await;
    let quiet_execute = post(&app, "/api/quiet/execute", Some(&alice_cookie), quiet_body).await;
    assert_eq!(
        quiet_execute.status,
        StatusCode::OK,
        "{:?}",
        quiet_execute.json
    );
    let quiet_deal_id = quiet_execute.json["id"].as_str().expect("deal").to_string();
    let tape_after_quiet = get(&app, "/api/tape", None).await;
    assert_eq!(
        tape_before_quiet.json["total"],
        tape_after_quiet.json["total"]
    );
    let quiet_history = get(&app, "/api/quiet/history", Some(&alice_cookie)).await;
    assert_eq!(quiet_history.status, StatusCode::OK);
    assert_eq!(quiet_history.json["total"], 1);
    let quiet_deals = get(&app, "/api/quiet/deals", Some(&alice_cookie)).await;
    assert_eq!(quiet_deals.status, StatusCode::OK);
    let quiet_deal = get(
        &app,
        &format!("/api/quiet/deals/{quiet_deal_id}"),
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(quiet_deal.status, StatusCode::OK);
    let quiet_exposure = get(&app, "/api/quiet/exposure", Some(&alice_cookie)).await;
    assert!(quiet_exposure.json["exposure"].as_i64().unwrap_or(0) > 0);
    let quiet_offers_quote = post(
        &app,
        "/api/quiet/offers",
        Some(&alice_cookie),
        json!({ "counterparty_id": "qc_1", "profile_topup_cents": 1 }),
    )
    .await;
    assert!(matches!(
        quiet_offers_quote.status,
        StatusCode::OK | StatusCode::BAD_REQUEST | StatusCode::CONFLICT | StatusCode::FORBIDDEN
    ));

    // Lot House: bundle buy-now + auction bid/buy-now + cancel + watch.
    helper(
        &app,
        "/api/test/items",
        json!({ "profile_id": alice, "sku": STACK, "quantity": 6 }),
    )
    .await;
    let bundle_preview = post(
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
    assert_eq!(bundle_preview.status, StatusCode::OK);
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
    assert_eq!(bundle.status, StatusCode::OK, "{:?}", bundle.json);
    let bundle_id = bundle.json["id"].as_str().expect("bundle").to_string();
    let watched = post(
        &app,
        &format!("/api/lots/{bundle_id}/watch"),
        Some(&alice_cookie),
        json!({ "watching": true }),
    )
    .await;
    assert_eq!(watched.status, StatusCode::OK);
    let lots_list = get(&app, "/api/lots", Some(&alice_cookie)).await;
    assert_eq!(lots_list.status, StatusCode::OK);
    assert!(lots_list.json["total"].as_u64().unwrap_or(0) >= 1);
    let lot_detail = get(&app, &format!("/api/lots/{bundle_id}"), Some(&alice_cookie)).await;
    assert_eq!(lot_detail.status, StatusCode::OK);
    let lots_my = get(&app, "/api/lots/my", Some(&alice_cookie)).await;
    assert_eq!(lots_my.status, StatusCode::OK);

    // Bob buys the bundle and bids on a consignment auction.
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let bought = post(
        &app,
        &format!("/api/lots/{bundle_id}/buy-now"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(bought.status, StatusCode::OK, "{:?}", bought.json);
    assert_eq!(bought.json["status"], "settled");
    helper(
        &app,
        "/api/test/contacts",
        json!({ "profile_id": alice, "contact": "iris_chen", "level": 3 }),
    )
    .await;
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let auction = post(
        &app,
        "/api/lots/auctions",
        Some(&alice_cookie),
        json!({
            "title": "Journey auction",
            "stacks": [{ "sku": STACK, "qty": 1 }],
            "start_price_cents": 1000,
            "reserve_price_cents": 1200,
            "buy_now_cents": 3000,
            "duration_ms": 21_600_000
        }),
    )
    .await;
    assert_eq!(auction.status, StatusCode::OK, "{:?}", auction.json);
    let auction_id = auction.json["id"].as_str().expect("auction").to_string();
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let bid = post(
        &app,
        &format!("/api/lots/{auction_id}/bids"),
        Some(&bob_cookie),
        json!({ "amount_cents": 1200 }),
    )
    .await;
    assert_eq!(bid.status, StatusCode::OK, "{:?}", bid.json);
    assert_eq!(bid.json["highest_bid_cents"], 1200);

    // Privacy: Bob cannot see or accept Alice's Quiet deal or read her history.
    helper(
        &app,
        "/api/test/contacts",
        json!({ "profile_id": bob, "contact": "cipher_nowak", "level": 2 }),
    )
    .await;
    let foreign_history = get(
        &app,
        &format!("/api/quiet/history?profile_id={alice}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(foreign_history.status, StatusCode::FORBIDDEN);
    let foreign_deal = get(
        &app,
        &format!("/api/quiet/deals/{quiet_deal_id}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(foreign_deal.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign_deal.json["error"]["code"], "quiet_deal_not_found");
    let foreign_accept = post(
        &app,
        &format!("/api/quiet/deals/{quiet_deal_id}/accept"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(foreign_accept.status, StatusCode::NOT_FOUND);
    let foreign_cancel = post(
        &app,
        &format!("/api/lots/{auction_id}/cancel"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert!(matches!(
        foreign_cancel.status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::CONFLICT
    ));

    // Alice cancels the remaining Wanted ad and creates+cancels a second bundle.
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let cancelled_ad = post(
        &app,
        &format!("/api/wanted/{ad_id}/cancel"),
        Some(&alice_cookie),
        json!({}),
    )
    .await;
    assert_eq!(
        cancelled_ad.status,
        StatusCode::OK,
        "{:?}",
        cancelled_ad.json
    );
    assert_eq!(cancelled_ad.json["status"], "cancelled");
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
    assert_eq!(bundle2.status, StatusCode::OK, "{:?}", bundle2.json);
    let bundle2_id = bundle2.json["id"].as_str().expect("bundle2").to_string();
    let cancelled_bundle = post(
        &app,
        &format!("/api/lots/{bundle2_id}/cancel"),
        Some(&alice_cookie),
        json!({}),
    )
    .await;
    assert_eq!(cancelled_bundle.status, StatusCode::OK);
    let me = get(&app, "/api/me", Some(&alice_cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    assert!(me.json["balances"]["vault_cents"].as_i64().unwrap_or(-1) >= 0);
    assert!(me.json["balances"]["market_cents"].as_i64().unwrap_or(-1) >= 0);
}
