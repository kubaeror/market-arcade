//! Task T62 chaos/crash-recovery tests using an injectable fault store and fake
//! writer guard (no PostgreSQL/network/production access required).

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use axum::Router;
use axum::http::{Method, StatusCode};
use common::{create_profile, send_json, test_config};
use persistence::{
    MemoryWorldStore, StoreError, StoredDelta, StoredWorld, WorldStore, WriterGuard,
};
use serde_json::json;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;

#[derive(Default)]
struct FaultGuard {
    healthy: Arc<AtomicBool>,
}

#[async_trait]
impl WriterGuard for FaultGuard {
    fn is_healthy(&self) -> bool {
        self.healthy.load(Ordering::SeqCst)
    }

    async fn check_health(&self) -> Result<(), StoreError> {
        if self.is_healthy() {
            Ok(())
        } else {
            Err(StoreError::WriterLockLost(
                "injected writer lock loss".into(),
            ))
        }
    }

    async fn release(&self) -> Result<(), StoreError> {
        self.healthy.store(false, Ordering::SeqCst);
        Ok(())
    }
}

struct FaultStore {
    inner: MemoryWorldStore,
    journal: bool,
    healthy: Arc<AtomicBool>,
    fail_next_save: AtomicBool,
    fail_next_append: AtomicBool,
    fail_load: AtomicBool,
}

impl FaultStore {
    fn new(inner: MemoryWorldStore, journal: bool) -> Arc<Self> {
        Arc::new(Self {
            inner,
            journal,
            healthy: Arc::new(AtomicBool::new(true)),
            fail_next_save: AtomicBool::new(false),
            fail_next_append: AtomicBool::new(false),
            fail_load: AtomicBool::new(false),
        })
    }

    fn fail_next_save(&self) {
        self.fail_next_save.store(true, Ordering::SeqCst);
    }

    fn fail_next_append(&self) {
        self.fail_next_append.store(true, Ordering::SeqCst);
    }

    fn lose_lock(&self) {
        self.healthy.store(false, Ordering::SeqCst);
    }
}

#[async_trait]
impl WorldStore for FaultStore {
    fn supports_journal(&self) -> bool {
        self.journal
    }

    async fn acquire_writer_guard(&self) -> Result<Option<Box<dyn WriterGuard>>, StoreError> {
        Ok(Some(Box::new(FaultGuard {
            healthy: Arc::clone(&self.healthy),
        })))
    }

    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        if self.fail_load.load(Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected database disconnect during load".into(),
            ));
        }
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected database disconnect during save".into(),
            ));
        }
        self.inner.save(snapshot).await
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected database disconnect during checkpoint".into(),
            ));
        }
        self.inner.save_checkpoint(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }

    async fn append_delta(&self, delta: StoredDelta) -> Result<(), StoreError> {
        if self.fail_next_append.swap(false, Ordering::SeqCst) {
            return Err(StoreError::Journal(
                "injected disconnect before durable append".into(),
            ));
        }
        self.inner.append_delta(delta).await
    }

    async fn load_journal(&self) -> Result<Vec<StoredDelta>, StoreError> {
        self.inner.load_journal().await
    }

    async fn journal_len(&self) -> Result<usize, StoreError> {
        self.inner.journal_len().await
    }
}

async fn boot(seed: u64, store: Arc<FaultStore>) -> (Router, server::state::AppState) {
    let state = bootstrap_with_store(test_config(seed), store)
        .await
        .expect("bootstrap fault app");
    let app = build_router(state.clone());
    (app, state)
}

