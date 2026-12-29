//! Heartbeat latency/correctness regressions: heartbeat must not wait for
//! `save_lock` and must survive a concurrent commit swapping in a trial world
//! cloned before the heartbeat arrived.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::{
    align_fresh_world_clock, create_profile, select_profile, send_json, test_app, test_config,
};
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::json;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::clock::idle_check_once;
use server::state::{AppState, now_ms};
use tokio::sync::Semaphore;

async fn post_heartbeat(app: &axum::Router, cookie: &str) -> common::TestResponse {
    send_json(
        app,
        Method::POST,
        "/api/session/heartbeat",
        &[("Cookie", cookie)],
        None,
    )
    .await
}

#[tokio::test]
async fn heartbeat_does_not_wait_for_save_lock() {
    let (app, state) = test_app(41).await;
    let alice = create_profile(&app, "Lock Free Heartbeat", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    let _save_guard = state.save_lock.lock().await;
    let response = tokio::time::timeout(Duration::from_secs(2), post_heartbeat(&app, &cookie))
        .await
        .expect("heartbeat must not wait for save_lock while it is held");
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    assert_eq!(response.json["ok"], true);
    assert_eq!(response.json["session"]["profile_id"], alice);
}

struct SaveGate {
    armed: AtomicBool,
    entered: Semaphore,
    release: Semaphore,
}

impl SaveGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            armed: AtomicBool::new(false),
            entered: Semaphore::new(0),
            release: Semaphore::new(0),
        })
    }

    fn arm(&self) {
        self.armed.store(true, Ordering::SeqCst);
    }

    async fn wait_entered(&self) {
        tokio::time::timeout(Duration::from_secs(2), self.entered.acquire())
            .await
            .expect("mutation must reach gated save")
            .expect("enter permit")
            .forget();
    }

    fn release_one(&self) {
        self.release.add_permits(1);
    }
}

struct GatedStore {
    inner: MemoryWorldStore,
    gate: Arc<SaveGate>,
}

#[async_trait]
impl WorldStore for GatedStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        if self.gate.armed.load(Ordering::SeqCst) {
            self.gate.entered.add_permits(1);
            self.gate
                .release
                .acquire()
                .await
                .expect("release permit")
                .forget();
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

async fn app_with_gated_store(
    seed: u64,
) -> (axum::Router, AppState, Arc<GatedStore>, Arc<SaveGate>) {
    let gate = SaveGate::new();
    let store = Arc::new(GatedStore {
        inner: MemoryWorldStore::new(),
        gate: Arc::clone(&gate),
    });
    let state = bootstrap_with_store(test_config(seed), store.clone())
        .await
        .expect("bootstrap gated store app");
    align_fresh_world_clock(&state).await;
    let app = build_router(state.clone());
    (app, state, store, gate)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn heartbeat_survives_trial_world_swap_during_commit() {
    let (app, state, _store, gate) = app_with_gated_store(42).await;
    let alice = create_profile(&app, "Trial Swap Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    gate.arm();
    let mutation_app = app.clone();
    let mutation_cookie = cookie.clone();
    let mutation = tokio::spawn(async move {
        send_json(
            &mutation_app,
            Method::POST,
            "/api/world/speed",
            &[("Cookie", mutation_cookie.as_str())],
            Some(json!({ "speed": 25 })),
        )
        .await
    });
    gate.wait_entered().await;

    let heartbeat = tokio::time::timeout(Duration::from_secs(2), post_heartbeat(&app, &cookie))
        .await
        .expect("heartbeat must not wait for an in-flight commit holding save_lock");
    assert_eq!(heartbeat.status, StatusCode::OK, "{:?}", heartbeat.json);
    let heartbeat_ms = heartbeat.json["session"]["last_heartbeat_ms"]
        .as_i64()
        .expect("heartbeat timestamp");

    gate.release_one();
    let mutation_response = tokio::time::timeout(Duration::from_secs(5), mutation)
        .await
        .expect("mutation commit completes")
        .expect("mutation task");
    assert_eq!(
        mutation_response.status,
        StatusCode::OK,
        "{:?}",
        mutation_response.json
    );

    let world = state.world.lock().await;
    let active = world.active_session.as_ref().expect("active session");
    assert!(
        active.last_heartbeat_ms >= heartbeat_ms,
        "trial world swap reverted heartbeat: {} < {heartbeat_ms}",
        active.last_heartbeat_ms
    );
    assert_eq!(world.speed, 25);
}

#[tokio::test]
async fn idle_check_merges_pending_runtime_heartbeat_after_stale_world_restore() {
    let (app, state) = test_app(43).await;
    let alice = create_profile(&app, "Idle Merge Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // Simulate the state a commit cloned before the heartbeat: the stale world
    // is already past the 30 s inactivity window.
    let stale_world = {
        let mut world = state.world.lock().await;
        world
            .active_session
            .as_mut()
            .expect("active session")
            .last_heartbeat_ms = now_ms().saturating_sub(31_000);
        world.clone()
    };

    let heartbeat = post_heartbeat(&app, &cookie).await;
    assert_eq!(heartbeat.status, StatusCode::OK, "{:?}", heartbeat.json);
    let heartbeat_ms = heartbeat.json["session"]["last_heartbeat_ms"]
        .as_i64()
        .expect("heartbeat timestamp");

    // Restore the stale trial without reconciling it, mirroring a swap before
    // the runtime heartbeat merge existed.
    {
        let mut world = state.world.lock().await;
        *world = stale_world;
    }

    idle_check_once(&state).await;
    let world = state.world.lock().await;
    let active = world
        .active_session
        .as_ref()
        .expect("session must stay active because the runtime heartbeat is newer");
    assert!(
        active.last_heartbeat_ms >= heartbeat_ms,
        "idle check did not merge runtime heartbeat: {} < {heartbeat_ms}",
        active.last_heartbeat_ms
    );
}
