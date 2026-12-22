//! P0-2 mutation atomicity, idempotency-key and concurrency regression tests.

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use async_trait::async_trait;
use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    OPERATOR_KEY, bearer, create_profile, select_profile, send_json, test_app,
    test_config_with_helpers,
};
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;

const STACK: &str = "sticker-34_stack";

#[derive(Default)]
struct ToggleFailStore {
    inner: MemoryWorldStore,
    fail_next_save: AtomicBool,
    saves: AtomicU64,
}

impl ToggleFailStore {
    fn fail_next_save(&self) {
        self.fail_next_save.store(true, Ordering::SeqCst);
    }

    async fn peek(&self) -> Option<StoredWorld> {
        self.inner.peek().await
    }
}

#[async_trait]
impl WorldStore for ToggleFailStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.saves.fetch_add(1, Ordering::SeqCst);
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected save failure".to_string(),
            ));
        }
        self.inner.save(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }
}

async fn helper_app_with_store(
    seed: u64,
    store: Arc<ToggleFailStore>,
) -> (Router, server::state::AppState) {
    let state = bootstrap_with_store(test_config_with_helpers(seed, true), store)
        .await
        .expect("bootstrap helper app");
    let app = build_router(state.clone());
    (app, state)
}

async fn grant_market_funds(app: &Router, profile_id: &str, amount_cents: i64) {
    let response = send_json(
        app,
        Method::POST,
        "/api/test/funds",
        &[],
        Some(json!({
            "profile_id": profile_id,
            "wallet": "market",
            "amount_cents": amount_cents,
        })),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
}

fn order_body(price_cents: i64) -> Value {
    json!({
        "kind": "limit",
        "side": "buy",
        "sku": STACK,
        "price_cents": price_cents,
        "qty": 1,
    })
}

#[tokio::test]
async fn injected_save_failure_rolls_back_market_order_and_readiness_recovers() {
    let store = Arc::new(ToggleFailStore::default());
    let (app, state) = helper_app_with_store(101, store.clone()).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    grant_market_funds(&app, &alice, 50_000).await;

    let before_world = state.world.lock().await.clone();
    let before_stored = store.peek().await.expect("persisted baseline");
    let me_before = send_json(
        &app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    let balance_before = me_before.json["balances"]["market_cents"].as_i64();

    store.fail_next_save();
    let failed = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "failed-order-key"),
        ],
        Some(order_body(100)),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");
    assert!(failed.json["error"]["message"].is_string());

    let after_world = state.world.lock().await.clone();
    assert_eq!(
        before_world, after_world,
        "failed persistence must not leave a phantom in-memory mutation"
    );
    let after_stored = store.peek().await.expect("persisted snapshot");
    assert_eq!(after_stored.revision, before_stored.revision);
    assert_eq!(after_stored.state, before_stored.state);

    let me_after = send_json(
        &app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(
        me_after.json["balances"]["market_cents"].as_i64(),
        balance_before
    );
    let orders_after = send_json(
        &app,
        Method::GET,
        "/api/market/orders",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(orders_after.json["total"], 0);

    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // The failed request was not cached, so retrying the same key executes once.
    let retried = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "failed-order-key"),
        ],
        Some(order_body(100)),
    )
    .await;
    assert_eq!(retried.status, StatusCode::OK, "{:?}", retried.json);
    assert!(retried.json["revision"].as_u64().unwrap_or(0) > before_world.revision);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
    let orders_after = send_json(
        &app,
        Method::GET,
        "/api/market/orders",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(orders_after.json["total"], 1);
    let stored = store.peek().await.expect("persisted snapshot");
    assert_eq!(
        stored.revision,
        retried.json["revision"].as_u64().unwrap_or(0)
    );
}

