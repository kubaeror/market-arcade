//! Background virtual-clock ticker, idle-session watchdog and chunked
//! catch-up workers, plus cooperative shutdown draining.

use std::time::{Duration, Instant};

use engine::sim::catchup::{CatchupOrigin, CatchupProgress, CatchupStep};
use engine::sim::offline::OfflineReport;
use engine::world::{TickSummary, World};
use serde_json::json;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::dto::SessionInfo;
use crate::state::{AppState, now_ms};
use crate::views::session_info;

/// Ticker cadence: at most four updates per second (design §3.3).
const TICK_INTERVAL: Duration = Duration::from_millis(250);
/// Idle watchdog cadence.
const IDLE_INTERVAL: Duration = Duration::from_secs(1);
/// Maximum ticks applied per ticker lock slice (keeps lock holds ≤1 tick).
const MAX_TICKS_PER_TICK_SLICE: u64 = 1;
/// Maximum ticks applied per chunked catch-up step before yielding.
const CATCHUP_CHUNK_TICKS: u64 = 10;
/// Minimum interval between `catchup_progress` SSE broadcasts (≤4 Hz).
const CATCHUP_PROGRESS_INTERVAL_MS: i64 = 250;
/// Persist a catch-up checkpoint each time the processed count crosses a
/// multiple of this many ticks.
const CATCHUP_CHECKPOINT_TICKS: u64 = 200;
/// Writer-lock connection keepalive cadence (also catches lock loss even
/// when no readiness probes arrive).
const WRITER_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);

/// Spawns the virtual-clock ticker, idle-session watchdog, coalesced tick
/// persistence worker and (when a PostgreSQL writer guard is active) the
/// writer-lock keepalive task. Ticker/idle/keepalive tasks exit cooperatively
/// when `state.shutdown` is cancelled; the persistence worker is drained by
/// [`AppState::shutdown_persistence`].
#[must_use]
pub fn spawn_background_tasks(state: AppState) -> Vec<JoinHandle<()>> {
    let _ = state.start_tick_persist_worker();
    let ticker_state = state.clone();
    let ticker = tokio::spawn(async move {
        let mut interval = tokio::time::interval(TICK_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                () = ticker_state.shutdown.cancelled() => break,
                _ = interval.tick() => tick_once(&ticker_state).await,
            }
        }
    });
    let idle_state = state.clone();
    let idle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(IDLE_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                () = idle_state.shutdown.cancelled() => break,
                _ = interval.tick() => idle_check_once(&idle_state).await,
            }
        }
    });
    let mut tasks = vec![ticker, idle];
    let writer_state = state;
    if writer_state.writer_guard.is_some() {
        tasks.push(tokio::spawn(async move {
            let mut interval = tokio::time::interval(WRITER_KEEPALIVE_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    () = writer_state.shutdown.cancelled() => break,
                    _ = interval.tick() => writer_keepalive_once(&writer_state).await,
                }
            }
        }));
    }
    tasks
}

/// One writer-lock keepalive probe: pings the held advisory-lock connection
/// and warns once on the healthy -> lost transition. Losing the lock is sticky
/// (the guard never flips back to healthy; restart is required).
pub async fn writer_keepalive_once(state: &AppState) {
    let Some(guard) = &state.writer_guard else {
        return;
    };
    let was_healthy = guard.is_healthy();
    if let Err(err) = guard.check_health().await
        && was_healthy
    {
        warn!(
            %err,
            "PostgreSQL writer advisory lock lost or unhealthy; /api/ready will fail and writes are rejected until restart"
        );
    }
}

/// Cancels and drains background tasks and catches up workers cooperatively,
/// then stops/drains the coalesced tick persistence worker. The caller may
/// persist the final snapshot and release the writer guard afterwards.
pub async fn shutdown_background_tasks(
    state: &crate::runtime::state::RuntimeState,
    tasks: Vec<JoinHandle<()>>,
) {
    state.shutdown.cancel();
    for task in tasks {
        if let Err(err) = task.await
            && err.is_panic()
        {
            warn!(?err, "background task panicked during shutdown");
        }
    }
    let catchup = { state.catchup_task.lock().await.take() };
    if let Some((token, handle)) = catchup
        && let Err(err) = handle.await
        && err.is_panic()
    {
        warn!(%token, ?err, "catch-up worker panicked during shutdown");
    }
    state.shutdown_persistence().await;
}

