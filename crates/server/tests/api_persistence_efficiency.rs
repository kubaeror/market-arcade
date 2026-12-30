//! P1-2 / H-1 snapshot persistence efficiency tests: serialization off the
//! world lock, coalesced tick cadence, stale-save safety, retries/readiness,
//! shutdown drain, snapshot parity/size and concurrent request/tick stress.

#![allow(
    clippy::items_after_statements,
    clippy::similar_names,
    clippy::too_many_lines
)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_config_with_helpers};
use engine::world::initialize_new_world;
use futures_util::future::join_all;
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::clock::tick_once;
use server::error::ApiError;
use server::state::{AppState, PersistOutcome, now_ms};
use tokio::sync::Semaphore;

struct ActiveSaveGuard<'a> {
    counter: &'a AtomicU64,
}

impl Drop for ActiveSaveGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

struct ControlledStore {
    inner: MemoryWorldStore,
    saves: AtomicU64,
    checkpoints: AtomicU64,
    replaces: AtomicU64,
    active_saves: AtomicU64,
    max_concurrent_saves: AtomicU64,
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
    fn save_calls(&self) -> u64 {
        self.saves.load(Ordering::SeqCst)
    }

    fn checkpoint_calls(&self) -> u64 {
        self.checkpoints.load(Ordering::SeqCst)
    }

    fn replace_calls(&self) -> u64 {
        self.replaces.load(Ordering::SeqCst)
    }

    fn fail_next_save(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }

    fn fail_next_replace(&self) {
        self.fail_replace_next.store(true, Ordering::SeqCst);
    }

    fn block_next_replace(&self) {
        self.block_replace_next.store(true, Ordering::SeqCst);
    }

