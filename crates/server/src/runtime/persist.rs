//! Runtime persistence: tick-persist worker scheduling, snapshot/checkpoint
//! saves, catch-up finish and shutdown draining.

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex as StdMutex, PoisonError};
use std::time::{Duration, Instant};

use engine::world::World;
use persistence::StoreError;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::runtime::error::RuntimeError;
use crate::runtime::state::RuntimeState;
use crate::runtime::types::{
    ConflictPolicy, PersistOutcome, PreparedWorld, now_ms, persistence_error,
};
use crate::snapshot::{
    SnapshotPrepOutcome, prepare_checkpoint_snapshot_off_executor, prepare_snapshot_off_executor,
};

/// Shared state for coalesced tick persistence: one pending flag, a single
/// worker, and the last attempt timestamp used as the cadence fence.
pub struct TickPersistControl {
    pending: AtomicBool,
    stop: AtomicBool,
    last_attempt_ms: AtomicI64,
    pub(crate) consecutive_failures: AtomicU64,
    notify: Notify,
    stop_notify: Notify,
    task: StdMutex<Option<JoinHandle<()>>>,
}

impl Default for TickPersistControl {
    fn default() -> Self {
        Self {
            pending: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            last_attempt_ms: AtomicI64::new(0),
            consecutive_failures: AtomicU64::new(0),
            notify: Notify::new(),
            stop_notify: Notify::new(),
            task: StdMutex::new(None),
        }
    }
}

impl TickPersistControl {
    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn is_pending(&self) -> bool {
        self.pending.load(Ordering::SeqCst)
    }

    /// Waits for a coalesced persistence request or worker shutdown.
    async fn wait_for_request(&self) {
        tokio::select! {
            biased;
            () = self.stop_notify.notified() => {},
            () = self.notify.notified() => {},
        }
    }

    /// Waits up to `wait_ms` while still waking promptly on shutdown.
    async fn wait_for_cadence_or_stop(&self, wait_ms: u64) {
        if wait_ms == 0 {
            return;
        }
        tokio::select! {
            biased;
            () = self.stop_notify.notified() => {},
            () = tokio::time::sleep(Duration::from_millis(wait_ms)) => {},
        }
    }
}

impl RuntimeState {
    /// Requests a coalesced tick-boundary save (non-blocking). Multiple
    /// requests between flush attempts fold into one pending save; the worker
    /// captures the latest world at flush time, so at most one snapshot is
    /// ever pending and memory is bounded.
    pub fn request_tick_persist(&self) {
        self.persistence_stats.record_tick_request();
        if self.tick_persist.pending.swap(true, Ordering::SeqCst) {
            self.persistence_stats.record_tick_coalesced();
        } else {
            self.tick_persist.notify.notify_one();
        }
    }

    /// Whether a coalesced tick save is pending.
    #[must_use]
    pub fn tick_persist_pending(&self) -> bool {
        self.tick_persist.is_pending()
    }

    /// Whether a coalesced tick flush is currently due at `now_ms` according
    /// to the effective cadence/backoff interval.
    fn tick_persist_due(&self, now_ms: i64) -> bool {
        if !self.tick_persist.is_pending() {
            return false;
        }
        let interval = i64::try_from(self.tick_persist_effective_interval_ms()).unwrap_or(i64::MAX);
        let last_attempt = self.tick_persist.last_attempt_ms.load(Ordering::SeqCst);
        last_attempt == 0 || now_ms.saturating_sub(last_attempt) >= interval
    }

