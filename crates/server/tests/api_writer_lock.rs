//! Single-writer guard behavior for the server without PostgreSQL.

mod common;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::{create_profile, send_json, test_config};
use persistence::{
    MemoryWorldStore, StoreError, StoredWorld, WRITER_ADVISORY_LOCK_KEY, WorldStore, WriterGuard,
};
use serde_json::json;
use server::app::build_router;
use server::bootstrap::{BootstrapError, bootstrap_with_store};

#[derive(Default)]
struct FakeGuardState {
    healthy: AtomicBool,
    probe_fails: AtomicBool,
    released: AtomicBool,
    events: Mutex<Vec<&'static str>>,
}

impl FakeGuardState {
    fn new() -> Arc<Self> {
        let state = Arc::new(Self::default());
        state.healthy.store(true, Ordering::SeqCst);
        state
    }

    fn record(&self, event: &'static str) {
        self.events.lock().expect("event log lock").push(event);
    }

    fn events(&self) -> Vec<&'static str> {
        self.events.lock().expect("event log lock").clone()
    }

    fn clear_events(&self) {
        self.events.lock().expect("event log lock").clear();
    }
}

struct FakeWriterGuard(Arc<FakeGuardState>);

#[async_trait]
impl WriterGuard for FakeWriterGuard {
    fn is_healthy(&self) -> bool {
        self.0.healthy.load(Ordering::SeqCst)
    }

    async fn check_health(&self) -> Result<(), StoreError> {
        if self.is_healthy() && !self.0.probe_fails.load(Ordering::SeqCst) {
            Ok(())
        } else {
            self.0.healthy.store(false, Ordering::SeqCst);
            Err(StoreError::WriterLockLost("injected lock loss".into()))
        }
    }

    async fn release(&self) -> Result<(), StoreError> {
        self.0.record("release");
        self.0.healthy.store(false, Ordering::SeqCst);
        self.0.released.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct ControlledStore {
    inner: MemoryWorldStore,
    guard: Arc<FakeGuardState>,
    fail_acquire: bool,
    fail_next_save: AtomicBool,
    loads: AtomicU32,
    saves: AtomicU32,
}

impl ControlledStore {
    fn new() -> (Arc<Self>, Arc<FakeGuardState>) {
        let guard = FakeGuardState::new();
        let store = Arc::new(Self {
            inner: MemoryWorldStore::new(),
            guard: Arc::clone(&guard),
            fail_acquire: false,
            fail_next_save: AtomicBool::new(false),
            loads: AtomicU32::new(0),
            saves: AtomicU32::new(0),
        });
        (store, guard)
    }

    fn failing_lock() -> (Arc<Self>, Arc<FakeGuardState>) {
        let guard = FakeGuardState::new();
        let store = Arc::new(Self {
            inner: MemoryWorldStore::new(),
            guard: Arc::clone(&guard),
            fail_acquire: true,
            fail_next_save: AtomicBool::new(false),
            loads: AtomicU32::new(0),
            saves: AtomicU32::new(0),
        });
        (store, guard)
    }

    fn fail_next_save(&self) {
        self.fail_next_save.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl WorldStore for ControlledStore {
    async fn acquire_writer_guard(&self) -> Result<Option<Box<dyn WriterGuard>>, StoreError> {
        if self.fail_acquire {
            return Err(StoreError::WriterLockHeld {
                key: WRITER_ADVISORY_LOCK_KEY,
            });
        }
        self.guard.record("acquire");
        Ok(Some(Box::new(FakeWriterGuard(Arc::clone(&self.guard)))))
    }

    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.saves.fetch_add(1, Ordering::SeqCst);
        self.guard.record("save");
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected final-save failure".into(),
            ));
        }
        self.inner.save(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.guard.record("replace");
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }
}

#[tokio::test]
async fn memory_store_reports_writer_lock_not_applicable() {
    let state = bootstrap_with_store(test_config(301), Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap memory store");
    assert!(state.writer_guard.is_none());
    let app = build_router(state);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["ready"], true);
    assert_eq!(ready.json["writer_lock"], "not_applicable");
    assert!(ready.json.get("reason").is_none());
}

#[tokio::test]
async fn startup_fails_fast_with_actionable_error_when_writer_lock_unavailable() {
    let (store, guard) = ControlledStore::failing_lock();
    let err = bootstrap_with_store(test_config(302), store.clone())
        .await
        .err()
        .expect("lock acquisition failure must abort bootstrap");
    match &err {
        BootstrapError::Store(StoreError::WriterLockHeld { key }) => {
            assert_eq!(*key, WRITER_ADVISORY_LOCK_KEY);
        }
        other => panic!("expected Store(WriterLockHeld), got {other:?}"),
    }
    let message = err.to_string();
    assert!(message.contains("another vault730-server instance already holds"));
    assert!(message.contains("only one API writer may run per database"));
    assert_eq!(
        store.loads.load(Ordering::SeqCst),
        0,
        "lock failure must abort before loading or saving the world"
    );
    assert_eq!(store.saves.load(Ordering::SeqCst), 0);
    assert!(!guard.released.load(Ordering::SeqCst));
}

#[tokio::test]
async fn lost_writer_lock_fails_readiness_and_rejects_mutations() {
    let (store, guard) = ControlledStore::new();
    let state = bootstrap_with_store(test_config(303), store.clone())
        .await
        .expect("bootstrap controlled store");
    let app = build_router(state.clone());

    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["writer_lock"], "ok");