/// One ticker pass: advances virtual time by real elapsed × active speed while
/// a session is active, in bounded lock slices of at most
/// [`MAX_TICKS_PER_TICK_SLICE`] tick(s), yielding between slices until the
/// backlog for `now` is drained (or an interruption/shutdown/blocked state is
/// observed). Each slice takes `tick_commit_lock` and the world mutex (never
/// `save_lock`): `tick_commit_lock` serializes ticker slices against
/// trial-based world commits (mutation/catch-up/reset clone→swap), while the
/// world mutex serializes the slice state itself. Both locks are released
/// between slices and never held during metrics, broadcast or yield. Because
/// the ticker never holds `save_lock`, coalesced persistence never waits on
/// `save_lock` behind a ticker slice: its unchanged check, serialization and
/// final store write/bookkeeping avoid ticker engine contention. Capture still
/// acquires `save_lock` and then the world mutex, so it can wait for a ticker
/// slice to release `world` (that wait is recorded as a world-lock wait, not
/// `persist_save_lock_wait_ms`, but still counts toward total save latency);
/// captures also defer while a sliced online batch is pending. One coalesced
/// `tick` event and snapshot-persist request are
/// emitted only after the batch has its single final revision bump. Whole-pass
/// tick counters stay on `record_tick_latency`, while breakdown histograms are
/// recorded per slice. The `wait_save_lock` histogram records the per-slice
/// wait for `tick_commit_lock` (preserving its name and count semantics;
/// normally ~0).
#[allow(clippy::too_many_lines)]
pub async fn tick_once(state: &AppState) {
    if !state.writer_lock_healthy() {
        return;
    }
    let now = now_ms();
    let pass_started = Instant::now();
    let mut pass_ticks = 0_u64;
    let mut batch_last_notification_id: Option<u64> = None;
    let mut final_state: Option<(TickSummary, Option<SessionInfo>, bool)> = None;
    loop {
        if (!state.writer_lock_healthy() || state.shutdown.is_cancelled()) && pass_ticks == 0 {
            break;
        }
        let slice_started = Instant::now();
        let slice = {
            let commit_wait_started = Instant::now();
            let tick_commit_guard = state.tick_commit_lock.lock().await;
            let wait_save_lock = commit_wait_started.elapsed();
            let world_wait_started = Instant::now();
            let mut world = state.world.lock().await;
            let wait_world_lock = world_wait_started.elapsed();
            let work_started = Instant::now();
            let blocked = !state.writer_lock_healthy()
                || state.shutdown.is_cancelled()
                || world.operator_paused
                || world
                    .active_session
                    .as_ref()
                    .is_none_or(|session| session.catching_up)
                || world.restart_catchup_pending();
            let mut slice_outcome: Option<(TickSummary, Option<SessionInfo>, bool, u64)> = None;
            let mut finalize_outcome: Option<(TickSummary, Option<SessionInfo>, bool)> = None;
            let mut backlog_ticks = 0_u64;
            if blocked {
                if world.online_batch_pending() {
                    let summary = world.finalize_online_batch();
                    let has_new_notifications = batch_last_notification_id.is_some_and(|last_id| {
                        world.active_profile().is_some_and(|profile| {
                            profile.notifications.iter().any(|note| note.id > last_id)
                        })
                    });
                    finalize_outcome = Some((summary, session_info(&world), has_new_notifications));
                }
            } else {
                if batch_last_notification_id.is_none() {
                    batch_last_notification_id = Some(
                        world
                            .active_profile()
                            .and_then(|profile| profile.notifications.last().map(|note| note.id))
                            .unwrap_or(0),
                    );
                }
                backlog_ticks = world.pending_online_ticks(now);
                let summary = world.advance_online_with_limit(now, MAX_TICKS_PER_TICK_SLICE);
                if summary.ticks > 0 {
                    let remaining_ticks = world.pending_online_ticks(now);
                    let has_new_notifications = batch_last_notification_id.is_some_and(|last_id| {
                        world.active_profile().is_some_and(|profile| {
                            profile.notifications.iter().any(|note| note.id > last_id)
                        })
                    });
                    let session = if remaining_ticks == 0 {
                        session_info(&world)
                    } else {
                        None
                    };
                    slice_outcome =
                        Some((summary, session, has_new_notifications, remaining_ticks));
                }
            }
            let work = work_started.elapsed();
            drop(world);
            drop(tick_commit_guard);
            (
                slice_outcome,
                finalize_outcome,
                backlog_ticks,
                wait_save_lock,
                wait_world_lock,
                work,
            )
        };
        let (slice_outcome, finalize_outcome, backlog_ticks, wait_save_lock, wait_world_lock, work) =
            slice;
        if let Some((summary, session, has_new_notifications, remaining_ticks)) = slice_outcome {
            let slice_total = slice_started.elapsed();
            state.observability.metrics().record_tick_perf(
                slice_total,
                wait_save_lock,
                wait_world_lock,
                work,
                summary.ticks,
                backlog_ticks,
            );
            pass_ticks = pass_ticks.saturating_add(summary.ticks);
            if remaining_ticks == 0 {
                final_state = Some((summary, session, has_new_notifications));
                break;
            }
            tokio::task::yield_now().await;
            continue;
        }
        if let Some(outcome) = finalize_outcome {
            final_state = Some(outcome);
        }
        break;
    }
    if pass_ticks > 0 {
        let batch_total = pass_started.elapsed();
        state
            .observability
            .metrics()
            .record_tick_latency(batch_total, pass_ticks);
        if let Some((summary, session, has_new_notifications)) = final_state
            && !state.shutdown.is_cancelled()
        {
            state.request_tick_persist();
            let speed = session.as_ref().map_or(1, |info| info.speed);
            let session_id = session.as_ref().map(|info| info.session_id.clone());
            let profile_id = session.as_ref().map(|info| info.profile_id.clone());
            state.broadcast(json!({
                "type": "tick",
                "revision": summary.revision,
                "world_time_ms": summary.world_time_ms,
                "ticks": pass_ticks,
                "speed": speed,
                "session_id": session_id,
                "profile_id": profile_id,
                "coalesce": true,
            }));
            if has_new_notifications {
                // Private notification content (titles, target prices, watched
                // items, offers) is never broadcast on the public SSE stream.
                // This frame is a generic invalidation hint; authenticated
                // clients fetch their own inbox through `/api/me` with the
                // session cookie.
                state.broadcast(json!({
                    "type": "notification",
                    "revision": summary.revision,
                    "world_time_ms": summary.world_time_ms,
                }));
            }
        }
    }
}

