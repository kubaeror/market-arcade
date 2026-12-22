//! I-1 regression tests: read-only, preview, dry-run and no-op requests must
//! not clone/persist or flush pending volatile clock changes into the store.

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;
use axum::Router;
use axum::http::{Method, StatusCode};
use common::{create_profile, select_profile, send_json, test_config, test_config_with_helpers};
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;

const KNIFE_SKU: &str = "skin-d4d2d91dc87b_fn_normal";
const STACK: &str = "sticker-34_stack";

#[derive(Default)]
struct CountingStore {
    inner: MemoryWorldStore,
    saves: AtomicU64,
}

impl CountingStore {
    fn save_count(&self) -> u64 {
        self.saves.load(Ordering::SeqCst)
    }

    async fn peek(&self) -> Option<StoredWorld> {
        self.inner.peek().await
    }
}

#[async_trait]
impl WorldStore for CountingStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.saves.fetch_add(1, Ordering::SeqCst);
        self.inner.save(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }
}

async fn app_with_store(seed: u64) -> (Router, AppState, Arc<CountingStore>) {
    let store = Arc::new(CountingStore::default());
    let state = bootstrap_with_store(test_config_with_helpers(seed, true), store.clone())
        .await
        .expect("bootstrap");
    let app = build_router(state.clone());
    (app, state, store)
}

/// Simulates an unpersisted clock/heartbeat update between saves.
async fn drift_volatile_clock(state: &AppState) {
    let mut world = state.world.lock().await;
    world.world_time_ms = world.world_time_ms.saturating_add(1_234);
    world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(1_234);
}

async fn assert_no_save(
    state: &AppState,
    store: &CountingStore,
    saves_before: u64,
    snapshot_before: &StoredWorld,
    revision_before: u64,
) {
    assert_eq!(
        store.save_count(),
        saves_before,
        "no-op/read-only request must not call WorldStore::save"
    );
    let snapshot_after = store.peek().await.expect("snapshot");
    assert_eq!(snapshot_after.revision, snapshot_before.revision);
    assert_eq!(
        snapshot_after.state, snapshot_before.state,
        "no-op/read-only request must not persist volatile clock changes"
    );
    let world = state.world.lock().await;
    assert_eq!(world.revision, revision_before);
}

async fn post_cookie(app: &Router, uri: &str, cookie: &str, body: Value) -> common::TestResponse {
    send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await
}

