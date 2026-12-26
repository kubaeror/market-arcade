//! Task 7 HTTP tests: Exchange partners/offers/inbox/OTC desks.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use std::sync::Arc;

use common::{
    TestResponse, create_profile, select_profile, send_json, test_app, test_app_with_store,
};
use domain::enums::ContactId;
use persistence::{MemoryWorldStore, WorldStore};
use serde_json::{Value, json};
use server::state::AppState;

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
async fn exchange_partners_offer_flow_and_auth_envelopes() {
    let (app, state) = test_app(21).await;
    let partners = get(&app, "/api/exchange/partners", None).await;
    assert_eq!(partners.status, StatusCode::OK);
    let items = partners.json["items"].as_array().expect("items");
    assert!(
        items
            .iter()
            .any(|p| p["id"] == "trade_desk" && p["model"] == "trade_desk")
    );
    assert!(items.iter().any(|p| p["id"] == "contact_mara_voss"));
    let sniper = items
        .iter()
        .find(|p| p["id"] == "bot_sniper")
        .expect("bot_sniper listed");
    assert_eq!(sniper["model"], "sniper");
    assert!(
        sniper["inventory_positions"]
            .as_u64()
            .is_some_and(|positions| positions > 0)
    );
    assert!(
        sniper["vault_balance_cents"]
            .as_i64()
            .is_some_and(|balance| balance > 0)
    );
    let detail = get(&app, "/api/exchange/partners/trade_desk", None).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert!(
        detail.json["inventory"]
            .as_array()
            .is_some_and(|i| !i.is_empty())
    );
    let missing = get(&app, "/api/exchange/partners/nope", None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "partner_not_found");
    for uri in [
        "/api/exchange/preview",
        "/api/exchange/offers",
        "/api/exchange/offers/x/accept",
        "/api/exchange/offers/x/decline",
        "/api/exchange/offers/x/counter",
        "/api/exchange/offers/x/cancel",
        "/api/otc/quote",
        "/api/otc/execute",
    ] {
        let response = post(&app, uri, None, json!({})).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(response.json["error"]["code"], "unauthorized");
    }
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;

    // Pick a stackable item from the trade desk inventory.
    let inventory = detail.json["inventory"].as_array().expect("inventory");
    let stack = inventory
        .iter()
        .find(|item| item["kind"] == "stack" && item["qty"].as_u64().unwrap_or(0) > 0)
        .expect("trade desk stack");
    let sku = stack["sku"].as_str().expect("sku").to_string();
    let unit_value = stack["fvm_cents"].as_i64().expect("fvm");
    let topup = unit_value * 120 / 100;
    let request = json!({
        "partner_id": "trade_desk",
        "receive_stacks": [{ "sku": sku, "qty": 1 }],
        "profile_topup_cents": topup,
    });
    let preview = post(
        &app,
        "/api/exchange/preview",
        Some(&alice_cookie),
        request.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["decision"], "accept");
    assert_eq!(preview.json["commission_bps"], 300);
    assert!(preview.json["commission_cents"].as_i64().unwrap_or(0) > 0);
    let created = post(&app, "/api/exchange/offers", Some(&alice_cookie), request).await;
    assert_eq!(created.status, StatusCode::OK);
    assert_eq!(created.json["status"], "accepted");
    assert!(created.json["revision"].as_u64().unwrap_or(0) > 0);
    assert!(
        created.json["settlement"]["tape_ids"]
            .as_array()
            .is_some_and(|t| t.len() == 1)
    );
    let tape = get(&app, "/api/tape?venue=exchange", None).await;
    assert_eq!(tape.status, StatusCode::OK);
    assert_eq!(tape.json["total"], 1);
    assert_eq!(tape.json["items"][0]["sku"], sku);
    assert_eq!(tape.json["items"][0]["buyer_label"], "Alice");
    assert_eq!(tape.json["items"][0]["seller_label"], "VAULT730 Trade Desk");
    let settlement = &created.json["settlement"];
    assert_eq!(settlement["profile_label"], "Alice");
    assert_eq!(settlement["counterparty_label"], "VAULT730 Trade Desk");
    assert_eq!(
        settlement["profile_balance_delta_cents"],
        json!(-(topup + preview.json["commission_cents"].as_i64().unwrap_or(0)))
    );
    assert_eq!(settlement["counterparty_balance_delta_cents"], json!(topup));
    assert_eq!(preview.json["counterparty_label"], "VAULT730 Trade Desk");
    assert_eq!(
        preview.json["counterparty_balance_delta_cents"],
        json!(topup)
    );

    // Inbox lists own offers.
    let inbox = get(
        &app,
        "/api/exchange/offers?filter=outgoing",
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(inbox.status, StatusCode::OK);
    assert_eq!(inbox.json["total"], 1);
    assert_eq!(inbox.json["items"][0]["status"], "accepted");
    let offer_id = created.json["id"].as_str().expect("offer id");
    let offer_detail = get(
        &app,
        &format!("/api/exchange/offers/{offer_id}"),
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(offer_detail.status, StatusCode::OK);

    // Offer to another local profile lands in their inbox and is accepted there.
    let profile_offer = json!({
        "partner_id": format!("profile_{bob}"),
        "give_stacks": [{ "sku": "sticker-34_stack", "qty": 1 }],
        "partner_topup_cents": 10_000,
    });
    // Alice needs an item to give.
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, "sticker-34_stack", 1, 0, "test", None, None)
            .expect("mint");
    }
    let sent = post(
        &app,
        "/api/exchange/offers",
        Some(&alice_cookie),
        profile_offer,
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK);
    assert_eq!(sent.json["status"], "pending");
    let bob_offer_id = sent.json["id"].as_str().expect("offer").to_string();
    let bob_unauth = get(&app, "/api/exchange/offers", None).await;
    assert_eq!(bob_unauth.status, StatusCode::UNAUTHORIZED);
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let bob_inbox = get(
        &app,
        "/api/exchange/offers?filter=incoming",
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(bob_inbox.status, StatusCode::OK);
    assert_eq!(bob_inbox.json["total"], 1);
    let accepted = post(
        &app,
        &format!("/api/exchange/offers/{bob_offer_id}/accept"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::OK);
    assert_eq!(accepted.json["status"], "accepted");
    assert!(
        accepted.json["settlement"]["tape_ids"]
            .as_array()
            .is_some_and(|ids| ids.len() == 1)
    );
}

#[tokio::test]
async fn otc_desks_gating_quote_and_execute_over_http() {
    let (app, state) = test_app(22).await;
    let desks = get(&app, "/api/otc/desks", None).await;
    assert_eq!(desks.status, StatusCode::OK);
    assert_eq!(desks.json["total"], 2);
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    // Mara unlocked but trust 1 < Liquidity Desk L3 => structured trust_too_low.
    let blocked = post(
        &app,
        "/api/otc/quote",
        Some(&cookie),
        json!({ "desk": "liquidity", "side": "buy", "sku": "sticker-34_stack", "qty": 1 }),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::FORBIDDEN);
    assert_eq!(blocked.json["error"]["code"], "trust_too_low");
    assert_eq!(blocked.json["error"]["contact"], "mara_voss");
    // Whale desk locked contact => contact_locked.
    let locked = post(
        &app,
        "/api/otc/quote",
        Some(&cookie),
        json!({ "desk": "whale", "side": "sell", "sku": "sticker-34_stack", "qty": 1 }),
    )
    .await;
    assert_eq!(locked.status, StatusCode::FORBIDDEN);
    assert_eq!(locked.json["error"]["code"], "contact_locked");
    unlock(&state, &alice, ContactId::MaraVoss, 3).await;
    // Find a desk stack and quantity that meets the $200 min ticket.
    let (sku, qty) = {
        let world = state.world.lock().await;
        let desk = engine::exchange::resolve_partner(&world, "contact_mara_voss", Some(&alice))
            .expect("desk");
        let inventory = engine::exchange::partner_inventory(&world, &desk);
        let mut chosen = None;
        for item in inventory
            .iter()
            .filter(|item| item.kind == "stack" && item.qty >= 20)
        {
            for q in 1..=item.qty.min(400) {
                if let Ok(quote) = world.quote_otc(
                    &alice,
                    &engine::exchange::OtcQuoteRequest {
                        desk: "liquidity".to_string(),
                        side: "buy".to_string(),
                        sku: item.sku.clone(),
                        qty: q,
                        unit_price_cents: None,
                    },
                ) && quote.executable
                {
                    let _ = quote;
                    chosen = Some((item.sku.clone(), q));
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        chosen.expect("executable quote")
    };
    let quote = post(
        &app,
        "/api/otc/quote",
        Some(&cookie),
        json!({ "desk": "liquidity", "side": "buy", "sku": sku, "qty": qty }),
    )
    .await;
    assert_eq!(quote.status, StatusCode::OK);
    assert_eq!(quote.json["executable"], true);
    let unit_price = quote.json["quote_price_cents"].as_i64().expect("price");
    let executed = post(
        &app,
        "/api/otc/execute",
        Some(&cookie),
        json!({
            "desk": "liquidity",
            "side": "buy",
            "sku": sku,
            "qty": qty,
            "unit_price_cents": unit_price,
        }),
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK);
    assert!(executed.json["revision"].as_u64().unwrap_or(0) > 0);
    assert_eq!(executed.json["trade"]["desk"], "liquidity");
    let tape = get(&app, "/api/tape?venue=otc", None).await;
    assert_eq!(tape.json["total"], 1);
    assert_eq!(tape.json["items"][0]["buyer_id"], alice);
    let history = get(&app, "/api/otc/history", Some(&cookie)).await;
    assert_eq!(history.status, StatusCode::OK);
    assert_eq!(history.json["total"], 1);
}

#[tokio::test]
async fn expired_offer_accept_returns_409_persists_expired_and_bumps_revision() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(23, Arc::clone(&store)).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, "sticker-34_stack", 1, 0, "test", None, None)
            .expect("mint");
    }
    let sent = post(
        &app,
        "/api/exchange/offers",
        Some(&alice_cookie),
        json!({
            "partner_id": format!("profile_{bob}"),
            "give_stacks": [{ "sku": "sticker-34_stack", "qty": 1 }],
            "partner_topup_cents": 10_000,
        }),
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK);
    let offer_id = sent.json["id"].as_str().expect("offer id").to_string();
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let revision_before = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        if let Some(offer) = world.exchange.offers.get_mut(&offer_id) {
            offer.expires_at_ms = now;
        }
        world.revision
    };
    let rejected = post(
        &app,
        &format!("/api/exchange/offers/{offer_id}/accept"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(rejected.status, StatusCode::CONFLICT);
    assert_eq!(rejected.json["error"]["code"], "offer_not_pending");
    let detail = get(
        &app,
        &format!("/api/exchange/offers/{offer_id}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["offer"]["status"], "expired");
    assert!(detail.json["revision"].as_u64().unwrap_or(0) > revision_before);
    // The expired status is persisted in the store snapshot.
    let snapshot = store
        .load()
        .await
        .expect("store load")
        .expect("stored world");
    let persisted = engine::world::World::from_snapshot_value(snapshot.state).expect("decode");
    assert_eq!(
        persisted
            .exchange
            .offers
            .get(&offer_id)
            .map(|offer| offer.status),
        Some(engine::exchange::OfferStatus::Expired)
    );
}