    async fn wait_for_blocked_replace(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.replace_entered.notified())
            .await
            .expect("store replace was entered");
    }

    fn release_blocked_replace(&self) {
        self.allow_replace.add_permits(1);
    }

    fn conflict_next_save_with(&self, stored: u64) {
        self.conflict_stored.store(stored, Ordering::SeqCst);
        self.conflict_next.store(true, Ordering::SeqCst);
    }

    fn block_next_save(&self) {
        self.block_next.store(true, Ordering::SeqCst);
    }

    async fn wait_for_blocked_save(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.entered.notified())
            .await
            .expect("store save was entered");
    }

    fn release_blocked_save(&self) {
        self.allow.add_permits(1);
    }

    fn set_journal_len(&self, len: usize) {
        self.journal_len_value.store(len, Ordering::SeqCst);
    }

    fn block_next_journal_len(&self) {
        self.block_next_journal_len.store(true, Ordering::SeqCst);
    }

    async fn wait_for_blocked_journal_len(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.journal_len_entered.notified())
            .await
            .expect("store journal_len was entered");
    }

    fn release_blocked_journal_len(&self) {
        self.allow_journal_len.add_permits(1);
    }

    async fn peek(&self) -> Option<StoredWorld> {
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

async fn app_with_store(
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

async fn request_tick(state: &AppState) {
    bump_tick_world(state).await;
    state.request_tick_persist();
}

async fn wait_for_save_count(store: &ControlledStore, target: u64) {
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

async fn assert_store_matches_live(state: &AppState, store: &ControlledStore) -> StoredWorld {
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

fn journal_put(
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

#[tokio::test]
async fn slow_store_save_and_serialization_do_not_hold_world_lock() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 301, None).await;
    let alice = create_profile(&app, "Slow Save Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    // Mutation path: the store save blocks while the request is in flight.
    store.block_next_save();
    let mutation = {
        let app = app.clone();
        let cookie = cookie.clone();
        tokio::spawn(async move { journal_put(&app, &cookie, "slow-save-tape", "note").await })
    };
    store.wait_for_blocked_save().await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    let locked = tokio::time::timeout(Duration::from_millis(200), state.world.lock())
        .await
        .expect("world mutex must remain available during mutation store write");
    drop(locked);
    let status = tokio::time::timeout(
        Duration::from_millis(500),
        send_json(&app, Method::GET, "/api/world/status", &[], None),
    )
    .await
    .expect("read request must not block on persistence store write");
    assert_eq!(status.status, StatusCode::OK, "{:?}", status.json);
    store.release_blocked_save();
    let response = tokio::time::timeout(Duration::from_secs(5), mutation)
        .await
        .expect("mutation completes")
        .expect("mutation task");
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    assert_eq!(
        store.max_concurrent_saves.load(Ordering::SeqCst),
        1,
        "store saves must never overlap"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(
        stored.revision,
        response.json["revision"].as_u64().unwrap_or(0)
    );

    // Explicit persistence path: slow save must also keep the world unlocked.
    request_tick(&state).await;
    store.block_next_save();
    let persist = {
        let state = state.clone();
        tokio::spawn(async move { state.persist_world().await })
    };
    store.wait_for_blocked_save().await;
    let locked = tokio::time::timeout(Duration::from_millis(200), state.world.lock())
        .await
        .expect("world mutex must remain available during persisted snapshot write");
    drop(locked);
    store.release_blocked_save();
    let saved_revision = tokio::time::timeout(Duration::from_secs(5), persist)
        .await
        .expect("persist completes")
        .expect("persist task")
        .expect("persist succeeds");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, saved_revision);

    let stats = state.persistence_metrics();
    assert!(stats.save_attempted >= 2, "{stats:?}");
    assert!(stats.save_succeeded >= 2, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    assert!(stats.last_serialized_bytes > 0, "{stats:?}");
    assert_eq!(
        stats.last_serialized_bytes, stored.uncompressed_bytes,
        "uncompressed serialized byte counter"
    );
    assert_eq!(
        stats.last_stored_bytes,
        u64::try_from(stored.state.len()).expect("length fits"),
        "compressed stored byte counter"
    );
    assert!(
        stats.last_stored_bytes < stats.last_serialized_bytes,
        "stored envelope must be compressed: {stats:?}"
    );
    assert!(
        stats.last_save_duration_ms >= stats.last_store_save_ms,
        "{stats:?}"
    );
    assert!(stats.last_serialize_ms > 0 || stats.last_serialized_bytes > 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tick_once_waits_for_in_flight_trial_commit_without_losing_ticks() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 314, None).await;
    let alice = create_profile(&app, "Tick Commit Gate Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;
    let (initial_ticks, base_revision) = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(2));
        (world.ticks_processed, world.revision)
    };

    store.block_next_save();
    let mutation_app = app.clone();
    let mutation_cookie = cookie.clone();
    let mutation = tokio::spawn(async move {
        journal_put(&mutation_app, &mutation_cookie, "tick-commit-gate", "note").await
    });
    store.wait_for_blocked_save().await;

    // The mutation holds tick_commit_lock + save_lock and has released the
    // world mutex while its trial save is in flight. A ticker slice must wait
    // behind the trial commit rather than advancing the live world and then
    // being overwritten by the stale trial swap.
    let ticker_state = state.clone();
    let mut ticker = tokio::spawn(async move { tick_once(&ticker_state).await });
    match tokio::time::timeout(Duration::from_secs(2), &mut ticker).await {
        Err(_timeout) => {}
        Ok(completed) => panic!(
            "ticker must stay blocked on tick_commit_lock while the trial commit is in flight, but completed: {completed:?}"
        ),
    }
    {
        let world = state.world.lock().await;
        assert_eq!(
            world.ticks_processed, initial_ticks,
            "ticker must not advance while an in-flight trial commit owns tick_commit_lock"
        );
    }
    store.release_blocked_save();
    let mutation_response = tokio::time::timeout(Duration::from_secs(5), mutation)
        .await
        .expect("mutation completes")
        .expect("mutation task");
    assert_eq!(
        mutation_response.status,
        StatusCode::OK,
        "{:?}",
        mutation_response.json
    );
    tokio::time::timeout(Duration::from_secs(5), ticker)
        .await
        .expect("ticker completes after trial commit")
        .expect("ticker task");

    let world = state.world.lock().await;
    assert_eq!(
        world.ticks_processed,
        initial_ticks + 2,
        "trial swap must not drop ticks applied after the commit"
    );
    assert!(!world.online_batch_pending());
    assert!(
        world.revision > base_revision + 1,
        "both commit and tick batch revisions must survive"
    );
    let final_revision = world.revision;
    drop(world);
    let perf = state.observability.metrics().tick_perf_metrics();
    assert_eq!(perf.wait_save_lock_ms.count, 2);
    assert!(
        perf.wait_save_lock_ms.max >= 1,
        "ticker wait for tick/commit serialization must be recorded: {perf:?}"
    );
    let flushed = state
        .flush_tick_persist_if_due(now_ms().saturating_add(60_000))
        .await
        .expect("coalesced tick flush is due")
        .expect("coalesced tick flush succeeds");
    assert!(matches!(flushed, PersistOutcome::Saved(revision) if revision == final_revision));
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn coalesced_tick_saves_fold_bursts_with_fake_clock() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 302, Some(1500)).await;
    let saves_before = store.save_calls();

    const T0: i64 = 1_000_000;
    for _ in 0..20 {
        request_tick(&state).await;
    }
    assert_eq!(
        store.save_calls(),
        saves_before,
        "tick requests must not save synchronously"
    );
    assert!(state.tick_persist_pending());
    let stats = state.persistence_metrics();
    assert_eq!(stats.tick_persist_requests, 20);
    assert_eq!(stats.tick_persist_coalesced, 19);

    let first = state
        .flush_tick_persist_if_due(T0)
        .await
        .expect("first flush is due")
        .expect("first flush succeeds");
    assert!(matches!(first, PersistOutcome::Saved(_)), "{first:?}");
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before + 1);
    assert_store_matches_live(&state, &store).await;
    let stats = state.persistence_metrics();
    assert_eq!(stats.tick_persist_flushes, 1);
    assert_eq!(stats.save_succeeded, 1);
    assert!(stats.last_serialized_bytes > 0);
    assert!(stats.last_stored_bytes > 0);

    // One more tick: not due until the cadence fence elapses.
    request_tick(&state).await;
    assert!(state.flush_tick_persist_if_due(T0 + 100).await.is_none());
    assert!(state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before + 1);

    for _ in 0..5 {
        request_tick(&state).await;
    }
    assert!(state.flush_tick_persist_if_due(T0 + 1499).await.is_none());
    let second = state
        .flush_tick_persist_if_due(T0 + 1500)
        .await
        .expect("cadence fence passed")
        .expect("second flush succeeds");
    assert!(matches!(second, PersistOutcome::Saved(_)), "{second:?}");
    assert_eq!(store.save_calls(), saves_before + 2);
    assert_store_matches_live(&state, &store).await;
    let stats = state.persistence_metrics();
    assert_eq!(stats.tick_persist_requests, 26);
    assert_eq!(stats.tick_persist_coalesced, 24);
    assert_eq!(stats.tick_persist_flushes, 2);
    assert_eq!(stats.save_succeeded, 2);
    assert_eq!(stats.save_failed, 0);
}

#[tokio::test]
async fn failed_coalesced_tick_save_degrades_readiness_and_retries_with_bounded_backoff() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 303, Some(1500)).await;
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);

    request_tick(&state).await;
    store.fail_next_save();
    let failed = state
        .flush_tick_persist_if_due(1_000_000)
        .await
        .expect("attempt made")
        .expect_err("injected failure surfaces internally");
    assert_eq!(
        ApiError::from(failed).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(state.tick_persist_pending(), "failed tick save must re-arm");
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_failed, 1, "{stats:?}");
    assert_eq!(stats.save_succeeded, 0, "{stats:?}");
    let stored_after_failure = store.peek().await.expect("baseline snapshot");
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    assert!(
        state.flush_tick_persist_if_due(1_000_100).await.is_none(),
        "retries must wait for the next cadence"
    );
    // First retry is still at the configured base cadence, but a second
    // consecutive failure doubles the backoff to 2x base (3000 ms).
    store.fail_next_save();
    let second_failure = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("first retry due")
        .expect_err("injected second failure");
    assert_eq!(
        ApiError::from(second_failure).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(state.tick_persist_pending());
    assert!(
        state.flush_tick_persist_if_due(1_004_499).await.is_none(),
        "second consecutive failure must wait for doubled backoff (3000 ms)"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");
    let retried = state
        .flush_tick_persist_if_due(1_004_500)
        .await
        .expect("backoff retry due")
        .expect("retry succeeds");
    assert!(matches!(retried, PersistOutcome::Saved(_)), "{retried:?}");
    assert!(!state.tick_persist_pending());
    let stored = assert_store_matches_live(&state, &store).await;
    assert!(stored.revision > stored_after_failure.revision);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_failed, 2);
    assert_eq!(stats.save_succeeded, 1);
}