#[tokio::test]
async fn crash_mid_commit_leaves_last_committed_state_and_restart_recovers() {
    let inner = MemoryWorldStore::new();
    let store = FaultStore::new(inner.clone(), true);
    let (app, state) = boot(601, Arc::clone(&store)).await;
    let alice = create_profile(&app, "Committed Alice", "standard").await;
    let baseline_live = state.world.lock().await.clone();
    let baseline_value = baseline_live
        .to_snapshot_value()
        .expect("baseline snapshot");
    let baseline_stored = store
        .inner
        .load()
        .await
        .expect("load baseline")
        .expect("baseline row");

    // Inject a disconnect at the journal append point of a new mutation:
    // the in-memory world and durable store must both remain at the last
    // committed revision and readiness must fail closed.
    store.fail_next_append();
    let failed = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({"name": "Uncommitted Bob", "difficulty": "standard"})),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        *state.world.lock().await,
        baseline_live,
        "failed durable append must not advance live world"
    );
    assert_eq!(
        store
            .inner
            .load()
            .await
            .expect("load after crash")
            .expect("row after crash")
            .decoded_value()
            .expect("decode"),
        baseline_value
    );
    assert_eq!(
        store.inner.load().await.expect("load").expect("row").state,
        baseline_stored.state,
        "failed mid-commit append must leave exact last committed envelope"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // Simulate a process kill: drop the app/state without a shutdown save and
    // restart against the same durable store. The last committed profile is
    // restored and the uncommitted one never appears.
    drop(app);
    drop(state);
    let restarted_store = FaultStore::new(inner.clone(), true);
    let (restarted_app, restarted_state) = boot(602, restarted_store).await;
    {
        let world = restarted_state.world.lock().await;
        assert_eq!(
            world.to_snapshot_value().expect("restart snapshot"),
            baseline_value
        );
        assert!(world.profile(&alice).is_some());
        assert!(
            world
                .profiles
                .iter()
                .all(|profile| profile.name != "Uncommitted Bob")
        );
    }

    // A subsequent committed mutation is durable through journal replay even
    // if the process dies before any shutdown checkpoint.
    let bob = create_profile(&restarted_app, "Durable Bob", "standard").await;
    let after_commit_revision = restarted_state.world.lock().await.revision;
    assert!(after_commit_revision > baseline_live.revision);
    drop(restarted_app);
    drop(restarted_state);
    let recovered = bootstrap_with_store(test_config(603), FaultStore::new(inner, true))
        .await
        .expect("restart replays committed journal");
    let world = recovered.world.lock().await;
    assert_eq!(world.revision, after_commit_revision);
    assert!(world.profile(&alice).is_some());
    assert!(world.profile(&bob).is_some());
}

#[tokio::test]
async fn lock_loss_fails_closed_for_readiness_and_writes_until_restart() {
    let inner = MemoryWorldStore::new();
    let store = FaultStore::new(inner.clone(), true);
    let (app, state) = boot(611, Arc::clone(&store)).await;
    let alice = create_profile(&app, "Lock Owner", "standard").await;
    assert_eq!(
        send_json(&app, Method::GET, "/api/ready", &[], None)
            .await
            .json["writer_lock"],
        "ok"
    );

    store.lose_lock();
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["writer_lock"], "lost");
    assert_eq!(ready.json["reason"], "writer_lock_lost");

    // Reads stay available; writes must be rejected before any store save.
    let profiles = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(profiles.status, StatusCode::OK);
    let stored_before = store.inner.load().await.expect("load").expect("row").state;
    let rejected = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({"name": "Lock Intruder", "difficulty": "standard"})),
    )
    .await;
    assert_eq!(rejected.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(rejected.json["error"]["code"], "writer_lock_lost");
    assert_eq!(
        store.inner.load().await.expect("load").expect("row").state,
        stored_before,
        "lock loss must reject before mutating the durable snapshot"
    );

    // Restart with a fresh healthy guard against the same durable store.
    drop(app);
    drop(state);
    let (restarted_app, restarted_state) = boot(612, FaultStore::new(inner, true)).await;
    let ready = send_json(&restarted_app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["writer_lock"], "ok");
    assert!(restarted_state.world.lock().await.profile(&alice).is_some());
}

#[tokio::test]
async fn failed_save_rolls_back_world_and_recovers_on_retry() {
    let inner = MemoryWorldStore::new();
    // Journal disabled forces the full-snapshot persistence path so the
    // injected save failure exercises snapshot rollback/readiness handling.
    let store = FaultStore::new(inner, false);
    let (app, state) = boot(621, Arc::clone(&store)).await;
    let _alice = create_profile(&app, "Stable Alice", "standard").await;
    let baseline_live = state.world.lock().await.clone();
    let baseline_stored = store.inner.load().await.expect("load").expect("row");

    store.fail_next_save();
    let failed = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({"name": "Rolled Back", "difficulty": "standard"})),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        *state.world.lock().await,
        baseline_live,
        "failed snapshot save must roll back the world"
    );
    assert_eq!(
        store.inner.load().await.expect("load").expect("row").state,
        baseline_stored.state,
        "failed snapshot save must leave last durable snapshot untouched"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // Retry succeeds, clears readiness failure and persists exact live state.
    let retried = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({"name": "Recovered Bob", "difficulty": "standard"})),
    )
    .await;
    assert_eq!(retried.status, StatusCode::CREATED);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    let stored = store.inner.load().await.expect("load").expect("row");
    assert_eq!(
        stored.decoded_value().expect("decode"),
        state
            .world
            .lock()
            .await
            .to_snapshot_value()
            .expect("snapshot")
    );
}