    let _profile = create_profile(&app, "Healthy Writer", "standard").await;

    guard.healthy.store(false, Ordering::SeqCst);
    let not_ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(not_ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(not_ready.json["status"], "not_ready");
    assert_eq!(not_ready.json["ready"], false);
    assert_eq!(not_ready.json["writer_lock"], "lost");
    assert_eq!(not_ready.json["reason"], "writer_lock_lost");

    let health = send_json(&app, Method::GET, "/api/health", &[], None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["status"], "ok");

    let saves_before = store.saves.load(Ordering::SeqCst);
    let rejected = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({ "name": "Lost Writer", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(rejected.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(rejected.json["error"]["code"], "writer_lock_lost");
    assert_eq!(
        store.saves.load(Ordering::SeqCst),
        saves_before,
        "a lost writer lock must reject writes before any store save"
    );

    let still_not_ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(still_not_ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(still_not_ready.json["writer_lock"], "lost");
}

#[tokio::test]
async fn active_probe_failure_rejects_write_before_store_save() {
    let (store, guard) = ControlledStore::new();
    let state = bootstrap_with_store(test_config(306), store.clone())
        .await
        .expect("bootstrap controlled store");
    let app = build_router(state);
    guard.probe_fails.store(true, Ordering::SeqCst);
    let saves_before = store.saves.load(Ordering::SeqCst);

    let rejected = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({ "name": "Probe Failure", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(rejected.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(rejected.json["error"]["code"], "writer_lock_lost");
    assert_eq!(store.saves.load(Ordering::SeqCst), saves_before);
    assert!(!guard.healthy.load(Ordering::SeqCst));
}

#[tokio::test]
async fn shutdown_persists_final_snapshot_before_releasing_writer_lock() {
    let (store, guard) = ControlledStore::new();
    let state = bootstrap_with_store(test_config(304), store.clone())
        .await
        .expect("bootstrap controlled store");
    let app = build_router(state.clone());
    let profile_id = create_profile(&app, "Shutdown Order", "standard").await;

    {
        let mut world = state.world.lock().await;
        world.world_time_ms += 1;
    }
    guard.clear_events();
    let revision = state
        .finalize_shutdown(Vec::new())
        .await
        .expect("final persistence succeeds");
    assert_eq!(guard.events(), vec!["save", "release"]);
    assert!(guard.released.load(Ordering::SeqCst));
    assert!(!guard.healthy.load(Ordering::SeqCst));

    let stored = store.inner.peek().await.expect("persisted snapshot");
    assert_eq!(stored.revision, revision);
    assert!(stored.state["profiles"].as_array().is_some_and(|profiles| {
        profiles
            .iter()
            .any(|profile| profile["id"] == json!(profile_id))
    }));
}

#[tokio::test]
async fn shutdown_releases_writer_lock_even_when_final_save_fails() {
    let (store, guard) = ControlledStore::new();
    let state = bootstrap_with_store(test_config(305), store.clone())
        .await
        .expect("bootstrap controlled store");
    {
        let mut world = state.world.lock().await;
        world.world_time_ms += 1;
    }
    guard.clear_events();
    store.fail_next_save();
    let err = state
        .finalize_shutdown(Vec::new())
        .await
        .expect_err("injected final save failure must surface");
    assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(guard.events(), vec!["save", "release"]);
    assert!(guard.released.load(Ordering::SeqCst));
}