#[tokio::test]
async fn stale_coalesced_tick_save_is_dropped_and_retries_latest_without_degrading_readiness() {
    // `save_lock` makes an in-process stale revision conflict unreachable;
    // this injected conflict covers the defensive guard for an out-of-band or
    // concurrent store writer without relying on single-process scheduling.
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 304, Some(1500)).await;
    let live_revision = state.world.lock().await.revision;
    let newer_stored = live_revision + 50;

    request_tick(&state).await;
    store.conflict_next_save_with(newer_stored);
    let stale = state
        .flush_tick_persist_if_due(1_000_000)
        .await
        .expect("attempt made")
        .expect("stale conflict is handled");
    assert!(
        matches!(
            stale,
            PersistOutcome::Stale {
                stored: Some(stored),
                ..
            } if stored == newer_stored
        ),
        "{stale:?}"
    );
    assert!(state.tick_persist_pending(), "stale tick save re-arms");
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");

    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Saved(rev) if rev == newer_stored + 1),
        "{retried:?}"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, newer_stored + 1);
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1);
    assert_eq!(stats.save_failed, 0);
    assert_eq!(stats.save_succeeded, 1);
}

#[tokio::test]
async fn stale_coalesced_tick_serialized_off_save_lock_is_dropped_for_newer_commit() {
    let store = Arc::new(ControlledStore::default());
    // A non-empty journal at bootstrap leaves the cached fingerprint unknown
    // while the saved marker still matches the world. That forces the tick
    // snapshot through preparation (using a volatile revision bump) even
    // though the world itself has not changed yet.
    store.set_journal_len(1);
    let (_app, state) = app_with_store(store.clone(), 316, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();

    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    // The tick capture already happened and released `save_lock`; newer
    // commits must be able to persist while tick encoding is still gated.
    let first = tokio::time::timeout(
        Duration::from_secs(5),
        state.commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(11);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(11);
            world.revision = world.revision.saturating_add(1);
            Ok(())
        }),
    )
    .await
    .expect("concurrent commit must not wait for tick serialization")
    .expect("first concurrent commit persists");
    assert_eq!(first.1, baseline_revision + 1);

    let second = tokio::time::timeout(
        Duration::from_secs(5),
        state.commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(17);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(17);
            world.revision = world.revision.saturating_add(1);
            Ok(())
        }),
    )
    .await
    .expect("second concurrent commit must not wait for tick serialization")
    .expect("second concurrent commit persists");
    let mutation_revision = second.1;
    let mutation_world_time = second.2;
    assert_eq!(mutation_revision, baseline_revision + 2);
    assert_eq!(store.save_calls(), saves_before + 2);

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision + 1 && stored == mutation_revision
        ),
        "{outcome:?}"
    );
    assert!(
        state.tick_persist_pending(),
        "stale off-lock tick snapshot must re-arm pending"
    );
    assert_eq!(
        store.save_calls(),
        saves_before + 2,
        "stale tick must be dropped before attempting a store write"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, mutation_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["world_time_ms"],
        json!(mutation_world_time)
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    // The re-armed pending flag lets the next cadence observe the already
    // persisted newer world without another store write.
    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == mutation_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before + 2);
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn stale_coalesced_tick_off_lock_cannot_overwrite_operator_reset() {
    let store = Arc::new(ControlledStore::default());
    // Pending journal rows at bootstrap keep the tick on the prepare path;
    // gating journal_len holds it after capture with `save_lock` released.
    store.set_journal_len(1);
    let (_app, state) = app_with_store(store.clone(), 318, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();
    let replaces_before = store.replace_calls();

    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    // Operator reset replaces the store while the tick snapshot is still
    // being prepared off-lock. The stale tick's bumped revision must not
    // resurrect the old world over the fresh reset row.
    let fresh_seed = 9_318;
    let fresh_world = initialize_new_world(
        &state.catalog,
        &state.content,
        &state.config,
        fresh_seed,
        now_ms(),
    )
    .expect("fresh reset world");
    let fresh_revision = fresh_world.revision;
    let reset_revision =
        tokio::time::timeout(Duration::from_secs(5), state.replace_world(fresh_world))
            .await
            .expect("operator reset must not wait for tick serialization")
            .expect("reset succeeds");
    assert_eq!(reset_revision, fresh_revision);
    assert!(
        baseline_revision + 1 > reset_revision,
        "stale tick revision {} must exceed reset revision {reset_revision} to exercise the guard",
        baseline_revision + 1
    );
    assert_eq!(store.replace_calls(), replaces_before + 1);
    assert_eq!(store.save_calls(), saves_before);

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision + 1 && stored == reset_revision
        ),
        "{outcome:?}"
    );
    assert!(
        state.tick_persist_pending(),
        "stale off-lock tick snapshot must re-arm pending after reset"
    );
    assert_eq!(
        store.save_calls(),
        saves_before,
        "stale tick must not write after operator reset"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, reset_revision);
    assert_eq!(state.world.lock().await.seed, fresh_seed);
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == reset_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn stale_coalesced_tick_off_lock_cannot_revert_same_revision_checkpoint() {
    let store = Arc::new(ControlledStore::default());
    store.set_journal_len(1);
    let (_app, state) = app_with_store(store.clone(), 319, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();
    let checkpoints_before = store.checkpoint_calls();

    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    // A revision-neutral catch-up checkpoint persists newer same-revision
    // content while the stale tick snapshot is off-lock. The tick's volatile
    // bump to R+1 must not overwrite the checkpoint content at R.
    let checkpoint_time = {
        let _save_guard = state.save_lock.lock().await;
        let mut world = state.world.lock().await;
        world.world_time_ms = world.world_time_ms.saturating_add(1_234);
        world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(1_234);
        world.world_time_ms
    };
    let checkpoint_revision =
        tokio::time::timeout(Duration::from_secs(5), state.persist_checkpoint())
            .await
            .expect("checkpoint must not wait for tick serialization")
            .expect("checkpoint persists");
    assert_eq!(checkpoint_revision, baseline_revision);
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    assert_eq!(store.save_calls(), saves_before);
    let checkpoint_stored = store.peek().await.expect("checkpoint stored");
    assert_eq!(checkpoint_stored.revision, baseline_revision);
    assert_eq!(
        checkpoint_stored
            .decoded_value()
            .expect("decode checkpoint")["world_time_ms"],
        json!(checkpoint_time)
    );

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision + 1 && stored == baseline_revision
        ),
        "{outcome:?}"
    );
    assert!(
        state.tick_persist_pending(),
        "stale off-lock tick snapshot must re-arm pending after checkpoint"
    );
    assert_eq!(
        store.save_calls(),
        saves_before,
        "stale tick must not overwrite the same-revision checkpoint"
    );
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, baseline_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["world_time_ms"],
        json!(checkpoint_time)
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == baseline_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn stale_coalesced_tick_prepared_none_does_not_overwrite_checkpoint_marker() {
    let store = Arc::new(ControlledStore::default());
    // Bootstrap without pending journal leaves the fingerprint cached so the
    // gated tick prepares to `prepared == None` for the old world.
    let (_app, state) = app_with_store(store.clone(), 320, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();
    let checkpoints_before = store.checkpoint_calls();

    // Simulate pending journal rows after bootstrap so the tick bypasses the
    // early unchanged shortcut and reaches the preparation path.
    store.set_journal_len(1);
    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    let checkpoint_time = {
        let _save_guard = state.save_lock.lock().await;
        let mut world = state.world.lock().await;
        world.world_time_ms = world.world_time_ms.saturating_add(4_321);
        world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(4_321);
        world.world_time_ms
    };
    let checkpoint_revision =
        tokio::time::timeout(Duration::from_secs(5), state.persist_checkpoint())
            .await
            .expect("checkpoint must not wait for tick serialization")
            .expect("checkpoint persists");
    assert_eq!(checkpoint_revision, baseline_revision);
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    assert_eq!(store.save_calls(), saves_before);

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision && stored == baseline_revision
        ),
        "{outcome:?}"
    );
    assert!(state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    let saved_marker = state
        .last_saved_marker
        .lock()
        .expect("saved marker lock")
        .clone();
    let live_marker = state.world.lock().await.persistence_marker();
    assert_eq!(
        saved_marker,
        Some(live_marker),
        "prepared=None stale tick must not restore the old saved marker"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, baseline_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["world_time_ms"],
        json!(checkpoint_time)
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == baseline_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn mutation_after_pending_tick_persists_and_tick_flush_does_not_overwrite() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 305, Some(1500)).await;
    let alice = create_profile(&app, "Mutation Wins", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    request_tick(&state).await;
    let saves_before = store.save_calls();
    let response = journal_put(&app, &cookie, "mutation-wins-tape", "mutation note").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    let mutation_revision = response.json["revision"].as_u64().expect("revision");
    assert_eq!(state.world.lock().await.revision, mutation_revision);
    assert_eq!(store.save_calls(), saves_before + 1);
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, mutation_revision);

    // The still-pending tick request folds into the newer persisted state and
    // must not overwrite it or issue another store write.
    let tick_outcome = state
        .flush_tick_persist_if_due(1_000_000)
        .await
        .expect("pending tick considered")
        .expect("tick flush returns outcome");
    assert!(
        matches!(tick_outcome, PersistOutcome::Unchanged(rev) if rev == mutation_revision),
        "{tick_outcome:?}"
    );
    assert_eq!(store.save_calls(), saves_before + 1);
    let stored_after = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored_after.revision, mutation_revision);
    assert_eq!(
        stored_after
            .decoded_value()
            .expect("decode stored snapshot")["trade_journal"]["profiles"][alice.as_str()]["mutation-wins-tape"]
            ["note"],
        json!("mutation note")
    );
    assert!(state.persistence_metrics().save_skipped_unchanged >= 1);
}

