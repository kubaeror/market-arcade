//! Single-writer guard behavior for the server without PostgreSQL.

mod common;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(feature = "test-helpers")]
use std::time::Duration;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::{create_profile, select_profile, send_json, test_config};
use persistence::{
    MemoryWorldStore, StoreError, StoredWorld, WRITER_ADVISORY_LOCK_KEY, WorldStore, WriterGuard,
};
use runtime::snapshot::stored_world_from_value;
use serde_json::json;
use server::app::build_router;
use server::bootstrap::{BootstrapError, bootstrap_with_store};
use server::error::ApiError;
use server::state::now_ms;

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
    lose_lock_on_load: AtomicBool,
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
            lose_lock_on_load: AtomicBool::new(false),
            loads: AtomicU32::new(0),
            saves: AtomicU32::new(0),
        });
        (store, guard)
    }

    fn with_snapshot(snapshot: StoredWorld) -> (Arc<Self>, Arc<FakeGuardState>) {
        let guard = FakeGuardState::new();
        let store = Arc::new(Self {
            inner: MemoryWorldStore::with_snapshot(snapshot),
            guard: Arc::clone(&guard),
            fail_acquire: false,
            fail_next_save: AtomicBool::new(false),
            lose_lock_on_load: AtomicBool::new(false),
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
            lose_lock_on_load: AtomicBool::new(false),
            loads: AtomicU32::new(0),
            saves: AtomicU32::new(0),
        });
        (store, guard)
    }

    fn fail_next_save(&self) {
        self.fail_next_save.store(true, Ordering::SeqCst);
    }

    fn lose_lock_on_load(&self) {
        self.lose_lock_on_load.store(true, Ordering::SeqCst);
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
        let loaded = self.inner.load().await;
        if self.lose_lock_on_load.swap(false, Ordering::SeqCst) {
            self.guard.healthy.store(false, Ordering::SeqCst);
            self.guard.probe_fails.store(true, Ordering::SeqCst);
        }
        loaded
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
    let stored_value = stored.decoded_value().expect("decode persisted snapshot");
    assert!(stored_value["profiles"].as_array().is_some_and(|profiles| {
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
    assert_eq!(
        ApiError::from(err).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(guard.events(), vec!["save", "release"]);
    assert!(guard.released.load(Ordering::SeqCst));
}

async fn snapshot_without_active_session() -> StoredWorld {
    let state = bootstrap_with_store(test_config(340), Arc::new(MemoryWorldStore::new()))
        .await
        .expect("base memory state");
    let world = state.world.lock().await.clone();
    let value = world.to_snapshot_value().expect("snapshot value");
    stored_world_from_value(value, now_ms()).expect("stored snapshot")
}

async fn snapshot_with_active_session() -> StoredWorld {
    let state = bootstrap_with_store(test_config(341), Arc::new(MemoryWorldStore::new()))
        .await
        .expect("base memory state");
    let mut world = state.world.lock().await.clone();
    let profile = world
        .create_profile("Recovery", domain::Difficulty::Standard, None, now_ms())
        .expect("profile");
    world
        .select_session(&profile.id, false, now_ms())
        .expect("active session");
    let value = world.to_snapshot_value().expect("snapshot value");
    stored_world_from_value(value, now_ms()).expect("stored snapshot")
}

fn assert_bootstrap_lock_lost(err: &BootstrapError, message_part: &str) {
    match err {
        BootstrapError::Store(StoreError::WriterLockLost(message)) => {
            assert!(
                message.contains(message_part),
                "expected lock-loss detail {message_part:?}, got {message:?}"
            );
        }
        other => panic!("expected Store(WriterLockLost), got {other:?}"),
    }
    let display = err.to_string();
    assert!(
        display.contains("PostgreSQL writer lock lost"),
        "bootstrap error should clearly mention writer lock loss: {display}"
    );
}

#[tokio::test]
async fn bootstrap_fails_before_initial_save_when_lock_lost_during_load() {
    let (store, _guard) = ControlledStore::new();
    store.lose_lock_on_load();
    let err = bootstrap_with_store(test_config(342), store.clone())
        .await
        .err()
        .expect("lock loss during startup must abort bootstrap");
    assert_bootstrap_lock_lost(&err, "injected lock loss");
    assert_eq!(store.loads.load(Ordering::SeqCst), 1);
    assert_eq!(
        store.saves.load(Ordering::SeqCst),
        0,
        "no initial-world save may happen after lock loss"
    );
    assert!(store.inner.peek().await.is_none());
}

#[tokio::test]
async fn bootstrap_fails_before_recovery_save_when_lock_lost_during_load() {
    let snapshot = snapshot_with_active_session().await;
    let (store, _guard) = ControlledStore::with_snapshot(snapshot.clone());
    store.lose_lock_on_load();
    let err = bootstrap_with_store(test_config(343), store.clone())
        .await
        .err()
        .expect("lock loss before recovery save must abort bootstrap");
    assert_bootstrap_lock_lost(&err, "injected lock loss");
    assert_eq!(store.saves.load(Ordering::SeqCst), 0);
    assert_eq!(
        store.inner.peek().await.expect("snapshot intact"),
        snapshot,
        "failed recovery bootstrap must not overwrite the stored snapshot"
    );
}

#[tokio::test]
async fn bootstrap_fails_before_returning_state_when_lock_lost_without_save() {
    let snapshot = snapshot_without_active_session().await;
    let (store, _guard) = ControlledStore::with_snapshot(snapshot.clone());
    store.lose_lock_on_load();
    let err = bootstrap_with_store(test_config(344), store.clone())
        .await
        .err()
        .expect("lock loss during load must not yield a serving state");
    assert_bootstrap_lock_lost(&err, "injected lock loss");
    assert_eq!(store.saves.load(Ordering::SeqCst), 0);
    assert_eq!(store.inner.peek().await.expect("snapshot intact"), snapshot);
}

#[tokio::test]
async fn catchup_worker_exit_while_stuck_marks_readiness_not_ready() {
    let (store, _guard) = ControlledStore::new();
    let state = bootstrap_with_store(test_config(345), store)
        .await
        .expect("bootstrap");
    let app = build_router(state.clone());
    let profile_id = create_profile(&app, "Stuck Catchup", "standard").await;
    let (_, selected) = select_profile(&app, &profile_id, false).await;
    let session_id = selected["session"]["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    {
        let mut world = state.world.lock().await;
        world
            .active_session
            .as_mut()
            .expect("active session")
            .catching_up = true;
    }
    let handle = server::clock::spawn_catchup_task(state.clone(), session_id);
    handle.await.expect("worker task completes");

    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["ready"], false);
    assert_eq!(ready.json["writer_lock"], "ok");
    assert_eq!(ready.json["reason"], "catchup_worker_failed");
    let health = send_json(&app, Method::GET, "/api/health", &[], None).await;
    assert_eq!(health.status, StatusCode::OK);
}

#[tokio::test]
async fn keepalive_probe_failure_latches_lost_and_stops_background_workers() {
    let (store, guard) = ControlledStore::new();
    let state = bootstrap_with_store(test_config(346), store)
        .await
        .expect("bootstrap");
    let app = build_router(state.clone());
    let profile_id = create_profile(&app, "Frozen Workers", "standard").await;
    let _ = select_profile(&app, &profile_id, false).await;

    guard.probe_fails.store(true, Ordering::SeqCst);
    server::clock::writer_keepalive_once(&state).await;
    assert!(!state.writer_lock_healthy());
    assert!(!guard.healthy.load(Ordering::SeqCst));
    // Clearing the injected probe failure cannot flip the guard healthy again.
    guard.probe_fails.store(false, Ordering::SeqCst);
    server::clock::writer_keepalive_once(&state).await;
    assert!(!state.writer_lock_healthy());

    let before = state.world.lock().await.clone();
    server::clock::tick_once(&state).await;
    server::clock::idle_check_once(&state).await;
    let after = state.world.lock().await.clone();
    assert_eq!(
        before, after,
        "tick/idle workers must not advance or end sessions after lock loss"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["writer_lock"], "lost");
    assert_eq!(ready.json["reason"], "writer_lock_lost");
}

#[cfg(feature = "test-helpers")]
struct SlowGuard;

#[cfg(feature = "test-helpers")]
#[async_trait]
impl WriterGuard for SlowGuard {
    fn is_healthy(&self) -> bool {
        true
    }

    async fn check_health(&self) -> Result<(), StoreError> {
        tokio::time::sleep(Duration::from_secs(10)).await;
        Ok(())
    }

    async fn release(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

#[cfg(feature = "test-helpers")]
struct SlowGuardStore {
    inner: MemoryWorldStore,
}

#[cfg(feature = "test-helpers")]
#[async_trait]
impl WorldStore for SlowGuardStore {
    async fn acquire_writer_guard(&self) -> Result<Option<Box<dyn WriterGuard>>, StoreError> {
        Ok(Some(Box::new(SlowGuard)))
    }

    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.save(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }
}

#[cfg(feature = "test-helpers")]
#[tokio::test]
async fn ready_probes_are_concurrent_and_bounded_under_healthcheck_timeout() {
    let store = Arc::new(SlowGuardStore {
        inner: MemoryWorldStore::new(),
    });
    let state = bootstrap_with_store(test_config(347), store)
        .await
        .expect("bootstrap slow guard store");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind hanging listener");
    let addr = listener.local_addr().expect("listener addr");
    let accept_task = tokio::spawn(async move {
        let mut sockets = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            sockets.push(socket);
        }
    });
    let database =
        persistence::Database::connect_lazy(&format!("postgres://vault:vault@{addr}/vault"))
            .expect("lazy hanging database");
    state.set_database_for_tests(Some(Arc::new(database)));
    let app = build_router(state);

    let started = std::time::Instant::now();
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    let elapsed = started.elapsed();
    accept_task.abort();

    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["database"], "unavailable");
    assert_eq!(ready.json["writer_lock"], "lost");
    assert_eq!(
        ready.json["reason"],
        "database_unavailable,writer_lock_lost"
    );
    assert!(
        elapsed < Duration::from_millis(3_500),
        "readiness probes must run concurrently under bounded timeouts (took {elapsed:?}, sequential would be ~4s)"
    );
}