#[tokio::test]
async fn idempotent_order_retry_replays_original_response_and_survives_restart() {
    let store = Arc::new(ToggleFailStore::default());
    let (app, state) = helper_app_with_store(102, store.clone()).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    grant_market_funds(&app, &alice, 50_000).await;

    let body = order_body(100);
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "order-key-1"),
    ];
    let first = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &headers,
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    let order_id = first.json["order"]["id"]
        .as_str()
        .expect("order id")
        .to_string();
    let first_revision = first.json["revision"].as_u64().expect("revision");
    let save_count_after_first = store.saves.load(Ordering::SeqCst);

    let replay = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &headers,
        Some(body.clone()),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(
        replay.json, first.json,
        "replay must return the original body"
    );
    assert_eq!(state.world.lock().await.revision, first_revision);
    assert_eq!(
        store.saves.load(Ordering::SeqCst),
        save_count_after_first,
        "replay must not write the store"
    );

    // Same key with a different request body is rejected as a conflict.
    let reused = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &headers,
        Some(order_body(101)),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json["error"]["code"], "idempotency_key_reused");
    let orders = send_json(
        &app,
        Method::GET,
        "/api/market/orders",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(orders.json["total"], 1);
    assert_eq!(orders.json["items"][0]["id"], order_id);

    // Invalid header values fail before mutating.
    let bad_key = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "not printable"),
        ],
        Some(body.clone()),
    )
    .await;
    assert_eq!(bad_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_key.json["error"]["code"], "invalid_request");

    // Restart from the same store: the cached response is persisted with the
    // snapshot and replays without creating a second order.
    let state = bootstrap_with_store(test_config_with_helpers(999, true), store.clone())
        .await
        .expect("restart");
    let app = build_router(state.clone());
    let (new_cookie, _) = select_profile(&app, &alice, false).await;
    let replay_after_restart = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[
            ("Cookie", new_cookie.as_str()),
            ("X-Idempotency-Key", "order-key-1"),
        ],
        Some(body.clone()),
    )
    .await;
    assert_eq!(replay_after_restart.status, StatusCode::OK);
    assert_eq!(replay_after_restart.json, first.json);
    let orders_after_restart = send_json(
        &app,
        Method::GET,
        "/api/market/orders",
        &[("Cookie", new_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(orders_after_restart.json["total"], 1);
    assert_eq!(orders_after_restart.json["items"][0]["id"], order_id);
}

#[tokio::test]
async fn voucher_redeem_idempotency_replays_even_after_code_is_exhausted() {
    let (app, _state) = test_app(103).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let auth = bearer(OPERATOR_KEY);
    let created = send_json(
        &app,
        Method::POST,
        "/api/operator/codes",
        &[("Authorization", auth.as_str())],
        Some(json!({
            "wallet": "market",
            "amount_cents": 500,
            "max_redemptions": 1,
            "per_profile_once": true,
        })),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json);
    let code = created.json["code"]["code"]
        .as_str()
        .expect("code")
        .to_string();

    let request = json!({ "code": code });
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "redeem-key-1"),
    ];
    let first = send_json(
        &app,
        Method::POST,
        "/api/codes/redeem",
        &headers,
        Some(request.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    let me_after_first = send_json(
        &app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    let balance_after_first = me_after_first.json["balances"]["market_cents"].as_i64();

    let replay = send_json(
        &app,
        Method::POST,
        "/api/codes/redeem",
        &headers,
        Some(request.clone()),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, first.json);
    let me_after_replay = send_json(
        &app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(
        me_after_replay.json["balances"]["market_cents"].as_i64(),
        balance_after_first,
        "replay must not credit the wallet twice"
    );

    // Same key with a different code body is rejected.
    let reused = send_json(
        &app,
        Method::POST,
        "/api/codes/redeem",
        &headers,
        Some(json!({ "code": "OTHER-CODE" })),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json["error"]["code"], "idempotency_key_reused");

    // A fresh key sees the domain rule (code already exhausted/used).
    let exhausted = send_json(
        &app,
        Method::POST,
        "/api/codes/redeem",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "redeem-key-2"),
        ],
        Some(request),
    )
    .await;
    assert_ne!(exhausted.status, StatusCode::OK);
}

#[tokio::test]
async fn wanted_and_vault_checkout_idempotency_and_concurrent_revisions() {
    let (app, state) = test_app(104).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // Wanted ad create with idempotency key.
    let wanted_body = json!({
        "criteria": { "sku": STACK },
        "quantity": 2,
        "price_per_unit_cents": 100,
        "partial_fill": true,
        "duration_ms": 86_400_000,
        "title": "Idempotent wanted"
    });
    let wanted_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "wanted-key-1"),
    ];
    let wanted_first = send_json(
        &app,
        Method::POST,
        "/api/wanted",
        &wanted_headers,
        Some(wanted_body.clone()),
    )
    .await;
    assert_eq!(
        wanted_first.status,
        StatusCode::OK,
        "{:?}",
        wanted_first.json
    );
    let wanted_replay = send_json(
        &app,
        Method::POST,
        "/api/wanted",
        &wanted_headers,
        Some(wanted_body),
    )
    .await;
    assert_eq!(wanted_replay.status, StatusCode::OK);
    assert_eq!(wanted_replay.json, wanted_first.json);
    let mine = send_json(
        &app,
        Method::GET,
        "/api/wanted/my",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(mine.json["total"], 1);

    // Vault checkout with idempotency key.
    let detail = send_json(
        &app,
        Method::GET,
        &format!("/api/vault/items/{STACK}"),
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    let stock_before = detail.json["stock_units"].as_u64().expect("stock");
    let cart = json!({ "items": [{ "sku": STACK, "qty": 1 }] });
    let checkout_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "checkout-key-1"),
    ];
    let checkout_first = send_json(
        &app,
        Method::POST,
        "/api/vault/checkout",
        &checkout_headers,
        Some(cart.clone()),
    )
    .await;
    assert_eq!(
        checkout_first.status,
        StatusCode::OK,
        "{:?}",
        checkout_first.json
    );
    let checkout_replay = send_json(
        &app,
        Method::POST,
        "/api/vault/checkout",
        &checkout_headers,
        Some(cart),
    )
    .await;
    assert_eq!(checkout_replay.status, StatusCode::OK);
    assert_eq!(checkout_replay.json, checkout_first.json);
    let detail_after = send_json(
        &app,
        Method::GET,
        &format!("/api/vault/items/{STACK}"),
        &[],
        None,
    )
    .await;
    assert_eq!(
        detail_after.json["stock_units"].as_u64(),
        Some(stock_before - 1)
    );

    // Concurrent mutations serialize through the commit lock and each response
    // reports a distinct revision, with the highest one persisted.
    let baseline_revision = state.world.lock().await.revision;
    let headers = [("Cookie", cookie.as_str())];
    let (left, right) = tokio::join!(
        send_json(
            &app,
            Method::POST,
            "/api/wanted",
            &headers,
            Some(json!({
                "criteria": { "sku": STACK },
                "quantity": 1,
                "price_per_unit_cents": 100,
                "partial_fill": true,
                "duration_ms": 86_400_000
            }))
        ),
        send_json(
            &app,
            Method::POST,
            "/api/wanted",
            &headers,
            Some(json!({
                "criteria": { "sku": STACK },
                "quantity": 1,
                "price_per_unit_cents": 101,
                "partial_fill": true,
                "duration_ms": 86_400_000
            }))
        )
    );
    assert_eq!(left.status, StatusCode::OK, "{:?}", left.json);
    assert_eq!(right.status, StatusCode::OK, "{:?}", right.json);
    let left_revision = left.json["revision"].as_u64().expect("left revision");
    let right_revision = right.json["revision"].as_u64().expect("right revision");
    assert!(left_revision > baseline_revision);
    assert!(right_revision > baseline_revision);
    assert_ne!(left_revision, right_revision);
    let expected_highest = left_revision.max(right_revision);
    assert_eq!(expected_highest - left_revision.min(right_revision), 1);
    let stored = state.store.load().await.expect("load").expect("snapshot");
    assert_eq!(stored.revision, expected_highest);
    let me = send_json(
        &app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert!(me.json["balances"]["vault_cents"].as_i64().is_some());
}

#[tokio::test]
async fn exchange_offer_idempotency_does_not_duplicate_settlement() {
    let (app, state) = test_app(105).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let detail = send_json(
        &app,
        Method::GET,
        "/api/exchange/partners/trade_desk",
        &[],
        None,
    )
    .await;
    let inventory = detail.json["inventory"].as_array().expect("inventory");
    let stack = inventory
        .iter()
        .find(|item| item["kind"] == "stack" && item["qty"].as_u64().unwrap_or(0) > 0)
        .expect("trade desk stack");
    let sku = stack["sku"].as_str().expect("sku");
    let unit_value = stack["fvm_cents"].as_i64().expect("fvm");
    let request = json!({
        "partner_id": "trade_desk",
        "receive_stacks": [{ "sku": sku, "qty": 1 }],
        "profile_topup_cents": unit_value * 120 / 100,
    });
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "exchange-offer-1"),
    ];
    let first = send_json(
        &app,
        Method::POST,
        "/api/exchange/offers",
        &headers,
        Some(request.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    let tape_before = send_json(&app, Method::GET, "/api/tape?venue=exchange", &[], None).await;
    let tape_total_before = tape_before.json["total"].as_u64().unwrap_or(0);
    let revision_after_first = state.world.lock().await.revision;

    let replay = send_json(
        &app,
        Method::POST,
        "/api/exchange/offers",
        &headers,
        Some(request),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, first.json);
    assert_eq!(state.world.lock().await.revision, revision_after_first);
    let tape_after = send_json(&app, Method::GET, "/api/tape?venue=exchange", &[], None).await;
    assert_eq!(
        tape_after.json["total"].as_u64().unwrap_or(0),
        tape_total_before,
        "replayed offer must not create another tape print"
    );
}

#[tokio::test]
async fn same_idempotency_key_is_isolated_across_profiles() {
    let store = Arc::new(ToggleFailStore::default());
    let (app, _state) = helper_app_with_store(106, store).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    grant_market_funds(&app, &alice, 50_000).await;
    let body = order_body(100);
    let key_headers = [
        ("Cookie", alice_cookie.as_str()),
        ("X-Idempotency-Key", "shared-key"),
    ];
    let alice_first = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &key_headers,
        Some(body.clone()),
    )
    .await;
    assert_eq!(alice_first.status, StatusCode::OK, "{:?}", alice_first.json);
    let alice_order_id = alice_first.json["order"]["id"]
        .as_str()
        .expect("alice order id")
        .to_string();

    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    grant_market_funds(&app, &bob, 50_000).await;
    let bob_headers = [
        ("Cookie", bob_cookie.as_str()),
        ("X-Idempotency-Key", "shared-key"),
    ];
    let bob_first = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &bob_headers,
        Some(body),
    )
    .await;
    assert_eq!(bob_first.status, StatusCode::OK, "{:?}", bob_first.json);
    let bob_order_id = bob_first.json["order"]["id"]
        .as_str()
        .expect("bob order id")
        .to_string();
    assert_ne!(alice_order_id, bob_order_id);
    assert_ne!(bob_first.json, alice_first.json);
    let bob_orders = send_json(
        &app,
        Method::GET,
        "/api/market/orders",
        &[("Cookie", bob_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(bob_orders.json["total"], 1);
    assert_eq!(bob_orders.json["items"][0]["id"], bob_order_id);

    // Alice's own retry still replays her original response, not Bob's.
    let (alice_cookie_again, _) = select_profile(&app, &alice, true).await;
    let alice_replay = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[
            ("Cookie", alice_cookie_again.as_str()),
            ("X-Idempotency-Key", "shared-key"),
        ],
        Some(order_body(100)),
    )
    .await;
    assert_eq!(alice_replay.status, StatusCode::OK);
    assert_eq!(alice_replay.json, alice_first.json);
    let alice_orders = send_json(
        &app,
        Method::GET,
        "/api/market/orders",
        &[("Cookie", alice_cookie_again.as_str())],
        None,
    )
    .await;
    assert_eq!(alice_orders.json["total"], 1);
    assert_eq!(alice_orders.json["items"][0]["id"], alice_order_id);
}

#[tokio::test]
async fn concurrent_same_idempotency_key_commits_once_and_replays() {
    let store = Arc::new(ToggleFailStore::default());
    let (app, _state) = helper_app_with_store(107, store.clone()).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    grant_market_funds(&app, &alice, 50_000).await;
    let saves_before = store.saves.load(Ordering::SeqCst);
    let body = order_body(100);
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "concurrent-same-key"),
    ];
    let (left, right) = tokio::join!(
        send_json(
            &app,
            Method::POST,
            "/api/market/orders",
            &headers,
            Some(body.clone())
        ),
        send_json(
            &app,
            Method::POST,
            "/api/market/orders",
            &headers,
            Some(body)
        )
    );
    assert_eq!(left.status, StatusCode::OK, "{:?}", left.json);
    assert_eq!(right.status, StatusCode::OK, "{:?}", right.json);
    assert_eq!(left.json, right.json);
    assert_eq!(right.json["order"]["status"], "open");
    assert_eq!(
        store.saves.load(Ordering::SeqCst) - saves_before,
        1,
        "concurrent identical-key request must commit/save only once"
    );
    let orders = send_json(
        &app,
        Method::GET,
        "/api/market/orders",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(orders.json["total"], 1);
    assert_eq!(orders.json["items"][0]["id"], left.json["order"]["id"]);
    let stored = store.peek().await.expect("snapshot");
    assert_eq!(stored.revision, left.json["revision"].as_u64().unwrap_or(0));
}