#[tokio::test]
async fn mutation_during_inflight_tick_save_persists_newer_revision() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 306, Some(1500)).await;
    let alice = create_profile(&app, "Inflight Mutation", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    request_tick(&state).await;
    store.block_next_save();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(2_000_000).await })
    };
    store.wait_for_blocked_save().await;
    let mutation_app = app.clone();
    let mutation = tokio::spawn(async move {
        journal_put(&mutation_app, &cookie, "inflight-tape", "after tick").await
    });
    tokio::time::sleep(Duration::from_millis(25)).await;
    store.release_blocked_save();

    let tick_outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("flush due")
        .expect("tick save succeeds");
    let tick_revision = match tick_outcome {
        PersistOutcome::Saved(rev) => rev,
        other => panic!("expected saved tick snapshot, got {other:?}"),
    };
    let response = tokio::time::timeout(Duration::from_secs(5), mutation)
        .await
        .expect("mutation completes")
        .expect("mutation task");
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    let mutation_revision = response.json["revision"].as_u64().expect("revision");
    assert!(
        mutation_revision > tick_revision,
        "mutation revision {mutation_revision} must follow tick revision {tick_revision}"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, mutation_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()]["inflight-tape"]["note"],
        json!("after tick")
    );
    assert_eq!(
        store.max_concurrent_saves.load(Ordering::SeqCst),
        1,
        "tick save and mutation save must not overlap"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
}

