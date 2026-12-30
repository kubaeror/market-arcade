//! Idle-session watchdog pass over the runtime world.

use serde_json::json;
use tracing::warn;

use crate::runtime::state::RuntimeState;
use crate::runtime::types::now_ms;

/// One idle-watchdog pass: ends the active session after the configured
/// inactivity window (x1 from that point on), persists and broadcasts.
pub async fn idle_check_once(state: &RuntimeState) {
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
