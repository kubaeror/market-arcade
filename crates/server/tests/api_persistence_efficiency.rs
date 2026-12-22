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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_config_with_helpers};
use futures_util::future::join_all;
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::{AppState, PersistOutcome};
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
    active_saves: AtomicU64,
    max_concurrent_saves: AtomicU64,
    fail_next: AtomicBool,
    conflict_next: AtomicBool,
    conflict_stored: AtomicU64,
    block_next: AtomicBool,
    entered: tokio::sync::Notify,
    allow: Semaphore,
}

impl Default for ControlledStore {
    fn default() -> Self {
        Self {
            inner: MemoryWorldStore::new(),
            saves: AtomicU64::new(0),
            active_saves: AtomicU64::new(0),
            max_concurrent_saves: AtomicU64::new(0),
            fail_next: AtomicBool::new(false),
            conflict_next: AtomicBool::new(false),
            conflict_stored: AtomicU64::new(0),
            block_next: AtomicBool::new(false),
            entered: tokio::sync::Notify::new(),
            allow: Semaphore::new(0),
        }
    }
}

impl ControlledStore {
    fn save_calls(&self) -> u64 {
        self.saves.load(Ordering::SeqCst)
    }

    fn fail_next_save(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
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

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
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

async fn assert_store_matches_live(state: &AppState, store: &ControlledStore) -> StoredWorld {
    let stored = store.peek().await.expect("stored snapshot");
    let live = state.world.lock().await.clone();
    assert_eq!(stored.revision, live.revision);
    assert_eq!(
        stored.state,
        live.to_snapshot_value().expect("live snapshot")
    );
    let decoded = engine::world::World::from_snapshot_value(stored.state.clone())
        .expect("stored snapshot decodes");
    assert_eq!(
        decoded.to_snapshot_value().expect("decoded snapshot"),
        stored.state,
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
        stats.last_serialized_bytes,
        u64::try_from(
            serde_json::to_vec(&stored.state)
                .expect("snapshot bytes")
                .len()
        )
        .unwrap()
    );
    assert!(
        stats.last_save_duration_ms >= stats.last_store_save_ms,
        "{stats:?}"
    );
    assert!(stats.last_serialize_ms > 0 || stats.last_serialized_bytes > 0);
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
async fn failed_coalesced_tick_save_degrades_readiness_and_retries_next_cadence() {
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
    assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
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
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(matches!(retried, PersistOutcome::Saved(_)), "{retried:?}");
    assert!(!state.tick_persist_pending());
    let stored = assert_store_matches_live(&state, &store).await;
    assert!(stored.revision > stored_after_failure.revision);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_failed, 1);
    assert_eq!(stats.save_succeeded, 1);
}

#[tokio::test]
async fn stale_coalesced_tick_save_is_dropped_and_retries_latest_without_degrading_readiness() {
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
        stored_after.state["trade_journal"]["profiles"][alice.as_str()]["mutation-wins-tape"]["note"],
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
        stored.state["trade_journal"]["profiles"][alice.as_str()]["inflight-tape"]["note"],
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
    let encoded = serde_json::to_vec(&stored.state).expect("serialize stored snapshot");
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "snapshot must stay under 32 MB (got {} bytes)",
        encoded.len()
    );
    let stats = state.persistence_metrics();
    assert_eq!(
        stats.last_serialized_bytes,
        u64::try_from(encoded.len()).unwrap()
    );
    assert!(stats.last_world_lock_hold_ms <= stats.max_world_lock_hold_ms);
    assert_eq!(
        stored.state["trade_journal"]["profiles"][alice.as_str()]["parity-tape"]["note"],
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
    for index in 0..4 {
        assert_eq!(
            stored.state["trade_journal"]["profiles"][alice.as_str()]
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
        stored.state["trade_journal"]["profiles"][alice.as_str()],
        Value::Null
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}