#[tokio::test]
async fn shutdown_drains_inflight_save_and_final_persist_writes_latest_once() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 307, Some(1)).await;

    request_tick(&state).await;
    store.block_next_save();
    state.start_tick_persist_worker();
    store.wait_for_blocked_save().await;
    let saves_at_block = store.save_calls();

    let shutdown = {
        let state = state.clone();
        tokio::spawn(async move { state.shutdown_persistence().await })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    store.release_blocked_save();
    tokio::time::timeout(Duration::from_secs(5), shutdown)
        .await
        .expect("shutdown drain completes")
        .expect("shutdown task");
    assert_eq!(
        store.save_calls(),
        saves_at_block,
        "draining must not start another tick save"
    );

    let final_revision = state.persist_world().await.expect("final persist");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, final_revision);
    assert_eq!(
        store.save_calls(),
        saves_at_block,
        "in-flight tick save already persisted the latest world; final save is a no-op"
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_succeeded, 1, "{stats:?}");
    assert_eq!(stats.save_skipped_unchanged, 1, "{stats:?}");

    // Without a running worker, pending tick state is written by the final
    // persistence exactly once.
    let store2 = Arc::new(ControlledStore::default());
    let (_app2, state2) = app_with_store(store2.clone(), 308, Some(60_000)).await;
    request_tick(&state2).await;
    state2.shutdown_persistence().await;
    let saves_before = store2.save_calls();
    let revision = state2.persist_world().await.expect("final persist");
    assert_eq!(store2.save_calls(), saves_before + 1);
    let stored2 = assert_store_matches_live(&state2, &store2).await;
    assert_eq!(stored2.revision, revision);
}

