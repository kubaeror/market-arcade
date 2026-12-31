//! Core runtime state: world, persistence bookkeeping, caches and runtime
//! services shared by every request and background task.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use engine::event_log::ReplayLog;
use engine::world::{World, WorldMarker};
use persistence::{Database, WorldStore, WriterGuard};
use serde_json::Value;
use tokio::sync::{Mutex, broadcast};

use crate::error::RuntimeError;
use crate::hardening::HardeningState;
use crate::observability::Observability;
use crate::persist::TickPersistControl;
use crate::read_models::{MarketListCoreCache, ProjectionCacheCore, ProjectionSnapshot};
use crate::snapshot::{PersistenceStats, PersistenceStatsSnapshot};
use crate::sse::SseHub;
use crate::types::{
    CancelToken, CatchupTaskSlot, DatabaseHealth, MAX_TICK_PERSIST_RETRY_BACKOFF_MS,
    RuntimeHeartbeat, StoreMode, WriterLockStatus, writer_lock_lost_error,
};

/// Core runtime state shared by every request and background task.
#[derive(Clone)]
pub struct RuntimeState {
    /// Snapshot store (PostgreSQL or in-memory).
    pub store: Arc<dyn WorldStore>,
    /// Exclusive writer guard for this process (`Some` for PostgreSQL, `None`
    /// for the single-process in-memory store). Held until shutdown's final
    /// snapshot save completes.
    pub writer_guard: Option<Arc<dyn WriterGuard>>,
    /// Configured PostgreSQL handle (`Some` when a database URL is in use,
    /// `None` for the explicit in-memory path). Constructed at bootstrap;
    /// callers should use the database facade methods below.
    pub database: Arc<StdMutex<Option<Arc<Database>>>>,
    /// The single world behind an async mutex.
    pub world: Arc<Mutex<World>>,
    /// Legacy raw SSE broadcast channel of JSON event payloads.
    ///
    /// Kept for existing white-box tests/back-compat; production `/api/events`
    /// and replay/resync use [`Self::event_hub`]. `/api/metrics` reports
    /// `event_hub.subscriber_count()` rather than `events.receiver_count()`
    /// (the legacy channel is not subscribed by SSE).
    pub events: broadcast::Sender<Value>,
    /// SSE hub with monotonic ids, bounded replay ring and lag resync.
    pub event_hub: Arc<SseHub>,
    /// Serializes snapshot commits/saves so mutations and persisted revisions
    /// stay totally ordered. Mutating handlers/background saves acquire this
    /// before touching the world, while reads only use `world`. The coalesced
    /// tick persistence worker takes this lock around capture (with the world
    /// mutex) and final write/bookkeeping, so its off-lock serialization/final
    /// store I/O avoid ticker engine contention; capture can still wait behind
    /// a ticker slice on `world`, and that wait is reported as world-lock wait
    /// rather than `persist_save_lock_wait_ms`, though it still counts toward
    /// total save latency.
    pub save_lock: Arc<Mutex<()>>,
    /// Serializes ticker slices with trial-based world commits (mutations,
    /// catch-up finish, operator reset) so a tick slice cannot interleave
    /// between a commit's world clone and its trial swap. The ticker takes this
    /// lock plus `world` but never `save_lock`; the coalesced tick persistence
    /// worker takes `save_lock` but never this lock. Global lock order is
    /// `tick_commit_lock` -> `save_lock` -> `world`.
    pub tick_commit_lock: Arc<Mutex<()>>,
    /// Revision of the last successfully persisted snapshot.
    pub last_saved_revision: Arc<AtomicU64>,
    /// Fingerprint of the last successfully persisted snapshot payload.
    /// Accessed only while holding `save_lock`, so a standard mutex avoids an
    /// extra async cancellation point after a successful store write.
    pub last_saved_fingerprint: Arc<StdMutex<Option<u64>>>,
    /// Cheap COW partition marker of the last successfully persisted world
    /// state. Used to skip full serialization for unchanged worlds while still
    /// detecting direct mutations (generation/raw comparison).
    pub last_saved_marker: Arc<StdMutex<Option<WorldMarker>>>,
    /// Monotonic epoch bumped under `save_lock` whenever persisted-state
    /// bookkeeping (`last_saved_revision`/fingerprint/marker) changes. Off-lock
    /// coalesced tick preparation captures it and drops stale snapshots if a
    /// concurrent commit, checkpoint or reset updated the durable identity.
    pub persist_epoch: Arc<AtomicU64>,
    /// Whether the persisted snapshot baseline uses the current snapshot
    /// schema version. Legacy snapshots hydrated in memory to the current
    /// schema cannot accept new-schema journal deltas until a full checkpoint
    /// replaces the old-schema baseline row.
    pub journal_schema_ready: Arc<AtomicBool>,
    /// Set when the most recent snapshot save failed; cleared only after a
    /// subsequent successful store save (not by replays/no-ops/probes).
    /// Drives `GET /api/ready`.
    pub last_persistence_failed: Arc<AtomicBool>,
    /// Lock-free persistence counters (saves/failures/stale/coalesced, byte
    /// counts, durations and lock wait/hold stats) for readiness health,
    /// logs and the `/api/metrics` hook.
    pub persistence_stats: Arc<PersistenceStats>,
    /// Coalesced tick persistence cadence in milliseconds.
    pub tick_persist_interval_ms: u64,
    /// Single-flight, latest-wins coalesced tick persistence control.
    pub tick_persist: Arc<TickPersistControl>,
    /// Set when the chunked catch-up worker exits unexpectedly while its
    /// session/restart recovery is still catching up; drives readiness failure
    /// until restart/new worker.
    pub catchup_failed: Arc<AtomicBool>,
    /// Volatile last heartbeat recorded without `save_lock`; reconciled with a
    /// world by matching `session_id` at save/swap/idle boundaries.
    pub runtime_heartbeat: Arc<StdMutex<Option<RuntimeHeartbeat>>>,
    /// Cooperative shutdown token shared by the ticker, idle watchdog,
    /// writer-lock keepalive, coalesced tick persistence worker and catch-up
    /// workers. Cancelled before draining persistence and the final snapshot.
    pub shutdown: CancelToken,
    /// Currently spawned chunked catch-up worker keyed by session token (empty
    /// token for startup/restart recovery).
    pub catchup_task: CatchupTaskSlot,
    /// Count of expensive read-model builds executed after conditional-GET
    /// misses (observability and tests proving 304 responses avoid work).
    pub read_model_builds: Arc<AtomicU64>,
    /// Bounded revision-keyed market-list all-SKU price scan cache.
    pub market_list_core_cache: Arc<StdMutex<MarketListCoreCache>>,
    /// Bounded revision-keyed projection cache core (serialized list read models).
    pub projections: Arc<ProjectionCacheCore>,
    /// Bounded structured command/event log with deterministic replay (T51).
    pub event_log: Arc<StdMutex<ReplayLog>>,
    /// Cheap persistence marker of the world state represented by the event log
    /// head; a mismatch (external tick/clock/catch-up mutation) triggers a
    /// deterministic rebase before the next logged command.
    pub event_log_marker: Arc<StdMutex<Option<WorldMarker>>>,
    /// Runtime hardening state: bounded rate limiters and active SSE
    /// subscriber counter.
    pub hardening: Arc<HardeningState>,
    /// Process observability: metrics counters, request-id/access-log state,
    /// client-error rate limiter and process start time.
    pub observability: Arc<Observability>,
}