/// One idle-watchdog pass: ends the active session after the configured
/// inactivity window (x1 from that point on), persists and broadcasts.
pub async fn idle_check_once(state: &AppState) {
    if !state.writer_lock_healthy() {
        return;
    }
    let now = now_ms();
    let ended = {
        let _save_guard = state.save_lock.lock().await;
        let mut world = state.world.lock().await;
        if world.operator_paused {
            None
        } else {
            // Reconcile a heartbeat recorded without `save_lock` so a freshly
            // active session is not ended from a stale world copy.
            state.merge_runtime_heartbeat(&mut world);
            let ended = world.end_idle_session(now);
            if ended.is_some() {
                state.clear_runtime_heartbeat();
            }
            ended.map(|ended| {
                let revision = world.revision;
                let world_time_ms = world.world_time_ms;
                (ended, revision, world_time_ms)
            })
        }
    };
    let Some((ended, revision, world_time_ms)) = ended else {
        return;
    };
    if let Err(err) = state.persist_world().await {
        warn!(?err, "idle session snapshot persist failed");
    }
    state.broadcast(json!({
        "type": "session",
        "revision": revision,
        "reason": "idle_timeout",
        "active": null,
        "speed": 1,
        "world_time_ms": world_time_ms,
        "ended_session_id": ended.session_id,
        "ended_profile_id": ended.profile_id,
    }));
}

#[derive(Clone)]
enum CatchupWorkerKind {
    Session(String),
    Recovery,
}

struct CatchupProgressUpdate {
    step: CatchupStep,
    progress: CatchupProgress,
    previous_processed: u64,
    revision: u64,
}

struct CatchupFinished {
    origin: CatchupOrigin,
    report: Option<OfflineReport>,
    session: Option<SessionInfo>,
    revision: u64,
    world_time_ms: i64,
    profile_id: String,
    has_more: bool,
}

enum CatchupOutcome {
    Progress(Box<CatchupProgressUpdate>),
    FinishPending {
        origin: CatchupOrigin,
        target_real_ms: i64,
        profile_id: String,
    },
}

fn worker_owns(world: &World, kind: &CatchupWorkerKind, progress: &CatchupProgress) -> bool {
    match kind {
        CatchupWorkerKind::Session(session_id) => {
            progress.origin == CatchupOrigin::Session
                && progress.session_id == *session_id
                && world.active_session.as_ref().is_some_and(|session| {
                    session.catching_up
                        && session.id == *session_id
                        && session.profile_id == progress.profile_id
                })
        }
        CatchupWorkerKind::Recovery => {
            world.active_session.is_none() && progress.origin.is_restart()
        }
    }
}