    /// Runs a coalesced tick save if one is pending and the effective
    /// cadence/backoff has elapsed at fake-clock time `now_ms`. Tests use
    /// this deterministic clock hook; the production worker uses
    /// [`Self::flush_tick_persist_due_now`], which reads the wall clock once
    /// at flush entry for both the due check and the recorded attempt
    /// timestamp.
    ///
    /// Only the brief world capture and final store write/bookkeeping hold
    /// `save_lock`; canonical serialization and compression run off the
    /// commit lock so ticker slices are not stalled by snapshot encoding.
    pub fn flush_tick_persist_if_due(
        &self,
        now_ms: i64,
    ) -> impl Future<Output = Option<Result<PersistOutcome, RuntimeError>>> + '_ {
        Box::pin(async move {
            if !self.tick_persist_due(now_ms) {
                return None;
            }
            self.flush_tick_persist(now_ms).await
        })
    }

    /// Production worker path: reads the wall clock once at flush entry before
    /// the pending/due check so the due decision and recorded attempt timestamp
    /// use the same reading rather than a timestamp stale from an earlier
    /// wait.
    pub fn flush_tick_persist_due_now(
        &self,
    ) -> impl Future<Output = Option<Result<PersistOutcome, RuntimeError>>> + '_ {
        Box::pin(async move {
            let now = now_ms();
            if !self.tick_persist_due(now) {
                return None;
            }
            self.flush_tick_persist(now).await
        })
    }

    async fn flush_tick_persist(
        &self,
        now_ms: i64,
    ) -> Option<Result<PersistOutcome, RuntimeError>> {
        if !self.tick_persist.pending.swap(false, Ordering::SeqCst) {
            return None;
        }
        self.tick_persist
            .last_attempt_ms
            .store(now_ms.max(1), Ordering::SeqCst);
        self.persistence_stats.record_tick_flush();
        let outcome = self.persist_coalesced_tick().await;
        match &outcome {
            Ok(PersistOutcome::Saved(revision)) => {
                self.tick_persist
                    .consecutive_failures
                    .store(0, Ordering::SeqCst);
                debug!(
                    revision,
                    duration_ms = self.persistence_metrics().last_save_duration_ms,
                    bytes = self.persistence_metrics().last_serialized_bytes,
                    stored_bytes = self.persistence_metrics().last_stored_bytes,
                    "coalesced tick snapshot persisted"
                );
            }
            Ok(PersistOutcome::Unchanged(revision)) => {
                self.tick_persist
                    .consecutive_failures
                    .store(0, Ordering::SeqCst);
                debug!(revision, "coalesced tick snapshot already persisted");
            }
            Ok(PersistOutcome::Stale { attempted, stored }) => {
                // A newer revision was already persisted. Re-arm so the next
                // cadence saves the latest coherent world; never surface to
                // clients and never degrade readiness.
                self.tick_persist
                    .consecutive_failures
                    .store(0, Ordering::SeqCst);
                self.tick_persist.pending.store(true, Ordering::SeqCst);
                debug!(
                    attempted,
                    ?stored,
                    "coalesced tick snapshot dropped as stale"
                );
            }
            Err(err) => {
                // Failed tick saves degrade readiness (via persist path) and
                // re-arm for a bounded exponential-backoff retry. Log at warn
                // only for the first consecutive failure to avoid outage log
                // churn; subsequent retries stay at debug while readiness
                // remains failed until a save succeeds.
                let failures = self
                    .tick_persist
                    .consecutive_failures
                    .fetch_add(1, Ordering::SeqCst)
                    .saturating_add(1);
                self.tick_persist.pending.store(true, Ordering::SeqCst);
                let retry_delay_ms = self.tick_persist_effective_interval_ms();
                if failures == 1 {
                    warn!(
                        ?err,
                        failures,
                        retry_delay_ms,
                        "coalesced tick snapshot persist failed; retry scheduled"
                    );
                } else {
                    debug!(
                        ?err,
                        failures,
                        retry_delay_ms,
                        "coalesced tick snapshot retry failed; backing off"
                    );
                }
            }
        }
        Some(outcome)
    }

    /// Starts the single coalesced tick persistence worker if no worker is
    /// running and the state has not been shut down. Returns `true` when a
    /// worker was started, `false` for a duplicate start or after
    /// [`Self::shutdown_persistence`] (shutdown is terminal for this
    /// `RuntimeState`; construct/boot a fresh state to restart). The handle
    /// stays on the runtime state so shutdown drains it cooperatively instead
    /// of aborting an in-flight store write.
    pub fn start_tick_persist_worker(&self) -> bool {
        let mut slot = self
            .tick_persist
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.tick_persist.is_stopped() || slot.is_some() {
            return false;
        }
        let state = self.clone();
        let handle = tokio::spawn(async move {
            loop {
                let control = std::sync::Arc::clone(&state.tick_persist);
                if control.is_stopped() || state.shutdown.is_cancelled() {
                    break;
                }
                if !control.is_pending() {
                    tokio::select! {
                        biased;
                        () = state.shutdown.cancelled() => break,
                        () = control.wait_for_request() => {}
                    }
                    if control.is_stopped() {
                        break;
                    }
                }
                while control.is_pending()
                    && !control.is_stopped()
                    && !state.shutdown.is_cancelled()
                {
                    let now = now_ms();
                    let interval = i64::try_from(state.tick_persist_effective_interval_ms())
                        .unwrap_or(i64::MAX);
                    let last_attempt = control.last_attempt_ms.load(Ordering::SeqCst);
                    let wait_ms = if last_attempt == 0 {
                        0
                    } else {
                        let elapsed = now.saturating_sub(last_attempt);
                        u64::try_from(interval.saturating_sub(elapsed).max(0)).unwrap_or(0)
                    };
                    if wait_ms > 0 {
                        tokio::select! {
                            biased;
                            () = state.shutdown.cancelled() => break,
                            () = control.wait_for_cadence_or_stop(wait_ms) => {}
                        }
                    }
                    if control.is_stopped() || state.shutdown.is_cancelled() {
                        break;
                    }
                    let _ = state.flush_tick_persist_due_now().await;
                }
            }
        });
        *slot = Some(handle);
        true
    }

    /// Stops the coalesced tick persistence worker and waits for any in-flight
    /// save to complete so the final shutdown snapshot sees fully updated
    /// bookkeeping and never overlaps an aborted write. Pending unsaved tick
    /// state is left dirty for the caller's final `persist_world`. The drain
    /// await has no internal timeout and is bounded by the store/database
    /// timeout and the compose stop grace period; shutdown is terminal, so
    /// later `start_tick_persist_worker` calls are no-ops.
    pub async fn shutdown_persistence(&self) {
        self.tick_persist.stop.store(true, Ordering::SeqCst);
        self.tick_persist.stop_notify.notify_one();
        self.tick_persist.notify.notify_one();
        let handle = {
            let mut slot = self
                .tick_persist
                .task
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            slot.take()
        };
        if let Some(handle) = handle
            && let Err(err) = handle.await
            && err.is_panic()
        {
            warn!(?err, "tick persistence worker panicked during shutdown");
        }
    }

    /// Aborts and awaits the active chunked catch-up worker, if any.
    pub async fn abort_catchup_task(&self) {
        let handle = {
            let mut slot = self.catchup_task.lock().await;
            slot.take().map(|(_, handle)| handle)
        };
        if let Some(handle) = handle {
            handle.abort();
            let _ = handle.await;
        }
    }

    /// Graceful shutdown ordering: cancel and join background workers
    /// (ticker/idle/keepalive/catch-up) cooperatively, drain the coalesced tick
    /// persistence worker, attempt the final snapshot save (revision-neutral
    /// checkpoint when catch-up progress is still pending, otherwise normal
    /// persistence), then release the exclusive writer guard. The guard is
    /// released even when the final save fails; the lock connection's close
    /// releases the session advisory lock in all error paths.
    ///
    /// # Errors
    ///
    /// Returns the final snapshot persistence error, if any.
    pub async fn finalize_shutdown(
        &self,
        workers: Vec<JoinHandle<()>>,
    ) -> Result<u64, RuntimeError> {
        crate::runtime::clock::shutdown_background_tasks(self, workers).await;
        let catchup_pending = self.world.lock().await.catchup_in_progress();
        let result = if catchup_pending {
            self.persist_checkpoint().await
        } else {
            self.persist_world().await
        };
        if let Some(guard) = &self.writer_guard
            && let Err(err) = guard.release().await
        {
            tracing::warn!(%err, "failed to release PostgreSQL writer advisory lock");
        }
        result
    }

    /// Persists the current world snapshot whenever its state changed since
    /// the last successful save. Saves are serialized through `save_lock`.
    /// The world lock is held only to clone a consistent snapshot; JSON
    /// serialization runs on Tokio's blocking pool and the store write is
    /// awaited without holding the world mutex.
    ///
    /// The snapshot fingerprint catches volatile-only changes (sub-tick
    /// `world_time_ms`/`last_clock_real_ms`, session heartbeat timestamps)
    /// that do not bump the engine revision; in that case the world revision
    /// is bumped via [`World::bump_revision_for_persistence`] so the store's
    /// optimistic revision check still accepts the newer snapshot.
    ///
    /// # Errors
    ///
    /// Returns a generic `500 internal_error` error when the snapshot cannot
    /// be serialized or written (detail logged server-side).
    pub fn persist_world(&self) -> impl Future<Output = Result<u64, RuntimeError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let outcome = self.persist_world_locked(ConflictPolicy::Strict).await?;
            Ok(outcome.revision())
        })
    }

    /// Persists a revision-neutral catch-up checkpoint. Updates the stored
    /// snapshot and saved fingerprint bookkeeping when state changed without
    /// bumping `world.revision` (for example chunked progress or clock/time
    /// inside one engine revision). Same-revision rows use
    /// [`WorldStore::save_checkpoint`] while strictly newer revisions use the
    /// normal optimistic [`WorldStore::save`], so normal mutation persistence
    /// keeps its stricter contract. Bookkeeping, readiness markers and
    /// persistence metrics follow the same transaction as [`Self::persist_world`].
    ///
    /// # Errors
    ///
    /// Returns a generic `500 internal_error` error when serialization or the
    /// store fails (detail logged server-side).
    #[allow(clippy::too_many_lines)]
    pub fn persist_checkpoint(&self) -> impl Future<Output = Result<u64, RuntimeError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let world_wait = Instant::now();
            let mut world = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            let hold_start = Instant::now();
            self.merge_runtime_heartbeat(&mut world);
            let captured = world.clone();
            let saved_marker = Some(captured.persistence_marker());
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world);
            self.persistence_stats.record_full_snapshot_serialize();
            let prep =
                prepare_checkpoint_snapshot_off_executor(captured, last_revision, last_fingerprint)
                    .await;
            let prepared = match prep {
                Ok(prepared) => prepared,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            let Some(prepared) = prepared else {
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                self.persistence_stats.record_skipped_unchanged();
                return Ok(last_revision);
            };
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = if prepared.revision == last_revision {
                self.store.save_checkpoint(prepared.snapshot).await
            } else {
                self.store.save(prepared.snapshot).await
            };
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()));
            }
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(saved_marker);
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            Ok(prepared.revision)
        })
    }

    /// Atomically finishes a deferred catch-up phase and persists its
    /// resulting snapshot before swapping the trial world in. Progress stays
    /// visible to readers (and in the stored row) until the final persisted
    /// state is safely installed, so `catching_up` never reports completion
    /// ahead of the durable snapshot. Uses revision-neutral checkpoint save
    /// semantics when the phase did not bump the engine revision.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors and returns generic `500 internal_error`
    /// errors on serialization/writer-lock/store failure (trial discarded).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn commit_catchup_finish<'a, T, F>(
        &'a self,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), RuntimeError>> + 'a
    where
        F: FnOnce(&mut World) -> Result<T, RuntimeError> + 'a,
    {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let _tick_commit_guard = self.tick_commit_lock.lock().await;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let world_wait = Instant::now();
            let mut trial = {
                let world = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(world_wait.elapsed());
                let hold = Instant::now();
                let cloned = world.clone();
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                cloned
            };
            let value = apply(&mut trial)?;
            self.merge_runtime_heartbeat_into_trial(&mut trial);
            let world_time_ms = trial.world_time_ms;
            let trial_revision = trial.revision;
            let saved_marker = Some(trial.persistence_marker());
            self.persistence_stats.record_full_snapshot_serialize();
            let prep = prepare_checkpoint_snapshot_off_executor(
                trial.clone(),
                last_revision,
                last_fingerprint,
            )
            .await;
            let prepared = match prep {
                Ok(prepared) => prepared,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            let Some(prepared) = prepared else {
                self.persistence_stats.record_skipped_unchanged();
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                let wait = Instant::now();
                let mut world = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(wait.elapsed());
                let hold = Instant::now();
                self.merge_runtime_heartbeat(&mut trial);
                *world = trial;
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                return Ok((value, trial_revision, world_time_ms));
            };
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = if prepared.revision == last_revision {
                self.store.save_checkpoint(prepared.snapshot).await
            } else {
                self.store.save(prepared.snapshot).await
            };
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()));
            }
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(saved_marker.clone());
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            let wait = Instant::now();
            let mut world = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(wait.elapsed());
            let hold = Instant::now();
            self.merge_runtime_heartbeat(&mut trial);
            *world = trial;
            self.persistence_stats
                .record_world_lock_hold(hold.elapsed());
            drop(world);
            Ok((value, prepared.revision, world_time_ms))
        })
    }

    /// Persists one coalesced tick snapshot without holding `save_lock` during
    /// canonical serialization/compression. Capture and final store write +
    /// bookkeeping run under `save_lock`; the captured durable identity
    /// (`persist_epoch` plus last-saved revision/fingerprint/marker) must still
    /// match under the final lock and the prepared revision must be newer than
    /// the current saved revision. Otherwise a concurrent commit, same-revision
    /// checkpoint or operator reset won the race and the stale snapshot is
    /// dropped (re-armed by [`Self::flush_tick_persist`]) without touching
    /// bookkeeping or the store.
    #[allow(clippy::too_many_lines)]
    fn persist_coalesced_tick(
        &self,
    ) -> impl Future<Output = Result<PersistOutcome, RuntimeError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let (
                last_revision,
                last_fingerprint,
                captured_saved_marker,
                captured_epoch,
                captured_revision,
                marker_matches,
                captured,
            ) = {
                let save_wait = Instant::now();
                let _guard = self.save_lock.lock().await;
                self.ensure_writer_lock_healthy()?;
                self.persistence_stats
                    .record_save_lock_wait(save_wait.elapsed());
                let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
                let last_fingerprint = self.saved_fingerprint();
                let captured_saved_marker = self.saved_marker();
                let captured_epoch = self.current_persist_epoch();
                let world_wait = Instant::now();
                let mut world = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(world_wait.elapsed());
                self.merge_runtime_heartbeat(&mut world);
                let current_marker = world.persistence_marker();
                let marker_matches = captured_saved_marker.as_ref() == Some(&current_marker);
                let captured_revision = world.revision;
                let hold_start = Instant::now();
                let captured = world.clone();
                self.persistence_stats
                    .record_world_lock_hold(hold_start.elapsed());
                drop(world);
                (
                    last_revision,
                    last_fingerprint,
                    captured_saved_marker,
                    captured_epoch,
                    captured_revision,
                    marker_matches,
                    captured,
                )
            };
            let mut captured = captured;
            if marker_matches && self.store.journal_len().await.unwrap_or(0) == 0 {
                self.persistence_stats.record_skipped_unchanged();
                debug!(captured_revision, "coalesced tick snapshot unchanged");
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            if captured.online_batch_pending() {
                self.persistence_stats.record_skipped_unchanged();
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            self.persistence_stats.record_full_snapshot_serialize();
            let prep =
                prepare_snapshot_off_executor(captured, last_revision, last_fingerprint).await;
            let SnapshotPrepOutcome { world, prepared } = match prep {
                Ok(outcome) => outcome,
                Err(message) => {
                    let save_wait = Instant::now();
                    let _guard = self.save_lock.lock().await;
                    self.persistence_stats
                        .record_save_lock_wait(save_wait.elapsed());
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            captured = world;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            self.ensure_writer_lock_healthy()?;
            let current_saved = self.last_saved_revision.load(Ordering::SeqCst);
            let identity_matches = self.current_persist_epoch() == captured_epoch
                && current_saved == last_revision
                && self.saved_fingerprint() == last_fingerprint
                && self.saved_marker() == captured_saved_marker;
            let Some(prepared) = prepared else {
                if !identity_matches {
                    self.persistence_stats
                        .record_skipped_stale(attempt_start.elapsed());
                    debug!(
                        attempted = captured_revision,
                        stored = current_saved,
                        "coalesced tick snapshot dropped as stale after concurrent commit"
                    );
                    return Ok(PersistOutcome::Stale {
                        attempted: captured_revision,
                        stored: Some(current_saved),
                    });
                }
                self.set_saved_marker(Some(captured.persistence_marker()));
                self.bump_persist_epoch();
                self.persistence_stats.record_skipped_unchanged();
                let revision = captured_revision.max(current_saved);
                debug!(revision, "coalesced tick snapshot unchanged");
                return Ok(PersistOutcome::Unchanged(revision));
            };
            if !identity_matches || prepared.revision <= current_saved {
                self.persistence_stats
                    .record_skipped_stale(attempt_start.elapsed());
                debug!(
                    attempted = prepared.revision,
                    stored = current_saved,
                    "coalesced tick snapshot dropped as stale after concurrent commit"
                );
                return Ok(PersistOutcome::Stale {
                    attempted: prepared.revision,
                    stored: Some(current_saved),
                });
            }
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            let saved_marker = Some(captured.persistence_marker());
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            match save_result {
                Ok(()) => {
                    self.last_saved_revision
                        .store(prepared.revision, Ordering::SeqCst);
                    self.set_saved_fingerprint(Some(prepared.fingerprint));
                    self.set_saved_marker(saved_marker);
                    self.journal_schema_ready.store(true, Ordering::SeqCst);
                    self.bump_persist_epoch();
                    self.mark_persistence_ok();
                    self.persistence_stats
                        .record_success(attempt_start.elapsed(), now_ms());
                    if prepared.bumped_revision {
                        let wait = Instant::now();
                        let mut live = self.world.lock().await;
                        self.persistence_stats
                            .record_world_lock_wait(wait.elapsed());
                        let hold = Instant::now();
                        if live.revision < prepared.revision {
                            live.revision = prepared.revision;
                        }
                        self.persistence_stats
                            .record_world_lock_hold(hold.elapsed());
                    }
                    Ok(PersistOutcome::Saved(prepared.revision))
                }
                Err(StoreError::RevisionConflict { stored, .. }) => {
                    self.persistence_stats
                        .record_skipped_stale(attempt_start.elapsed());
                    if let Some(stored) = stored
                        && stored > current_saved
                    {
                        self.last_saved_revision.store(stored, Ordering::SeqCst);
                        self.set_saved_fingerprint(None);
                        self.set_saved_marker(None);
                        self.bump_persist_epoch();
                    }
                    debug!(
                        attempted = prepared.revision,
                        ?stored,
                        "coalesced tick snapshot skipped as stale"
                    );
                    Ok(PersistOutcome::Stale {
                        attempted: prepared.revision,
                        stored,
                    })
                }
                Err(err) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failure(attempt_start.elapsed(), now_ms());
                    Err(persistence_error(err.to_string()))
                }
            }
        })
    }

    #[allow(clippy::too_many_lines)]
    fn persist_world_locked(
        &self,
        conflict_policy: ConflictPolicy,
    ) -> impl Future<Output = Result<PersistOutcome, RuntimeError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let world_wait = Instant::now();
            let mut world = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            self.merge_runtime_heartbeat(&mut world);
            let current_marker = world.persistence_marker();
            let saved_marker = self.saved_marker();
            let marker_matches = saved_marker.as_ref() == Some(&current_marker);
            let captured_revision = world.revision;
            if marker_matches && conflict_policy == ConflictPolicy::Strict {
                drop(world);
                self.persistence_stats.record_skipped_unchanged();
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            let hold_start = Instant::now();
            let captured = world.clone();
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world);
            if conflict_policy == ConflictPolicy::CoalescedTick && captured.online_batch_pending() {
                // A bounded online tick batch applied intermediate slices whose
                // single revision bump is still pending. Defer the coalesced
                // save until the batch finalizes so persistence cannot bump the
                // live revision an extra time (which would diverge from an
                // unlimited advance). The batch's final request re-arms saving.
                self.persistence_stats.record_skipped_unchanged();
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            if marker_matches && self.store.journal_len().await.unwrap_or(0) == 0 {
                self.persistence_stats.record_skipped_unchanged();
                if conflict_policy == ConflictPolicy::CoalescedTick {
                    debug!(captured_revision, "coalesced tick snapshot unchanged");
                }
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            self.persistence_stats.record_full_snapshot_serialize();
            let prep =
                prepare_snapshot_off_executor(captured, last_revision, last_fingerprint).await;
            let SnapshotPrepOutcome {
                world: captured,
                prepared,
            } = match prep {
                Ok(outcome) => outcome,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            let Some(prepared) = prepared else {
                let revision = if captured.revision >= captured_revision {
                    captured.revision
                } else {
                    captured_revision
                };
                self.set_saved_marker(Some(captured.persistence_marker()));
                self.bump_persist_epoch();
                self.persistence_stats.record_skipped_unchanged();
                if conflict_policy == ConflictPolicy::CoalescedTick {
                    debug!(revision, "coalesced tick snapshot unchanged");
                }
                return Ok(PersistOutcome::Unchanged(revision));
            };
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            let saved_marker = Some(captured.persistence_marker());
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            match save_result {
                Ok(()) => {
                    // Update durable bookkeeping/readiness immediately after the
                    // store write commits, before awaiting the world lock, so a
                    // cancellation while waiting cannot leave `last_saved_*`
                    // stale and block later saves with RevisionConflict.
                    self.last_saved_revision
                        .store(prepared.revision, Ordering::SeqCst);
                    self.set_saved_fingerprint(Some(prepared.fingerprint));
                    self.set_saved_marker(saved_marker);
                    self.journal_schema_ready.store(true, Ordering::SeqCst);
                    self.bump_persist_epoch();
                    self.mark_persistence_ok();
                    self.persistence_stats
                        .record_success(attempt_start.elapsed(), now_ms());
                    if prepared.bumped_revision {
                        let wait = Instant::now();
                        let mut live = self.world.lock().await;
                        self.persistence_stats
                            .record_world_lock_wait(wait.elapsed());
                        let hold = Instant::now();
                        if live.revision < prepared.revision {
                            live.revision = prepared.revision;
                        }
                        self.persistence_stats
                            .record_world_lock_hold(hold.elapsed());
                    }
                    Ok(PersistOutcome::Saved(prepared.revision))
                }
                Err(StoreError::RevisionConflict { stored, .. })
                    if conflict_policy == ConflictPolicy::CoalescedTick =>
                {
                    self.persistence_stats
                        .record_skipped_stale(attempt_start.elapsed());
                    if let Some(stored) = stored
                        && stored > self.last_saved_revision.load(Ordering::SeqCst)
                    {
                        self.last_saved_revision.store(stored, Ordering::SeqCst);
                        self.set_saved_fingerprint(None);
                        self.set_saved_marker(None);
                        self.bump_persist_epoch();
                    }
                    debug!(
                        attempted = prepared.revision,
                        ?stored,
                        "coalesced tick snapshot skipped as stale"
                    );
                    Ok(PersistOutcome::Stale {
                        attempted: prepared.revision,
                        stored,
                    })
                }
                Err(err) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failure(attempt_start.elapsed(), now_ms());
                    Err(persistence_error(err.to_string()))
                }
            }
        })
    }
}
