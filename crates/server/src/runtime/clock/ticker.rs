//! Virtual-clock ticker pass over the runtime world.

use std::time::Instant;

use engine::world::TickSummary;
use serde_json::json;

use super::MAX_TICKS_PER_TICK_SLICE;
use crate::runtime::state::RuntimeState;
use crate::runtime::types::{SessionInfo, now_ms, session_info};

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
pub async fn tick_once(state: &RuntimeState) {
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