/// Spawns the chunked offline catch-up worker task for the active deferred
/// session. Keeps the API responsive by releasing the world lock between
/// small chunks, broadcasts throttled progress (<= 4 Hz), persists periodic
/// checkpoints and finishes with the Offline Report. If the worker exits
/// without completing while the session is still `catching_up`, readiness
/// fails with `catchup_worker_failed` until restart/recovery.
#[must_use]
pub fn spawn_catchup_task(state: AppState, session_id: String) -> JoinHandle<()> {
    spawn_catchup_worker(state, CatchupWorkerKind::Session(session_id))
}

/// Spawns the chunked worker for deferred startup/restart recovery progress.
/// The session was already cleared; completion persists a coherent snapshot
/// and broadcasts a revision event when all recovery phases finish.
#[must_use]
pub fn spawn_recovery_catchup_task(state: AppState) -> JoinHandle<()> {
    spawn_catchup_worker(state, CatchupWorkerKind::Recovery)
}

fn spawn_catchup_worker(state: AppState, kind: CatchupWorkerKind) -> JoinHandle<()> {
    state.clear_catchup_failed();
    tokio::spawn(async move {
        let completed = run_catchup_worker(&state, &kind).await;
        if !completed && !state.shutdown.is_cancelled() {
            let session_id = match &kind {
                CatchupWorkerKind::Session(session_id) => Some(session_id.as_str()),
                CatchupWorkerKind::Recovery => None,
            };
            state.mark_catchup_failed_if_stuck(session_id).await;
        }
    })
}

