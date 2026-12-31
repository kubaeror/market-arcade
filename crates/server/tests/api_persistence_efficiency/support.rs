use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use axum::Router;
use axum::http::Method;
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::json;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tokio::sync::Semaphore;

use crate::common::{TestResponse, send_json, test_config_with_helpers};

struct ActiveSaveGuard<'a> {
    counter: &'a AtomicU64,
}

impl Drop for ActiveSaveGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) struct ControlledStore {
    inner: MemoryWorldStore,
    saves: AtomicU64,
    checkpoints: AtomicU64,
    replaces: AtomicU64,
    active_saves: AtomicU64,
    pub(super) max_concurrent_saves: AtomicU64,
    fail_next: AtomicBool,
    fail_replace_next: AtomicBool,
    conflict_next: AtomicBool,
    conflict_stored: AtomicU64,
    block_next: AtomicBool,
    block_replace_next: AtomicBool,
    block_next_journal_len: AtomicBool,
    journal_len_value: AtomicUsize,
    entered: tokio::sync::Notify,
    replace_entered: tokio::sync::Notify,
    journal_len_entered: tokio::sync::Notify,
    allow: Semaphore,
    allow_replace: Semaphore,
    allow_journal_len: Semaphore,
}

impl Default for ControlledStore {
    fn default() -> Self {
        Self {
            inner: MemoryWorldStore::new(),
            saves: AtomicU64::new(0),
            checkpoints: AtomicU64::new(0),
            replaces: AtomicU64::new(0),
            active_saves: AtomicU64::new(0),
            max_concurrent_saves: AtomicU64::new(0),
            fail_next: AtomicBool::new(false),
            fail_replace_next: AtomicBool::new(false),
            conflict_next: AtomicBool::new(false),
            conflict_stored: AtomicU64::new(0),
            block_next: AtomicBool::new(false),
            block_replace_next: AtomicBool::new(false),
            block_next_journal_len: AtomicBool::new(false),
            journal_len_value: AtomicUsize::new(0),
            entered: tokio::sync::Notify::new(),
            replace_entered: tokio::sync::Notify::new(),
            journal_len_entered: tokio::sync::Notify::new(),
            allow: Semaphore::new(0),
            allow_replace: Semaphore::new(0),
            allow_journal_len: Semaphore::new(0),
        }
    }
}

impl ControlledStore {
    pub(super) fn save_calls(&self) -> u64 {
        self.saves.load(Ordering::SeqCst)
    }

    pub(super) fn checkpoint_calls(&self) -> u64 {
        self.checkpoints.load(Ordering::SeqCst)
    }

    pub(super) fn replace_calls(&self) -> u64 {
        self.replaces.load(Ordering::SeqCst)
    }

    pub(super) fn fail_next_save(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }

    pub(super) fn fail_next_replace(&self) {
        self.fail_replace_next.store(true, Ordering::SeqCst);
    }

    pub(super) fn block_next_replace(&self) {
        self.block_replace_next.store(true, Ordering::SeqCst);
    }

    pub(super) async fn wait_for_blocked_replace(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.replace_entered.notified())
            .await
            .expect("store replace was entered");
    }

    pub(super) fn release_blocked_replace(&self) {
        self.allow_replace.add_permits(1);
    }

    pub(super) fn conflict_next_save_with(&self, stored: u64) {
        self.conflict_stored.store(stored, Ordering::SeqCst);
        self.conflict_next.store(true, Ordering::SeqCst);
    }

    pub(super) fn block_next_save(&self) {
        self.block_next.store(true, Ordering::SeqCst);
    }

    pub(super) async fn wait_for_blocked_save(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.entered.notified())
            .await
            .expect("store save was entered");
    }

    pub(super) fn release_blocked_save(&self) {
        self.allow.add_permits(1);
    }

    pub(super) fn set_journal_len(&self, len: usize) {
        self.journal_len_value.store(len, Ordering::SeqCst);
    }

    pub(super) fn block_next_journal_len(&self) {
        self.block_next_journal_len.store(true, Ordering::SeqCst);
    }

    pub(super) async fn wait_for_blocked_journal_len(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.journal_len_entered.notified())
            .await
            .expect("store journal_len was entered");
    }

    pub(super) fn release_blocked_journal_len(&self) {
        self.allow_journal_len.add_permits(1);
    }

    pub(super) async fn peek(&self) -> Option<StoredWorld> {
        self.inner.peek().await
    }
}