#[tokio::test]
async fn read_only_preview_dry_run_and_noop_paths_never_persist() {
    let (app, state, store) = app_with_store(201).await;
    let alice = create_profile(&app, "Noop Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // Mint a unique item for the public lazy pedigree GET.
    let minted = send_json(
        &app,
        Method::POST,
        "/api/test/items",
        &[],
        Some(json!({
            "profile_id": alice,
            "sku": KNIFE_SKU,
            "quantity": 1,
        })),
    )
    .await;
    assert_eq!(minted.status, StatusCode::OK, "{:?}", minted.json);
    let knife_id = minted.json["instance_ids"][0]
        .as_str()
        .expect("knife id")
        .to_string();

    // First public pedigree read may activate provenance once.
    let first_pedigree = send_json(
        &app,
        Method::GET,
        &format!("/api/items/{knife_id}/pedigree"),
        &[],
        None,
    )
    .await;
    assert_eq!(
        first_pedigree.status,
        StatusCode::OK,
        "{:?}",
        first_pedigree.json
    );

    let saves_before = store.save_count();
    let snapshot_before = store.peek().await.expect("snapshot");
    let revision_before = state.world.lock().await.revision;
    drift_volatile_clock(&state).await;

    // Steady-state pedigree read is read-only: no save, no volatile flush.
    let second_pedigree = send_json(
        &app,
        Method::GET,
        &format!("/api/items/{knife_id}/pedigree"),
        &[],
        None,
    )
    .await;
    assert_eq!(second_pedigree.status, StatusCode::OK);
    assert_eq!(
        second_pedigree.json["revision"].as_u64(),
        Some(revision_before)
    );
    assert_no_save(
        &state,
        &store,
        saves_before,
        &snapshot_before,
        revision_before,
    )
    .await;

    // Dry-run auto-file preview is read-only.
    let dry = post_cookie(
        &app,
        "/api/inventory/rules/apply",
        &cookie,
        json!({ "dry_run": true }),
    )
    .await;
    assert_eq!(dry.status, StatusCode::OK, "{:?}", dry.json);
    assert_eq!(dry.json["dry_run"], true);
    assert_no_save(
        &state,
        &store,
        saves_before,
        &snapshot_before,
        revision_before,
    )
    .await;

    // Create one journal note (real mutation), then verify identical repeat and
    // missing delete are no-ops that never flush volatile clock changes.
    let note_body = json!({ "note": "hold the line" });
    let created = send_json(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-1",
        &[("Cookie", cookie.as_str())],
        Some(note_body.clone()),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.json);
    let saves_after_note = store.save_count();
    assert!(saves_after_note > saves_before);
    let snapshot_after_note = store.peek().await.expect("snapshot");
    let revision_after_note = state.world.lock().await.revision;
    drift_volatile_clock(&state).await;

    let noop_note = send_json(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-1",
        &[("Cookie", cookie.as_str())],
        Some(note_body),
    )
    .await;
    assert_eq!(noop_note.status, StatusCode::OK);
    assert_eq!(
        noop_note.json["revision"].as_u64(),
        Some(revision_after_note)
    );
    assert_eq!(noop_note.json["note"], created.json["note"]);
    assert_no_save(
        &state,
        &store,
        saves_after_note,
        &snapshot_after_note,
        revision_after_note,
    )
    .await;

    let missing_delete = send_json(
        &app,
        Method::DELETE,
        "/api/trade-journal/missing-note",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(missing_delete.status, StatusCode::OK);
    assert_eq!(missing_delete.json["removed"], false);
    assert_no_save(
        &state,
        &store,
        saves_after_note,
        &snapshot_after_note,
        revision_after_note,
    )
    .await;

    // Marking a missing contact message read is a no-op (marked=false).
    let missing_message = post_cookie(
        &app,
        "/api/contacts/mina_park/messages/999999999/read",
        &cookie,
        json!({}),
    )
    .await;
    assert_eq!(
        missing_message.status,
        StatusCode::OK,
        "{:?}",
        missing_message.json
    );
    assert_eq!(missing_message.json["marked"], false);
    assert_no_save(
        &state,
        &store,
        saves_after_note,
        &snapshot_after_note,
        revision_after_note,
    )
    .await;

    // Second mark-all-notifications-read is a no-op.
    let _first_mark = post_cookie(
        &app,
        "/api/me/notifications/read",
        &cookie,
        json!({ "all": true }),
    )
    .await;
    let saves_after_marks = store.save_count();
    let snapshot_after_marks = store.peek().await.expect("snapshot");
    let revision_after_marks = state.world.lock().await.revision;
    drift_volatile_clock(&state).await;
    let second_mark = post_cookie(
        &app,
        "/api/me/notifications/read",
        &cookie,
        json!({ "all": true }),
    )
    .await;
    assert_eq!(second_mark.status, StatusCode::OK);
    assert_eq!(second_mark.json["marked_read"], 0);
    assert_no_save(
        &state,
        &store,
        saves_after_marks,
        &snapshot_after_marks,
        revision_after_marks,
    )
    .await;

    // Acking when no offline report exists is a no-op.
    {
        let mut world = state.world.lock().await;
        world.offline_reports.remove(&alice);
    }
    let ack = post_cookie(&app, "/api/offline-report/ack", &cookie, json!({})).await;
    assert_eq!(ack.status, StatusCode::OK, "{:?}", ack.json);
    assert!(ack.json["report"].is_null());
    assert_no_save(
        &state,
        &store,
        saves_after_marks,
        &snapshot_after_marks,
        revision_after_marks,
    )
    .await;

    // Idempotent replay after volatile drift: original body, no save.
    let order_body = json!({
        "kind": "limit",
        "side": "buy",
        "sku": STACK,
        "price_cents": 100,
        "qty": 1,
    });
    let order_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "noop-test-order"),
    ];
    let placed = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &order_headers,
        Some(order_body.clone()),
    )
    .await;
    assert_eq!(placed.status, StatusCode::OK, "{:?}", placed.json);
    let saves_after_order = store.save_count();
    let snapshot_after_order = store.peek().await.expect("snapshot");
    let revision_after_order = state.world.lock().await.revision;
    drift_volatile_clock(&state).await;
    let replay = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &order_headers,
        Some(order_body),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, placed.json);
    assert_no_save(
        &state,
        &store,
        saves_after_order,
        &snapshot_after_order,
        revision_after_order,
    )
    .await;

    // Normal mutating behavior still persists.
    let changed = send_json(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-1",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "thesis": "real update" })),
    )
    .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.json);
    assert!(
        changed.json["revision"].as_u64().unwrap_or(0) > revision_after_order,
        "real mutation must bump and persist revision"
    );
    assert!(store.save_count() > saves_after_order);
    let stored = store.peek().await.expect("snapshot");
    assert_eq!(
        stored.revision,
        changed.json["revision"].as_u64().unwrap_or(0)
    );
}