impl RuntimeState {
    /// Records a failed snapshot save so readiness probes fail closed.
    ///
    /// Callers must hold `save_lock` so the readiness marker is ordered with
    /// every other save/replace/commit completion and can never be overwritten
    /// out of order by a concurrent persisted attempt.
    /// Marks the latest persistence attempt as failed (drives readiness).
    pub fn mark_persistence_failed(&self) {
        self.last_persistence_failed.store(true, Ordering::SeqCst);
    }

    /// Clears the failed-save marker after a successful snapshot save.
    ///
    /// Callers must hold `save_lock` (see [`Self::mark_persistence_failed`]).
    /// Clears the persistence-failure readiness flag after a successful save.
    pub fn mark_persistence_ok(&self) {
        self.last_persistence_failed.store(false, Ordering::SeqCst);
    }

    pub(crate) fn saved_fingerprint(&self) -> Option<u64> {
        *self
            .last_saved_fingerprint
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Records the last successfully persisted snapshot fingerprint.
    pub fn set_saved_fingerprint(&self, fingerprint: Option<u64>) {
        *self
            .last_saved_fingerprint
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = fingerprint;
    }

    pub(crate) fn saved_marker(&self) -> Option<WorldMarker> {
        self.last_saved_marker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Records the last successfully persisted world marker.
    pub fn set_saved_marker(&self, marker: Option<WorldMarker>) {
        *self
            .last_saved_marker
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = marker;
    }

    pub(crate) fn current_persist_epoch(&self) -> u64 {
        self.persist_epoch.load(Ordering::SeqCst)
    }

    /// Marks persisted-state bookkeeping as changed. Callers must hold
    /// `save_lock`.
    /// Bumps the persisted-state bookkeeping epoch.
    pub fn bump_persist_epoch(&self) {
        self.persist_epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// Current retry cadence for coalesced tick persistence. Successful saves
    /// use `TICK_PERSIST_INTERVAL_MS`; consecutive failed coalesced saves
    /// back off exponentially (base, 2×, 4×, …) up to
    /// [`MAX_TICK_PERSIST_RETRY_BACKOFF_MS`] (or the configured base if larger).
    pub(crate) fn tick_persist_effective_interval_ms(&self) -> u64 {
        let base = self.tick_persist_interval_ms.max(1);
        let failures = self
            .tick_persist
            .consecutive_failures
            .load(Ordering::SeqCst);
        if failures <= 1 {
            return base;
        }
        let exponent = u32::try_from(failures.saturating_sub(1).min(20)).unwrap_or(20);
        let cap = MAX_TICK_PERSIST_RETRY_BACKOFF_MS.max(base);
        base.saturating_mul(1_u64 << exponent).min(cap)
    }

    /// Records a volatile session heartbeat without acquiring `save_lock`.
    pub fn record_runtime_heartbeat(&self, session_id: &str, last_heartbeat_ms: i64) {
        *self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(RuntimeHeartbeat {
            session_id: session_id.to_string(),
            last_heartbeat_ms,
        });
    }

    /// Clears the volatile runtime heartbeat.
    pub fn clear_runtime_heartbeat(&self) {
        *self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Reconciles the volatile runtime heartbeat into `world` when it belongs
    /// to the same active session, keeping the maximum timestamp. A runtime
    /// heartbeat for a different (or no longer active) session is discarded so
    /// a stale session id can never extend a newer session. Calls that mutate
    /// the live world happen under its mutex so reconciliation is ordered with
    /// heartbeats and swaps.
    ///
    /// The runtime cache lock is held across the match and clear so a
    /// concurrent heartbeat recorded for a newer session cannot be wiped
    /// between inspecting a stale entry and clearing it.
    pub fn merge_runtime_heartbeat(&self, world: &mut World) {
        let mut runtime = self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let matches = runtime.as_ref().is_some_and(|entry| {
            world
                .active_session
                .as_ref()
                .is_some_and(|session| session.id == entry.session_id)
        });
        if matches {
            if let (Some(entry), Some(session)) = (runtime.as_ref(), world.active_session.as_mut())
                && entry.last_heartbeat_ms > session.last_heartbeat_ms
            {
                session.last_heartbeat_ms = entry.last_heartbeat_ms;
            }
        } else {
            *runtime = None;
        }
    }

    /// Best-effort merge of the runtime heartbeat into an owned trial world
    /// before persistence. A mismatch must not clear the shared cache because
    /// the trial may be discarded on a failed save and the live world still
    /// owns that heartbeat; authoritative swaps call
    /// [`Self::merge_runtime_heartbeat`] under the live world mutex.
    pub fn merge_runtime_heartbeat_into_trial(&self, world: &mut World) {
        let runtime = self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = runtime.as_ref() else {
            return;
        };
        if let Some(session) = world.active_session.as_mut()
            && session.id == entry.session_id
            && entry.last_heartbeat_ms > session.last_heartbeat_ms
        {
            session.last_heartbeat_ms = entry.last_heartbeat_ms;
        }
    }

    /// Records one expensive read-model build (conditional-GET miss).
    pub fn record_read_model_build(&self) {
        self.read_model_builds.fetch_add(1, Ordering::Relaxed);
    }

    /// Looks up a cached serialized projection for `(key, revision, world_time)`.
    #[must_use]
    pub fn projection_get(
        &self,
        key: &str,
        revision: u64,
        world_time_ms: i64,
    ) -> Option<Arc<[u8]>> {
        self.projections.get(key, revision, world_time_ms)
    }

    /// Serializes and caches a projection body outside the world lock.
    ///
    /// # Errors
    ///
    /// Returns a structured internal error when serialization fails.
    pub fn projection_put<T: serde::Serialize>(
        &self,
        key: &str,
        revision: u64,
        world_time_ms: i64,
        value: &T,
    ) -> Result<Arc<[u8]>, RuntimeError> {
        self.projections
            .put(key, revision, world_time_ms, value)
            .map_err(|err| RuntimeError::internal(err.to_string()))
    }

    /// Snapshot of projection cache/read counters.
    #[must_use]
    pub fn projection_metrics(&self) -> ProjectionSnapshot {
        self.projections.snapshot()
    }

    /// Snapshot of the shared persistence counters.
    #[must_use]
    pub fn persistence_metrics(&self) -> PersistenceStatsSnapshot {
        self.persistence_stats.snapshot()
    }

    fn database_handle(&self) -> Option<Arc<Database>> {
        self.database
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether a PostgreSQL database is configured for this runtime state.
    #[must_use]
    pub fn database_configured(&self) -> bool {
        self.database_handle().is_some()
    }

    /// Active persistence backend mode (PostgreSQL iff a database handle is
    /// configured, regardless of which store implementation serves the world).
    #[must_use]
    pub fn store_mode(&self) -> StoreMode {
        if self.database_handle().is_some() {
            StoreMode::Postgres
        } else {
            StoreMode::Memory
        }
    }

    /// Bounded database reachability probe.
    pub async fn database_health(&self) -> DatabaseHealth {
        let Some(database) = self.database_handle() else {
            return DatabaseHealth::NotConfigured;
        };
        if database.is_healthy().await {
            DatabaseHealth::Ok
        } else {
            DatabaseHealth::Unavailable
        }
    }

    /// Bounded writer-lock readiness probe.
    pub async fn writer_lock_status(&self) -> WriterLockStatus {
        let Some(guard) = &self.writer_guard else {
            return WriterLockStatus::NotApplicable;
        };
        let probe =
            tokio::time::timeout(persistence::WRITER_HEALTH_TIMEOUT, guard.check_health()).await;
        if matches!(probe, Ok(Ok(()))) {
            WriterLockStatus::Ok
        } else {
            WriterLockStatus::Lost
        }
    }

    /// Replaces the configured database handle for tests without touching the
    /// world store or writer guard.
    #[cfg(feature = "test-helpers")]
    pub fn set_database_for_tests(&self, database: Option<Arc<Database>>) {
        *self.database.lock().unwrap_or_else(PoisonError::into_inner) = database;
    }

    /// Whether this process currently owns a healthy writer guard, or whether
    /// the backend has no cross-process writer guard (memory store).
    #[must_use]
    pub fn writer_lock_healthy(&self) -> bool {
        self.writer_guard
            .as_ref()
            .is_none_or(|guard| guard.is_healthy())
    }

    /// Fails closed when this instance lost the exclusive database writer
    /// lock so it cannot diverge from or overwrite a replacement writer.
    ///
    /// # Errors
    ///
    /// Returns HTTP 503 `writer_lock_lost` when the guard exists and is
    /// unhealthy.
    pub fn ensure_writer_lock_healthy(&self) -> Result<(), RuntimeError> {
        if self.writer_lock_healthy() {
            Ok(())
        } else {
            Err(writer_lock_lost_error())
        }
    }

    /// Actively probes the writer guard immediately before a store write so a
    /// lost advisory-lock connection cannot slip through the keepalive window.
    ///
    /// # Errors
    ///
    /// Returns HTTP 503 `writer_lock_lost` when the guard health probe fails.
    pub async fn probe_writer_lock_writable(&self) -> Result<(), RuntimeError> {
        if let Some(guard) = &self.writer_guard {
            let was_healthy = guard.is_healthy();
            if let Err(err) = guard.check_health().await {
                if was_healthy {
                    tracing::warn!(
                        %err,
                        "PostgreSQL writer advisory lock lost during persistence; rejecting write"
                    );
                }
                return Err(writer_lock_lost_error());
            }
        }
        Ok(())
    }

    /// Probes the writer guard for readiness and keepalive reporting.
    ///
    /// # Errors
    ///
    /// Propagates [`persistence::StoreError::WriterLockLost`] when the guard
    /// is lost or its connection probe fails.
    pub async fn check_writer_lock(&self) -> Result<(), persistence::StoreError> {
        if let Some(guard) = &self.writer_guard {
            guard.check_health().await?;
        }
        Ok(())
    }

    /// Marks catch-up failed when the worker exited while its session is still
    /// in `catching_up` state (or restart recovery progress is still pending),
    /// so readiness fails closed instead of leaving wedged catch-up with no
    /// worker. `session_id` is `None` for startup/restart recovery workers.
    pub(crate) async fn mark_catchup_failed_if_stuck(&self, session_id: Option<&str>) {
        let stuck = {
            let world = self.world.lock().await;
            match session_id {
                Some(session_id) => world
                    .active_session
                    .as_ref()
                    .is_some_and(|session| session.id == session_id && session.catching_up),
                None => world.restart_catchup_pending(),
            }
        };
        if stuck && !self.catchup_failed.swap(true, Ordering::SeqCst) {
            tracing::error!(
                session_id = session_id.unwrap_or("<startup-recovery>"),
                "chunked catch-up worker exited while catch-up is still pending; /api/ready will fail until restart"
            );
        }
    }

    /// Clears the catch-up failure marker when a new worker or world is
    /// installed.
    pub fn clear_catchup_failed(&self) {
        self.catchup_failed.store(false, Ordering::SeqCst);
    }
}