#[async_trait]
impl WorldStore for ControlledStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let active = self.active_saves.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_concurrent_saves
            .fetch_max(active, Ordering::SeqCst);
        let _guard = ActiveSaveGuard {
            counter: &self.active_saves,
        };
        self.saves.fetch_add(1, Ordering::SeqCst);
        if self.block_next.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            let permit = self
                .allow
                .acquire()
                .await
                .expect("blocked save release permit");
            permit.forget();
        }
        if self.fail_next.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected persistence failure".to_string(),
            ));
        }
        if self.conflict_next.swap(false, Ordering::SeqCst) {
            return Err(StoreError::RevisionConflict {
                stored: Some(self.conflict_stored.load(Ordering::SeqCst)),
                attempted: snapshot.revision,
            });
        }
        self.inner.save(snapshot).await
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let active = self.active_saves.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_concurrent_saves
            .fetch_max(active, Ordering::SeqCst);
        let _guard = ActiveSaveGuard {
            counter: &self.active_saves,
        };
        self.checkpoints.fetch_add(1, Ordering::SeqCst);
        self.inner.save_checkpoint(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let active = self.active_saves.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_concurrent_saves
            .fetch_max(active, Ordering::SeqCst);
        let _guard = ActiveSaveGuard {
            counter: &self.active_saves,
        };
        self.replaces.fetch_add(1, Ordering::SeqCst);
        if self.block_replace_next.swap(false, Ordering::SeqCst) {
            self.replace_entered.notify_one();
            let permit = self
                .allow_replace
                .acquire()
                .await
                .expect("blocked replace release permit");
            permit.forget();
        }
        if self.fail_replace_next.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected replace failure".to_string(),
            ));
        }
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }

    async fn journal_len(&self) -> Result<usize, StoreError> {
        if self.block_next_journal_len.swap(false, Ordering::SeqCst) {
            self.journal_len_entered.notify_one();
            let permit = self
                .allow_journal_len
                .acquire()
                .await
                .expect("blocked journal_len release permit");
            permit.forget();
        }
        Ok(self.journal_len_value.load(Ordering::SeqCst))
    }
}

pub(super) async fn app_with_store(
    store: Arc<ControlledStore>,
    seed: u64,
    interval_ms: Option<u64>,
) -> (Router, AppState) {
    let mut config = test_config_with_helpers(seed, true);
    config.tick_persist_interval_ms = interval_ms;
    let state = bootstrap_with_store(config, store)
        .await
        .expect("bootstrap controlled store app");
    let app = build_router(state.clone());
    (app, state)
}

async fn bump_tick_world(state: &AppState) {
    let _save_guard = state.save_lock.lock().await;
    let mut world = state.world.lock().await;
    let tick_ms = world.rules.tick_ms.max(1);
    world.world_time_ms = world.world_time_ms.saturating_add(tick_ms);
    world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(tick_ms);
    world.revision = world.revision.saturating_add(1);
}

pub(super) async fn request_tick(state: &AppState) {
    bump_tick_world(state).await;
    state.request_tick_persist();
}

pub(super) async fn wait_for_save_count(store: &ControlledStore, target: u64) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while store.save_calls() < target {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {target} saves (got {})",
            store.save_calls()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub(super) async fn assert_store_matches_live(
    state: &AppState,
    store: &ControlledStore,
) -> StoredWorld {
    let stored = store.peek().await.expect("stored snapshot");
    let live = state.world.lock().await.clone();
    assert_eq!(stored.revision, live.revision);
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    assert_eq!(
        stored_value,
        live.to_snapshot_value().expect("live snapshot")
    );
    let decoded = runtime::snapshot::decoded_world(&stored).expect("stored snapshot decodes");
    assert_eq!(
        decoded.to_snapshot_value().expect("decoded snapshot"),
        stored_value,
        "snapshot round-trip must preserve the exact payload"
    );
    stored
}

pub(super) fn journal_put(
    app: &Router,
    cookie: &str,
    tape_id: &str,
    note: &str,
) -> impl std::future::Future<Output = TestResponse> {
    let app = app.clone();
    let cookie = cookie.to_string();
    let body = json!({ "note": note });
    let uri = format!("/api/trade-journal/{tape_id}");
    async move {
        send_json(
            &app,
            Method::PUT,
            &uri,
            &[("Cookie", cookie.as_str())],
            Some(body),
        )
        .await
    }
}