#[tokio::test]
async fn snapshot_parity_size_bound_and_stats_bytes() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 309, None).await;
    let alice = create_profile(&app, "Parity Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;
    let response = journal_put(&app, &cookie, "parity-tape", "parity note").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);

    let stored = assert_store_matches_live(&state, &store).await;
    let encoded = &stored.state;
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "compressed snapshot must stay under 32 MB (got {} bytes)",
        encoded.len()
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.last_serialized_bytes, stored.uncompressed_bytes);
    assert_eq!(
        stats.last_stored_bytes,
        u64::try_from(encoded.len()).expect("length fits")
    );
    assert!(stats.last_world_lock_hold_ms <= stats.max_world_lock_hold_ms);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()]["parity-tape"]["note"],
        json!("parity note")
    );
}

#[tokio::test]
async fn concurrent_requests_ticks_and_flushes_keep_snapshot_consistent() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 310, Some(1500)).await;
    let alice = create_profile(&app, "Stress Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    let mutation_futs = (0..4).map(|index| {
        let app = app.clone();
        let cookie = cookie.clone();
        async move {
            let tape_id = format!("stress-tape-{index}");
            let note = format!("stress note {index}");
            let response = journal_put(&app, &cookie, &tape_id, &note).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
            response
        }
    });
    let read_futs = (0..6).map(|_| {
        let app = app.clone();
        async move {
            let response = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
        }
    });
    let tick_fut = async {
        let mut now = 3_000_000_i64;
        for _ in 0..4 {
            request_tick(&state).await;
            let _ = state.flush_tick_persist_if_due(now).await;
            now += 1500;
            tokio::task::yield_now().await;
        }
    };
    let (mutations, reads, ()) =
        tokio::join!(join_all(mutation_futs), join_all(read_futs), tick_fut);
    let mut revisions: Vec<u64> = mutations
        .iter()
        .map(|response| response.json["revision"].as_u64().expect("revision"))
        .collect();
    revisions.sort_unstable();
    revisions.dedup();
    assert_eq!(
        revisions.len(),
        4,
        "concurrent mutations need distinct revisions"
    );
    let _ = reads;

    let final_revision = state.persist_world().await.expect("final persist");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, final_revision);
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    for index in 0..4 {
        assert_eq!(
            stored_value["trade_journal"]["profiles"][alice.as_str()]
                [format!("stress-tape-{index}")]["note"],
            Value::from(format!("stress note {index}"))
        );
    }
    assert_eq!(
        store.max_concurrent_saves.load(Ordering::SeqCst),
        1,
        "store saves must be single-flight"
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    assert_eq!(stats.save_skipped_stale, 0, "{stats:?}");
    assert_eq!(
        stats.save_attempted,
        stats.save_succeeded + stats.save_skipped_stale,
        "{stats:?}"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}

#[tokio::test]
async fn failed_mutation_still_rolls_back_while_tick_save_is_pending() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 311, Some(1500)).await;
    let alice = create_profile(&app, "Rollback Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    request_tick(&state).await;
    let world_before = state.world.lock().await.clone();
    let stored_before = store.peek().await.expect("stored before");
    store.fail_next_save();
    let failed = journal_put(&app, &cookie, "rollback-tape", "must not stick").await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");
    assert_eq!(
        *state.world.lock().await,
        world_before,
        "failed mutation must roll back even with a coalesced tick save pending"
    );
    let stored_after_failure = store.peek().await.expect("stored after failure");
    assert_eq!(stored_after_failure.revision, stored_before.revision);
    assert_eq!(stored_after_failure.state, stored_before.state);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // The pending tick save still retries on cadence, persists the rolled-back
    // world and clears the readiness marker.
    let outcome = state
        .flush_tick_persist_if_due(1_500_000)
        .await
        .expect("pending tick flush due")
        .expect("tick flush succeeds");
    assert!(matches!(outcome, PersistOutcome::Saved(_)), "{outcome:?}");
    let stored = assert_store_matches_live(&state, &store).await;
    assert!(stored.revision > stored_before.revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()],
        Value::Null
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}