#[tokio::test]
async fn expired_exchange_offer_accept_save_failure_rolls_back_expiry() {
    let store = Arc::new(ToggleFailStore::default());
    let (app, state) = helper_app_with_store(108, store.clone()).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let minted = send_json(
        &app,
        Method::POST,
        "/api/test/items",
        &[],
        Some(json!({ "profile_id": alice, "sku": STACK, "quantity": 1 })),
    )
    .await;
    assert_eq!(minted.status, StatusCode::OK, "{:?}", minted.json);
    let sent = send_json(
        &app,
        Method::POST,
        "/api/exchange/offers",
        &[("Cookie", alice_cookie.as_str())],
        Some(json!({
            "partner_id": format!("profile_{bob}"),
            "give_stacks": [{ "sku": STACK, "qty": 1 }],
            "partner_topup_cents": 10_000,
        })),
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json);
    let offer_id = sent.json["id"].as_str().expect("offer id").to_string();
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        if let Some(offer) = world.exchange.offers.get_mut(&offer_id) {
            offer.expires_at_ms = now;
        }
    }
    let world_before = state.world.lock().await.clone();
    let stored_before = store.peek().await.expect("snapshot");

    store.fail_next_save();
    let failed = send_json(
        &app,
        Method::POST,
        &format!("/api/exchange/offers/{offer_id}/accept"),
        &[("Cookie", bob_cookie.as_str())],
        Some(json!({})),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");
    assert_eq!(state.world.lock().await.clone(), world_before);
    let stored_after = store.peek().await.expect("snapshot");
    assert_eq!(stored_after.revision, stored_before.revision);
    assert_eq!(stored_after.state, stored_before.state);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // Retry now persists the expiry transition and returns the domain error.
    let rejected = send_json(
        &app,
        Method::POST,
        &format!("/api/exchange/offers/{offer_id}/accept"),
        &[("Cookie", bob_cookie.as_str())],
        Some(json!({})),
    )
    .await;
    assert_eq!(rejected.status, StatusCode::CONFLICT);
    assert_eq!(rejected.json["error"]["code"], "offer_not_pending");
    let detail = send_json(
        &app,
        Method::GET,
        &format!("/api/exchange/offers/{offer_id}"),
        &[("Cookie", bob_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(detail.json["offer"]["status"], "expired");
    let stored = store.peek().await.expect("snapshot");
    assert_eq!(
        stored.revision,
        detail.json["revision"].as_u64().unwrap_or(0)
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}

async fn operator_post(app: &Router, uri: &str, body: Value) -> common::TestResponse {
    let auth = bearer(OPERATOR_KEY);
    send_json(
        app,
        Method::POST,
        uri,
        &[("Authorization", auth.as_str())],
        Some(body),
    )
    .await
}

#[tokio::test]
async fn injected_save_failure_rolls_back_profile_purge_and_noop_skips_save() {
    let store = Arc::new(ToggleFailStore::default());
    let (app, state) = helper_app_with_store(112, store.clone()).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let retired = operator_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        json!({}),
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK, "{:?}", retired.json);
    let before_world = state.world.lock().await.clone();
    let before_stored = store.peek().await.expect("persisted baseline");

    store.fail_next_save();
    let failed = operator_post(
        &app,
        "/api/operator/profiles/purge",
        json!({ "profile_ids": [alice] }),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");
    assert_eq!(
        state.world.lock().await.clone(),
        before_world,
        "failed purge save must not leave a phantom removal or cleanup"
    );
    let after_stored = store.peek().await.expect("persisted snapshot");
    assert_eq!(after_stored.revision, before_stored.revision);
    assert_eq!(after_stored.state, before_stored.state);
    assert!(state.world.lock().await.profile(&alice).is_some());
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // Retry commits the purge atomically.
    let purged = operator_post(
        &app,
        "/api/operator/profiles/purge",
        json!({ "profile_ids": [alice] }),
    )
    .await;
    assert_eq!(purged.status, StatusCode::OK, "{:?}", purged.json);
    assert_eq!(purged.json["purged_count"], 1);
    assert_eq!(purged.json["purged_profile_ids"], json!([alice]));
    assert!(state.world.lock().await.profile(&alice).is_none());
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);

    // A true no-op purge does not serialize/save again.
    let saves_before = store.saves.load(Ordering::SeqCst);
    let noop = operator_post(
        &app,
        "/api/operator/profiles/purge",
        json!({ "profile_ids": [alice] }),
    )
    .await;
    assert_eq!(noop.status, StatusCode::OK, "{:?}", noop.json);
    assert_eq!(noop.json["purged_count"], 0);
    assert_eq!(store.saves.load(Ordering::SeqCst), saves_before);
}

#[tokio::test]
async fn skipped_non_quiesced_cleanup_mutation_persists_with_zero_purged() {
    let store = Arc::new(ToggleFailStore::default());
    let (app, state) = helper_app_with_store(113, store.clone()).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let instance_id = {
        let mut world = state.world.lock().await;
        world
            .mint_instance(
                &alice,
                "skin-24736fc09703_fn_normal",
                100_000,
                None,
                None,
                100,
                "test",
                None,
                None,
            )
            .expect("instance")
    };
    let retired = operator_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        json!({}),
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK, "{:?}", retired.json);
    {
        let mut world = state.world.lock().await;
        world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance")
            .escrow_order_id = Some("orphan-escrow".to_string());
        world
            .profile_mut(&alice)
            .expect("profile")
            .watchlist
            .insert("orphan-watch".to_string());
    }
    let before_revision = state.world.lock().await.revision;
    let saves_before = store.saves.load(Ordering::SeqCst);
    let skipped = operator_post(
        &app,
        "/api/operator/profiles/purge",
        json!({ "profile_ids": [alice] }),
    )
    .await;
    assert_eq!(skipped.status, StatusCode::OK, "{:?}", skipped.json);
    assert_eq!(skipped.json["purged_count"], 0);
    assert_eq!(skipped.json["purged_profile_ids"], json!([]));
    // Cleanup cleared watchlist (revision changed) and must persist even
    // though the non-quiesced profile was skipped.
    assert!(skipped.json["revision"].as_u64().unwrap_or(0) > before_revision);
    assert_eq!(store.saves.load(Ordering::SeqCst), saves_before + 1);
    let world = state.world.lock().await;
    assert!(world.profile(&alice).is_some());
    assert!(world.profile(&alice).expect("profile").watchlist.is_empty());
    assert_eq!(
        world
            .inventory
            .instances
            .get(&instance_id)
            .expect("instance")
            .escrow_order_id
            .as_deref(),
        Some("orphan-escrow")
    );
}