#[tokio::test]
async fn explicit_memory_bootstrap_still_works_with_counting_store() {
    let state = bootstrap_with_store(test_config(202), Arc::new(CountingStore::default()))
        .await
        .expect("bootstrap");
    assert_eq!(
        state.store.load().await.expect("load").map(|s| s.revision),
        Some(1)
    );
}

#[tokio::test]
async fn repeated_lot_watch_is_noop_without_save() {
    let (app, state, store) = app_with_store(203).await;
    let alice = create_profile(&app, "Watch Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let minted = send_json(
        &app,
        Method::POST,
        "/api/test/items",
        &[],
        Some(json!({ "profile_id": alice, "sku": STACK, "quantity": 2 })),
    )
    .await;
    assert_eq!(minted.status, StatusCode::OK, "{:?}", minted.json);
    let bundle = post_cookie(
        &app,
        "/api/lots/bundles",
        &cookie,
        json!({
            "stacks": [{ "sku": STACK, "qty": 2 }],
            "price_cents": 1000,
            "duration_days": 3,
            "title": "Watch test"
        }),
    )
    .await;
    assert_eq!(bundle.status, StatusCode::OK, "{:?}", bundle.json);
    let lot_id = bundle.json["id"].as_str().expect("lot id").to_string();
    let watched = post_cookie(
        &app,
        &format!("/api/lots/{lot_id}/watch"),
        &cookie,
        json!({ "watching": true }),
    )
    .await;
    assert_eq!(watched.status, StatusCode::OK, "{:?}", watched.json);
    assert_eq!(watched.json["watching"], true);
    let saves_before = store.save_count();
    let snapshot_before = store.peek().await.expect("snapshot");
    let revision_before = state.world.lock().await.revision;
    drift_volatile_clock(&state).await;
    let repeat = post_cookie(
        &app,
        &format!("/api/lots/{lot_id}/watch"),
        &cookie,
        json!({ "watching": true }),
    )
    .await;
    assert_eq!(repeat.status, StatusCode::OK, "{:?}", repeat.json);
    assert_eq!(repeat.json["watching"], true);
    assert_eq!(repeat.json["revision"].as_u64(), Some(revision_before));
    assert_no_save(
        &state,
        &store,
        saves_before,
        &snapshot_before,
        revision_before,
    )
    .await;

    // Unwatch is a real mutation and persists.
    let unwatched = post_cookie(
        &app,
        &format!("/api/lots/{lot_id}/watch"),
        &cookie,
        json!({ "watching": false }),
    )
    .await;
    assert_eq!(unwatched.status, StatusCode::OK, "{:?}", unwatched.json);
    assert_eq!(unwatched.json["watching"], false);
    assert!(store.save_count() > saves_before);
    assert!(state.world.lock().await.revision > revision_before);
}