#[tokio::test]
async fn reset_and_newer_save_attempts_keep_readiness_ordered() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 312, Some(1500)).await;
    let reset_world =
        initialize_new_world(&state.catalog, &state.content, &state.config, 912, now_ms())
            .expect("fresh reset world");
    let replaces_before = store.replace_calls();

    // Case (a): a reset succeeds while holding save_lock, then a queued newer
    // save fails. The failure must remain visible (no stale failure clear).
    store.block_next_replace();
    let reset_state = state.clone();
    let reset_world_a = reset_world.clone();
    let reset = tokio::spawn(async move { reset_state.replace_world(reset_world_a).await });
    store.wait_for_blocked_replace().await;
    store.fail_next_save();
    let queued_state = state.clone();
    let queued_fail = tokio::spawn(async move {
        {
            let _save_guard = queued_state.save_lock.lock().await;
            let mut world = queued_state.world.lock().await;
            world.revision = world.revision.saturating_add(1);
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(1);
        }
        queued_state.persist_world().await
    });
    tokio::task::yield_now().await;
    store.release_blocked_replace();
    let reset_revision = tokio::time::timeout(Duration::from_secs(5), reset)
        .await
        .expect("reset completes")
        .expect("reset task")
        .expect("reset succeeds");
    let failed = tokio::time::timeout(Duration::from_secs(5), queued_fail)
        .await
        .expect("queued save completes")
        .expect("queued save task")
        .expect_err("injected queued save failure");
    assert_eq!(
        ApiError::from(failed).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(
        ready.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "the later failing save must not be cleared by the earlier reset"
    );
    assert_eq!(ready.json["persistence"], "failed");
    let stored = store.peek().await.expect("reset snapshot remains stored");
    assert_eq!(stored.revision, reset_revision);

    // Case (b): a reset fails, then a queued newer save succeeds. The reset
    // failure marker must not be applied after that successful save.
    store.block_next_replace();
    store.fail_next_replace();
    let reset_state_b = state.clone();
    let reset_world_b = reset_world;
    let reset_b = tokio::spawn(async move { reset_state_b.replace_world(reset_world_b).await });
    store.wait_for_blocked_replace().await;
    let queued_state_b = state.clone();
    let queued_ok = tokio::spawn(async move {
        {
            let _save_guard = queued_state_b.save_lock.lock().await;
            let mut world = queued_state_b.world.lock().await;
            world.revision = world.revision.saturating_add(1);
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(1);
        }
        queued_state_b.persist_world().await
    });
    tokio::task::yield_now().await;
    store.release_blocked_replace();
    let reset_err = tokio::time::timeout(Duration::from_secs(5), reset_b)
        .await
        .expect("failed reset completes")
        .expect("failed reset task")
        .expect_err("injected replace failure");
    assert_eq!(reset_err.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let saved_revision = tokio::time::timeout(Duration::from_secs(5), queued_ok)
        .await
        .expect("queued save completes")
        .expect("queued save task")
        .expect("queued save succeeds after failed reset");
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(
        ready.status,
        StatusCode::OK,
        "a later successful save must clear readiness after a failed reset"
    );
    assert_eq!(ready.json["persistence"], "ok");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, saved_revision);

    // Case (c): a stand-alone failed reset marks readiness failed while the
    // failed marker is updated inside the save-lock critical section.
    store.fail_next_replace();
    let failed_reset = state
        .replace_world(
            initialize_new_world(&state.catalog, &state.content, &state.config, 913, now_ms())
                .expect("another fresh reset world"),
        )
        .await
        .expect_err("injected standalone replace failure");
    assert_eq!(failed_reset.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");
    assert_eq!(store.replace_calls(), replaces_before + 3);
}

#[tokio::test]
async fn live_worker_coalesces_requests_and_shutdown_flushes_latest_once() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 313, Some(300)).await;
    let baseline = store.save_calls();
    assert!(state.start_tick_persist_worker());
    assert!(
        !state.start_tick_persist_worker(),
        "duplicate start is a no-op"
    );

    // First tick flushes immediately (no prior attempt), then a burst inside
    // the cadence window coalesces into exactly one additional save of the
    // latest world.
    request_tick(&state).await;
    wait_for_save_count(&store, baseline + 1).await;
    let before_burst = store.save_calls();
    for _ in 0..5 {
        request_tick(&state).await;
    }
    assert_eq!(
        store.save_calls(),
        before_burst,
        "burst inside the cadence window must not save synchronously"
    );
    assert!(state.tick_persist_pending());
    wait_for_save_count(&store, before_burst + 1).await;
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert_eq!(
        store.save_calls(),
        before_burst + 1,
        "the live worker must coalesce the burst into one save"
    );
    let stats = state.persistence_metrics();
    assert!(stats.tick_persist_coalesced >= 4, "{stats:?}");
    assert_eq!(state.persistence_metrics().save_failed, 0);
    assert_eq!(store.max_concurrent_saves.load(Ordering::SeqCst), 1);
    assert_store_matches_live(&state, &store).await;

    state.shutdown_persistence().await;
    let revision = state.persist_world().await.expect("final persist");
    assert_eq!(
        store.save_calls(),
        before_burst + 1,
        "drained live worker already saved the latest world"
    );
    assert_eq!(
        store.peek().await.expect("stored snapshot").revision,
        revision
    );
    assert!(
        !state.start_tick_persist_worker(),
        "shutdown is terminal for the worker"
    );

    // Pending tick state at shutdown stays dirty for the final save, which
    // writes the latest coherent world exactly once even with a long cadence.
    let store2 = Arc::new(ControlledStore::default());
    let (_app2, state2) = app_with_store(store2.clone(), 314, Some(60_000)).await;
    let baseline2 = store2.save_calls();
    assert!(state2.start_tick_persist_worker());
    request_tick(&state2).await;
    wait_for_save_count(&store2, baseline2 + 1).await;
    request_tick(&state2).await;
    assert!(state2.tick_persist_pending());
    tokio::time::timeout(Duration::from_millis(500), state2.shutdown_persistence())
        .await
        .expect("shutdown must not wait out the long tick cadence");
    assert!(
        state2.tick_persist_pending(),
        "pending tick state is left for the final persistence call"
    );
    assert!(!state2.start_tick_persist_worker());
    let final_revision = state2.persist_world().await.expect("final persist");
    assert_eq!(store2.save_calls(), baseline2 + 2);
    let stored2 = assert_store_matches_live(&state2, &store2).await;
    assert_eq!(stored2.revision, final_revision);
}

