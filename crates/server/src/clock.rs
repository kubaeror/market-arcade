//! Background virtual-clock ticker, idle-session watchdog and chunked
//! catch-up workers, plus cooperative shutdown draining.

use std::time::{Duration, Instant};

use engine::sim::catchup::{CatchupOrigin, CatchupProgress, CatchupStep};
use engine::sim::offline::OfflineReport;
use engine::world::World;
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
pub async fn shutdown_background_tasks(state: &AppState, tasks: Vec<JoinHandle<()>>) {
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
/// a session is active, broadcasts a `tick` event and requests a coalesced
/// snapshot save when tick boundaries were crossed. The save/commit lock
/// serializes the in-memory advance with mutations; the coalescing worker
/// bounds real-time disk/JSONB write cadence.
pub async fn tick_once(state: &AppState) {
    if !state.writer_lock_healthy() {
        return;
    }
    let now = now_ms();
    let started = Instant::now();
    let (outcome, wait_save_lock, wait_world_lock, work) = {
        let save_wait_started = Instant::now();
        let _save_guard = state.save_lock.lock().await;
        let wait_save_lock = save_wait_started.elapsed();
        let world_wait_started = Instant::now();
        let mut world = state.world.lock().await;
        let wait_world_lock = world_wait_started.elapsed();
        let work_started = Instant::now();
        let outcome = if world.operator_paused
            || world
                .active_session
                .as_ref()
                .is_none_or(|session| session.catching_up)
            || world.restart_catchup_pending()
        {
            None
        } else {
            let last_notification_id = world
                .active_profile()
                .and_then(|profile| profile.notifications.last().map(|note| note.id))
                .unwrap_or(0);
            let summary = world.advance_online_to(now);
            if summary.ticks > 0 {
                let has_new_notifications = world.active_profile().is_some_and(|profile| {
                    profile
                        .notifications
                        .iter()
                        .any(|note| note.id > last_notification_id)
                });
                Some((summary, session_info(&world), has_new_notifications))
            } else {
                None
            }
        };
        drop(world);
        let work = work_started.elapsed();
        (outcome, wait_save_lock, wait_world_lock, work)
    };
    let Some((summary, session, has_new_notifications)) = outcome else {
        return;
    };
    let batch_total = started.elapsed();
    let metrics = state.observability.metrics();
    metrics.record_tick_latency(batch_total, summary.ticks);
    metrics.record_tick_perf(
        batch_total,
        wait_save_lock,
        wait_world_lock,
        work,
        summary.ticks,
    );
    state.request_tick_persist();
    let speed = session.as_ref().map_or(1, |info| info.speed);
    let session_id = session.as_ref().map(|info| info.session_id.clone());
    let profile_id = session.as_ref().map(|info| info.profile_id.clone());
    state.broadcast(json!({
        "type": "tick",
        "revision": summary.revision,
        "world_time_ms": summary.world_time_ms,
        "ticks": summary.ticks,
        "speed": speed,
        "session_id": session_id,
        "profile_id": profile_id,
        "coalesce": true,
    }));
    if has_new_notifications {
        // Private notification content (titles, target prices, watched items,
        // offers) is never broadcast on the public SSE stream. This frame is a
        // generic invalidation hint; authenticated clients fetch their own
        // inbox through `/api/me` with the session cookie.
        state.broadcast(json!({
            "type": "notification",
            "revision": summary.revision,
            "world_time_ms": summary.world_time_ms,
        }));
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
            world.end_idle_session(now).map(|ended| {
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
    use std::sync::Arc;

    use persistence::MemoryWorldStore;
    use serde_json::json;

    use super::{idle_check_once, tick_once};
    use crate::bootstrap::{ServerConfig, bootstrap_with_store};
    use crate::hardening::HardeningConfig;
    use crate::state::now_ms;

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
        assert_eq!(perf.batch_total_ms.count, 1);
        assert_eq!(perf.wait_save_lock_ms.count, 1);
        assert_eq!(perf.wait_world_lock_ms.count, 1);
        assert_eq!(perf.work_ms.count, 1);
        assert_eq!(perf.ticks_per_batch.count, 1);
        assert!(perf.ticks_per_batch.min >= 1);
        assert!(perf.ticks_per_batch.max >= perf.ticks_per_batch.min);
        let tick = metrics.tick_latency_metrics();
        assert_eq!(tick.batches_total, 1);
        assert_eq!(tick.ticks_total, perf.ticks_per_batch.sum);
        assert_eq!(tick.last_ms, perf.batch_total_ms.max);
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
}
