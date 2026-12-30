//! Chunked offline catch-up workers over the runtime world.

use std::sync::Arc;

use engine::sim::catchup::{CatchupOrigin, CatchupProgress, CatchupStep};
use engine::sim::offline::OfflineReport;
use engine::world::World;
use serde_json::json;
use tokio::task::JoinHandle;
use tracing::warn;

use super::{CATCHUP_CHECKPOINT_TICKS, CATCHUP_CHUNK_TICKS, CATCHUP_PROGRESS_INTERVAL_MS};
use crate::runtime::state::RuntimeState;
use crate::runtime::types::{SessionInfo, now_ms, session_info};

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
pub fn spawn_catchup_task(state: Arc<RuntimeState>, session_id: String) -> JoinHandle<()> {
    spawn_catchup_worker(state, CatchupWorkerKind::Session(session_id))
}

/// Spawns the chunked worker for deferred startup/restart recovery progress.
/// The session was already cleared; completion persists a coherent snapshot
/// and broadcasts a revision event when all recovery phases finish.
#[must_use]
pub fn spawn_recovery_catchup_task(state: Arc<RuntimeState>) -> JoinHandle<()> {
    spawn_catchup_worker(state, CatchupWorkerKind::Recovery)
}

fn spawn_catchup_worker(state: Arc<RuntimeState>, kind: CatchupWorkerKind) -> JoinHandle<()> {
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
async fn run_catchup_worker(state: &RuntimeState, kind: &CatchupWorkerKind) -> bool {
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