#[tokio::test]
async fn idempotent_volatile_edge_reuses_prepared_snapshot_and_persists_cache_once() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 315, Some(1500)).await;
    let baseline = store.peek().await.expect("baseline snapshot");
    let saves_before = store.save_calls();

    let commit = state
        .commit_idempotent_mutation(
            "p_volatile",
            "scope",
            Some("edge-key"),
            123,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                world.world_time_ms = world.world_time_ms.saturating_add(1);
                Ok(())
            },
            |(), revision, world_time_ms| {
                Ok(json!({
                    "revision": revision,
                    "world_time_ms": world_time_ms,
                }))
            },
        )
        .await
        .expect("volatile-only idempotent commit");
    assert!(!commit.replayed);
    assert_eq!(commit.revision, baseline.revision + 1);
    assert_eq!(store.save_calls(), saves_before + 1);
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_attempted, 1, "{stats:?}");
    assert_eq!(stats.save_succeeded, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, commit.revision);
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    assert_eq!(stored_value["world_time_ms"], json!(commit.world_time_ms));
    assert_eq!(
        stored_value["idempotency"]["entries"]
            .as_object()
            .map(serde_json::Map::len),
        Some(1),
        "patched snapshot must include the cached idempotency entry"
    );

    let replay = state
        .commit_idempotent_mutation(
            "p_volatile",
            "scope",
            Some("edge-key"),
            123,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                world.world_time_ms = world.world_time_ms.saturating_add(1);
                Ok(())
            },
            |(), revision, world_time_ms| {
                Ok(json!({
                    "revision": revision,
                    "world_time_ms": world_time_ms,
                }))
            },
        )
        .await
        .expect("replay");
    assert!(replay.replayed);
    assert_eq!(replay.body, commit.body);
    assert_eq!(replay.revision, commit.revision);
    assert_eq!(store.save_calls(), saves_before + 1);
}

#[tokio::test]
async fn cancelled_mutation_after_store_save_heals_on_next_save() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 317, Some(1500)).await;
    let alice = create_profile(&app, "Cancel Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;
    let baseline_rev = state.world.lock().await.revision;
    let succeeded_before = state.persistence_metrics().save_succeeded;

    // Let the mutation commit its store write while the test holds the world
    // mutex, so the task is cancelled while awaiting the post-save swap.
    store.block_next_save();
    let mutation_app = app.clone();
    let mutation_cookie = cookie.clone();
    let mutation = tokio::spawn(async move {
        journal_put(&mutation_app, &mutation_cookie, "cancel-tape", "cancelled").await
    });
    store.wait_for_blocked_save().await;
    let world_guard = state.world.lock().await;
    store.release_blocked_save();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while state.persistence_metrics().save_succeeded == succeeded_before {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for store commit/bookkeeping"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let stored_after_commit = store.peek().await.expect("committed snapshot");
    assert!(
        stored_after_commit.revision > baseline_rev,
        "store must hold the committed revision before cancellation"
    );
    mutation.abort();
    let _ = mutation.await;
    drop(world_guard);
    assert_eq!(
        state.world.lock().await.revision,
        baseline_rev,
        "cancelled task never swapped the trial into memory"
    );

    let next = journal_put(&app, &cookie, "after-cancel", "survives").await;
    assert_eq!(
        next.status,
        StatusCode::OK,
        "next save must heal by bumping past the committed revision: {:?}",
        next.json
    );
    let healed_revision = next.json["revision"].as_u64().expect("healed revision");
    assert!(healed_revision > stored_after_commit.revision);
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, healed_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()]["after-cancel"]["note"],
        json!("survives")
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}