#[allow(clippy::too_many_lines)]
async fn run_catchup_worker(state: &AppState, kind: &CatchupWorkerKind) -> bool {
    let mut last_progress_ms = 0i64;
    loop {
        if state.shutdown.is_cancelled() {
            return true;
        }
        if !state.writer_lock_healthy() {
            return false;
        }
        let outcome = {
            let _save_guard = state.save_lock.lock().await;
            let mut world = state.world.lock().await;
            if state.shutdown.is_cancelled() {
                return true;
            }
            if world.operator_paused {
                return true;
            }
            let Some(progress_before) = world.catchup_progress.clone() else {
                return false;
            };
            if !worker_owns(&world, kind, &progress_before) {
                return false;
            }
            let origin = progress_before.origin;
            let remaining = progress_before
                .total_ticks
                .saturating_sub(progress_before.processed_ticks);
            if remaining <= CATCHUP_CHUNK_TICKS {
                // Never leave a `done` progress visible in the live world:
                // apply the final chunk and phase finish atomically with its
                // snapshot persistence (and any chained restart phase start).
                CatchupOutcome::FinishPending {
                    origin,
                    target_real_ms: progress_before.target_real_ms,
                    profile_id: progress_before.profile_id,
                }
            } else {
                let step = world.advance_catchup_step(CATCHUP_CHUNK_TICKS);
                let progress = world
                    .catchup_progress
                    .clone()
                    .unwrap_or_else(|| progress_before.clone());
                CatchupOutcome::Progress(Box::new(CatchupProgressUpdate {
                    step,
                    progress,
                    previous_processed: progress_before.processed_ticks,
                    revision: world.revision,
                }))
            }
        };
        if state.shutdown.is_cancelled() {
            return true;
        }
        match outcome {
            CatchupOutcome::Progress(update) => {
                let update = *update;
                let now = now_ms();
                if now.saturating_sub(last_progress_ms) >= CATCHUP_PROGRESS_INTERVAL_MS {
                    last_progress_ms = now;
                    state.broadcast(json!({
                        "type": "catchup_progress",
                        "revision": update.revision,
                        "processed_ticks": update.step.processed_ticks,
                        "total_ticks": update.step.total_ticks,
                        "progress_bps": update.progress.progress_bps(),
                        "world_time_ms": update.step.world_time_ms,
                        "target_world_time_ms": update.step.target_world_time_ms,
                        "profile_id": update.progress.profile_id,
                    }));
                }
                let crossed_checkpoint = update.step.processed_ticks / CATCHUP_CHECKPOINT_TICKS
                    != update.previous_processed / CATCHUP_CHECKPOINT_TICKS;
                if crossed_checkpoint && let Err(err) = state.persist_checkpoint().await {
                    warn!(?err, "catch-up checkpoint persist failed");
                }
                tokio::task::yield_now().await;
            }
            CatchupOutcome::FinishPending {
                origin,
                target_real_ms,
                profile_id,
            } => {
                if state.shutdown.is_cancelled() {
                    return true;
                }
                let finish_now = match origin {
                    CatchupOrigin::Session => now_ms(),
                    CatchupOrigin::RestartDeferred | CatchupOrigin::RestartOffline => {
                        target_real_ms
                    }
                };
                let committed = state
                    .commit_catchup_finish(|world| {
                        if world
                            .catchup_progress
                            .as_ref()
                            .is_some_and(|progress| progress.processed_ticks < progress.total_ticks)
                        {
                            let _ = world.advance_catchup_step(CATCHUP_CHUNK_TICKS);
                        }
                        let report = world.finish_deferred_catchup(finish_now);
                        let has_more = world.catchup_progress.is_some();
                        let session = match origin {
                            CatchupOrigin::Session => session_info(world),
                            CatchupOrigin::RestartDeferred | CatchupOrigin::RestartOffline => None,
                        };
                        let profile_id = report
                            .as_ref()
                            .map_or_else(|| profile_id.clone(), |report| report.profile_id.clone());
                        Ok(CatchupFinished {
                            origin,
                            report,
                            session,
                            revision: world.revision,
                            world_time_ms: world.world_time_ms,
                            profile_id,
                            has_more,
                        })
                    })
                    .await;
                let finished = match committed {
                    Ok((finished, _, _)) => finished,
                    Err(err) => {
                        warn!(?err, "catch-up snapshot persist failed");
                        return false;
                    }
                };
                let ready = finished.report.is_some();
                if finished.origin == CatchupOrigin::Session {
                    let speed = finished.session.as_ref().map_or(1, |info| info.speed);
                    state.broadcast(json!({
                        "type": "session",
                        "revision": finished.revision,
                        "reason": "catchup_completed",
                        "active": finished.session,
                        "speed": speed,
                        "world_time_ms": finished.world_time_ms,
                        "catching_up": false,
                        "offline_report_ready": ready,
                    }));
                    state.broadcast(json!({
                        "type": "offline_report",
                        "revision": finished.revision,
                        "world_time_ms": finished.world_time_ms,
                        "ready": ready,
                        "profile_id": finished.profile_id,
                    }));
                    return true;
                }
                if ready {
                    state.broadcast(json!({
                        "type": "offline_report",
                        "revision": finished.revision,
                        "world_time_ms": finished.world_time_ms,
                        "ready": true,
                        "profile_id": finished.profile_id,
                    }));
                }
                if finished.has_more {
                    tokio::task::yield_now().await;
                    continue;
                }
                state.broadcast(json!({
                    "type": "revision",
                    "revision": finished.revision,
                    "world_time_ms": finished.world_time_ms,
                    "reason": "startup_catchup_completed",
                }));
                return true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use persistence::MemoryWorldStore;
    use serde_json::json;

    use super::{MAX_TICKS_PER_TICK_SLICE, idle_check_once, tick_once};
    use crate::bootstrap::{ServerConfig, bootstrap_with_store};
    use crate::hardening::HardeningConfig;
    use crate::state::{PersistOutcome, now_ms};

    fn test_data_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
    }

    async fn test_state() -> crate::state::AppState {
        let config = ServerConfig {
            data_dir: test_data_dir(),
            database_url: None,
            operator_key: "test-key".to_string(),
            session_secret: "test-secret".to_string(),
            world_seed: Some(42),
            version: "0.1.0",
            test_helpers: false,
            startup_catchup_max_ticks: None,
            allow_memory_store: true,
            database_connect_attempts: Some(1),
            tick_persist_interval_ms: None,
            hardening: HardeningConfig::permissive_for_tests(),
        };
        bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
            .await
            .expect("test state")
    }

    #[tokio::test]
    async fn default_tick_persist_interval_bootstraps_to_15_seconds() {
        let state = test_state().await;
        assert_eq!(state.tick_persist_interval_ms, 15_000);
    }

    #[tokio::test]
    async fn tick_once_records_tick_breakdown_histograms() {
        let state = test_state().await;
        {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile("Tick Perf", domain::Difficulty::Standard, None, now)
                .expect("profile");
            world
                .select_session(&profile.id, false, now)
                .expect("session");
            let tick_ms = world.rules.tick_ms.max(1);
            world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(2));
        }
        tick_once(&state).await;
        let metrics = state.observability.metrics();
        let perf = metrics.tick_perf_metrics();
        // Two due ticks -> two one-tick lock slices within one tick_once pass.
        assert_eq!(perf.batch_total_ms.count, 2);
        assert_eq!(perf.wait_save_lock_ms.count, 2);
        assert_eq!(perf.wait_world_lock_ms.count, 2);
        assert_eq!(perf.work_ms.count, 2);
        assert_eq!(perf.ticks_per_batch.count, 2);
        assert_eq!(perf.ticks_per_batch.sum, 2);
        assert_eq!(perf.ticks_per_batch.min, 1);
        assert_eq!(perf.ticks_per_batch.max, 1);
        assert_eq!(perf.backlog_ticks.count, 2);
        assert_eq!(perf.backlog_ticks.min, 1);
        assert_eq!(perf.backlog_ticks.max, 2);
        assert_eq!(perf.backlog_ticks.sum, 3);
        let tick = metrics.tick_latency_metrics();
        assert_eq!(tick.batches_total, 1);
        assert_eq!(tick.ticks_total, perf.ticks_per_batch.sum);
        assert!(tick.last_ms >= perf.batch_total_ms.max);
    }

    #[tokio::test]
    async fn tick_once_advances_due_tick_while_save_lock_is_held() {
        let state = test_state().await;
        let initial_ticks = {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile("Save Lock Held", domain::Difficulty::Standard, None, now)
                .expect("profile");
            world
                .select_session(&profile.id, false, now)
                .expect("session");
            let tick_ms = world.rules.tick_ms.max(1);
            world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(2));
            world.ticks_processed
        };
        // Persistence-style external contention on save_lock must not stall the
        // ticker, which serializes with trial commits via tick_commit_lock only.
        let _save_guard = state.save_lock.lock().await;
        tokio::time::timeout(std::time::Duration::from_secs(2), tick_once(&state))
            .await
            .expect("tick_once must not block on save_lock");
        let world = state.world.lock().await;
        assert_eq!(world.ticks_processed, initial_ticks + 2);
        assert!(!world.online_batch_pending());
        let perf = state.observability.metrics().tick_perf_metrics();
        assert_eq!(perf.wait_save_lock_ms.count, 2);
        assert_eq!(perf.wait_world_lock_ms.count, 2);
        assert_eq!(perf.ticks_per_batch.sum, 2);
    }

    #[tokio::test]
    async fn tick_once_drains_backlog_in_slices_deterministically() {
        let state = test_state().await;
        let mut rx = state.events.subscribe();
        let initial = {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile("Backlog Tester", domain::Difficulty::Standard, None, now)
                .expect("profile");
            world
                .select_session(&profile.id, false, now)
                .expect("session");
            let tick_ms = world.rules.tick_ms.max(1);
            world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
            world.clone()
        };
        tick_once(&state).await;
        let (world, final_target) = {
            let world = state.world.lock().await;
            (world.clone(), world.last_clock_real_ms)
        };
        assert_eq!(world.ticks_processed, initial.ticks_processed + 8);
        assert_eq!(world.pending_online_ticks(final_target), 0);
        assert!(!world.online_batch_pending());
        let perf = state.observability.metrics().tick_perf_metrics();
        assert_eq!(perf.ticks_per_batch.count, 8);
        assert_eq!(perf.ticks_per_batch.max, MAX_TICKS_PER_TICK_SLICE);
        assert_eq!(perf.ticks_per_batch.min, 1);
        assert_eq!(perf.ticks_per_batch.sum, 8);
        assert_eq!(perf.backlog_ticks.count, 8);
        assert_eq!(perf.backlog_ticks.min, 1);
        assert_eq!(perf.backlog_ticks.max, 8);
        assert_eq!(perf.backlog_ticks.sum, 36);
        assert_eq!(
            state
                .observability
                .metrics()
                .tick_latency_metrics()
                .batches_total,
            1
        );
        let event = rx.try_recv().expect("tick event");
        assert_eq!(event["type"], "tick");
        assert_eq!(event["ticks"], 8);
        assert_eq!(event["revision"], world.revision);

        let mut baseline = initial.clone();
        let baseline_summary = baseline.advance_online_to(final_target);
        assert_eq!(baseline_summary.ticks, 8);
        assert_eq!(world.world_time_ms, baseline.world_time_ms);
        assert_eq!(world.ticks_processed, baseline.ticks_processed);
        assert_eq!(world.revision, baseline.revision);
        assert_eq!(
            world.to_snapshot_value().expect("world snapshot"),
            baseline.to_snapshot_value().expect("baseline snapshot")
        );
    }

    #[tokio::test]
    async fn tick_once_finalizes_pending_batch_when_interrupted() {
        let state = test_state().await;
        let mut rx = state.events.subscribe();
        let initial = {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile("Interrupt Tester", domain::Difficulty::Standard, None, now)
                .expect("profile");
            world
                .select_session(&profile.id, false, now)
                .expect("session");
            let tick_ms = world.rules.tick_ms.max(1);
            world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
            world.clone()
        };
        let initial_ticks = initial.ticks_processed;
        let pause_state = state.clone();
        let pauser = tokio::spawn(async move {
            loop {
                let mut world = pause_state.world.lock().await;
                if world.ticks_processed > initial_ticks {
                    world.operator_paused = true;
                    break;
                }
                drop(world);
                tokio::task::yield_now().await;
            }
        });
        let (pause_result, ()) = tokio::join!(pauser, tick_once(&state));
        pause_result.expect("pauser task");
        let world = state.world.lock().await.clone();
        assert_eq!(world.ticks_processed, initial_ticks + 1);
        assert!(world.operator_paused);
        assert!(!world.online_batch_pending());
        let mut baseline = initial;
        let baseline_summary = baseline.advance_online_to(world.last_clock_real_ms);
        assert_eq!(baseline_summary.ticks, 1);
        assert_eq!(world.revision, baseline.revision);
        assert_eq!(world.ticks_processed, baseline.ticks_processed);
        assert_eq!(world.world_time_ms, baseline.world_time_ms);
        baseline.operator_paused = true;
        assert_eq!(
            world.to_snapshot_value().expect("world snapshot"),
            baseline.to_snapshot_value().expect("baseline snapshot")
        );
        let event = rx.try_recv().expect("tick event");
        assert_eq!(event["type"], "tick");
        assert_eq!(event["ticks"], 1);
        assert_eq!(event["revision"], world.revision);
    }

    #[tokio::test]
    async fn tick_once_defers_mid_backlog_persist_without_extra_revision_bump() {
        let state = test_state().await;
        let mut rx = state.events.subscribe();
        {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile(
                    "Persist Race Tester",
                    domain::Difficulty::Standard,
                    None,
                    now,
                )
                .expect("profile");
            world
                .select_session(&profile.id, false, now)
                .expect("session");
            let tick_ms = world.rules.tick_ms.max(1);
            world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
        }
        let saved_revision = state.persist_world().await.expect("persist baseline");
        let initial = state.world.lock().await.clone();
        assert_eq!(initial.revision, saved_revision);
        let initial_ticks = initial.ticks_processed;
        // Pre-arm a coalesced persist request (as if the previous ticker pass
        // had not flushed yet) so the flush races the in-progress slices.
        state.request_tick_persist();
        let flush_now = now_ms().saturating_add(60_000);
        let flusher_state = state.clone();
        let flusher = tokio::spawn(async move {
            loop {
                let progressed = {
                    let world = flusher_state.world.lock().await;
                    world.ticks_processed > initial_ticks
                };
                if progressed {
                    break;
                }
                tokio::task::yield_now().await;
            }
            flusher_state.flush_tick_persist_if_due(flush_now).await
        });
        let (flush_result, ()) = tokio::join!(flusher, tick_once(&state));
        let flush_outcome = flush_result
            .expect("flusher task")
            .expect("mid-backlog flush attempt");
        assert!(
            matches!(flush_outcome, Ok(PersistOutcome::Unchanged(_))),
            "mid-backlog coalesced flush must defer without bumping: {flush_outcome:?}"
        );
        assert!(
            state.persistence_metrics().save_skipped_unchanged >= 1,
            "mid-backlog deferral must be counted as skipped unchanged"
        );
        let final_saved = state
            .flush_tick_persist_if_due(flush_now + 60_000)
            .await
            .expect("final flush attempt")
            .expect("final save");
        let final_saved_revision = match final_saved {
            PersistOutcome::Saved(revision) | PersistOutcome::Unchanged(revision) => revision,
            other @ PersistOutcome::Stale { .. } => {
                panic!("unexpected final persistence outcome: {other:?}")
            }
        };
        let world = state.world.lock().await.clone();
        assert_eq!(world.ticks_processed, initial_ticks + 8);
        assert!(!world.online_batch_pending());
        let mut baseline = initial;
        let baseline_summary = baseline.advance_online_to(world.last_clock_real_ms);
        assert_eq!(baseline_summary.ticks, 8);
        assert_eq!(world.revision, baseline.revision);
        assert_eq!(final_saved_revision, world.revision);
        assert_eq!(
            state.last_saved_revision.load(Ordering::SeqCst),
            world.revision
        );
        assert_eq!(world.ticks_processed, baseline.ticks_processed);
        assert_eq!(world.world_time_ms, baseline.world_time_ms);
        assert_eq!(
            world.to_snapshot_value().expect("world snapshot"),
            baseline.to_snapshot_value().expect("baseline snapshot")
        );
        let event = rx.try_recv().expect("tick event");
        assert_eq!(event["type"], "tick");
        assert_eq!(event["ticks"], 8);
        assert_eq!(event["revision"], world.revision);
    }

    #[tokio::test]
    async fn tick_once_releases_world_lock_between_slices() {
        let state = test_state().await;
        let initial_ticks = {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile("Lock Yield Tester", domain::Difficulty::Standard, None, now)
                .expect("profile");
            world
                .select_session(&profile.id, false, now)
                .expect("session");
            let tick_ms = world.rules.tick_ms.max(1);
            world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
            world.ticks_processed
        };
        let stop = Arc::new(AtomicBool::new(false));
        let observed = Arc::new(Mutex::new(Vec::new()));
        let observer_state = state.clone();
        let observer_stop = Arc::clone(&stop);
        let observer_observed = Arc::clone(&observed);
        let observer_task = tokio::spawn(async move {
            while !observer_stop.load(Ordering::SeqCst) {
                let ticks = {
                    let world = observer_state.world.lock().await;
                    world.ticks_processed
                };
                observer_observed.lock().expect("observed").push(ticks);
                tokio::task::yield_now().await;
            }
        });
        tick_once(&state).await;
        stop.store(true, Ordering::SeqCst);
        observer_task.await.expect("observer task");
        let final_ticks = state.world.lock().await.ticks_processed;
        assert_eq!(final_ticks, initial_ticks + 8);
        let observed = observed.lock().expect("observed");
        assert!(
            observed
                .iter()
                .any(|&ticks| ticks > initial_ticks && ticks < final_ticks),
            "world lock was not acquired between slices: observed={observed:?} initial={initial_ticks} final={final_ticks}"
        );
    }

    #[tokio::test]
    async fn idle_watchdog_ends_session_and_sets_x1() {
        let state = test_state().await;
        let mut rx = state.events.subscribe();
        let (profile_id, session_id) = {
            let mut world = state.world.lock().await;
            let profile = world
                .create_profile("Idle Tester", domain::Difficulty::Standard, None, now_ms())
                .expect("profile");
            let start = world
                .select_session(&profile.id, false, now_ms())
                .expect("session");
            // Pretend the last heartbeat was over 30 s ago.
            world
                .active_session
                .as_mut()
                .expect("active")
                .last_heartbeat_ms -= 31_000;
            world
                .set_speed(&start.session.id, 25, now_ms())
                .expect("speed");
            (profile.id, start.session.id)
        };
        idle_check_once(&state).await;
        {
            let world = state.world.lock().await;
            assert!(world.active_session.is_none());
            assert_eq!(world.speed, 1);
            assert!(world.session_ended_at_ms.is_some());
        }
        let event = rx.recv().await.expect("broadcast event");
        assert_eq!(event["type"], "session");
        assert_eq!(event["reason"], "idle_timeout");
        assert_eq!(event["active"], json!(null));
        assert_eq!(event["ended_profile_id"], json!(profile_id));
        assert_eq!(event["ended_session_id"], json!(session_id));
    }

    #[tokio::test]
    async fn stale_runtime_heartbeat_does_not_extend_different_session() {
        let state = test_state().await;
        let session_id = {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile("Session B", domain::Difficulty::Standard, None, now)
                .expect("profile");
            let start = world
                .select_session(&profile.id, false, now)
                .expect("session");
            let active = world.active_session.as_mut().expect("active");
            active.last_heartbeat_ms = now.saturating_sub(31_000);
            start.session.id
        };
        state.record_runtime_heartbeat("s_stale_other_session", now_ms());
        idle_check_once(&state).await;
        let world = state.world.lock().await;
        assert!(
            world.active_session.is_none(),
            "stale cache for another session must not extend {session_id}"
        );
    }

    #[tokio::test]
    async fn trial_heartbeat_merge_preserves_shared_cache_until_authoritative_swap() {
        let state = test_state().await;
        let session_id = {
            let mut world = state.world.lock().await;
            let now = now_ms();
            let profile = world
                .create_profile("Trial Merge", domain::Difficulty::Standard, None, now)
                .expect("profile");
            let start = world
                .select_session(&profile.id, false, now)
                .expect("session");
            start.session.id
        };
        state.record_runtime_heartbeat("s_failed_trial_other", 12_345);
        let mut trial = state.world.lock().await.clone();

        state.merge_runtime_heartbeat_into_trial(&mut trial);
        assert_eq!(
            trial
                .active_session
                .as_ref()
                .map(|session| session.id.as_str()),
            Some(session_id.as_str())
        );
        assert!(
            state
                .runtime_heartbeat
                .lock()
                .expect("runtime cache")
                .as_ref()
                .is_some_and(|entry| entry.session_id == "s_failed_trial_other"),
            "non-authoritative trial merge must not clear the shared cache"
        );

        let mut live = state.world.lock().await.clone();
        state.merge_runtime_heartbeat(&mut live);
        assert!(
            state
                .runtime_heartbeat
                .lock()
                .expect("runtime cache")
                .is_none(),
            "authoritative live merge clears a mismatched stale entry"
        );
    }
}
