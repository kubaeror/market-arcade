//! Background virtual-clock ticker and idle-session watchdog.

use std::time::Duration;

use serde_json::json;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::state::{AppState, now_ms};
use crate::views::session_info;

/// Ticker cadence: at most four updates per second (design §3.3).
const TICK_INTERVAL: Duration = Duration::from_millis(250);
/// Idle watchdog cadence.
const IDLE_INTERVAL: Duration = Duration::from_secs(1);
/// Writer-lock connection keepalive cadence (also catches lock loss even
/// when no readiness probes arrive).
const WRITER_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);

/// Spawns the virtual-clock ticker, idle-session watchdog, coalesced tick
/// persistence worker and (when a PostgreSQL writer guard is active) the
/// writer-lock keepalive task.
#[must_use]
pub fn spawn_background_tasks(state: AppState) -> Vec<JoinHandle<()>> {
    let _ = state.start_tick_persist_worker();
    let ticker_state = state.clone();
    let ticker = tokio::spawn(async move {
        let mut interval = tokio::time::interval(TICK_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            tick_once(&ticker_state).await;
        }
    });
    let writer_state = state.clone();
    let idle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(IDLE_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            idle_check_once(&state).await;
        }
    });
    let mut tasks = vec![ticker, idle];
    if writer_state.writer_guard.is_some() {
        tasks.push(tokio::spawn(async move {
            let mut interval = tokio::time::interval(WRITER_KEEPALIVE_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                writer_keepalive_once(&writer_state).await;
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
    let outcome = {
        let _save_guard = state.save_lock.lock().await;
        let mut world = state.world.lock().await;
        if world
            .active_session
            .as_ref()
            .is_none_or(|session| session.catching_up)
        {
            None
        } else {
            let summary = world.advance_online_to(now);
            if summary.ticks > 0 {
                Some((summary, session_info(&world)))
            } else {
                None
            }
        }
    };
    let Some((summary, session)) = outcome else {
        return;
    };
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
    }));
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
        world.end_idle_session(now).map(|ended| {
            let revision = world.revision;
            let world_time_ms = world.world_time_ms;
            (ended, revision, world_time_ms)
        })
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

/// Spawns the chunked offline catch-up worker task for the active deferred
/// session. Keeps the API responsive by releasing the world lock between
/// small chunks, broadcasts throttled progress (<= 4 Hz), persists periodic
/// checkpoints and finishes with the Offline Report. If the worker exits
/// without completing while the session is still `catching_up`, readiness
/// fails with `catchup_worker_failed` until restart/recovery.
#[must_use]
pub fn spawn_catchup_task(state: AppState, session_id: String) -> JoinHandle<()> {
    state.clear_catchup_failed();
    tokio::spawn(async move {
        let completed = run_catchup_worker(&state, &session_id).await;
        if !completed {
            state.mark_catchup_failed_if_stuck(&session_id).await;
        }
    })
}

async fn run_catchup_worker(state: &AppState, session_id: &str) -> bool {
    let mut last_progress_ms = 0i64;
    loop {
        if !state.writer_lock_healthy() {
            return false;
        }
        let (step, progress, owns_token) = {
            let _save_guard = state.save_lock.lock().await;
            let mut world = state.world.lock().await;
            let owns_token = world
                .active_session
                .as_ref()
                .is_some_and(|session| session.id == session_id && session.catching_up)
                && world
                    .catchup_progress
                    .as_ref()
                    .is_some_and(|progress| progress.session_id == session_id);
            if !owns_token {
                return false;
            }
            let step = world.advance_catchup_step(10);
            let progress = world.catchup_progress.clone();
            (step, progress, owns_token)
        };
        if !owns_token {
            return false;
        }
        let now = now_ms();
        if step.done {
            let (report, session, revision, world_time_ms) = {
                let _save_guard = state.save_lock.lock().await;
                let mut world = state.world.lock().await;
                let still_owner = world
                    .active_session
                    .as_ref()
                    .is_some_and(|session| session.id == session_id && session.catching_up);
                if !still_owner {
                    return true;
                }
                let report = world.finish_deferred_catchup(now);
                let session = session_info(&world);
                (report, session, world.revision, world.world_time_ms)
            };
            if let Err(err) = state.persist_world().await {
                warn!(?err, "catch-up snapshot persist failed");
            }
            let speed = session.as_ref().map_or(1, |info| info.speed);
            state.broadcast(json!({
                "type": "session",
                "revision": revision,
                "reason": "catchup_completed",
                "active": session,
                "speed": speed,
                "world_time_ms": world_time_ms,
                "catching_up": false,
                "offline_report_ready": report.is_some(),
            }));
            state.broadcast(json!({
                "type": "offline_report",
                "revision": revision,
                "world_time_ms": world_time_ms,
                "ready": report.is_some(),
                "profile_id": report.as_ref().map(|r| r.profile_id.clone()),
            }));
            return true;
        }
        if now.saturating_sub(last_progress_ms) >= 250 {
            last_progress_ms = now;
            let revision = {
                let world = state.world.lock().await;
                world.revision
            };
            state.broadcast(json!({
                "type": "catchup_progress",
                "revision": revision,
                "processed_ticks": step.processed_ticks,
                "total_ticks": step.total_ticks,
                "progress_bps": step
                    .processed_ticks
                    .saturating_mul(10_000)
                    .checked_div(step.total_ticks)
                    .and_then(|value| i64::try_from(value).ok())
                    .unwrap_or(10_000),
                "world_time_ms": step.world_time_ms,
                "target_world_time_ms": step.target_world_time_ms,
            }));
        }
        if progress.is_some()
            && step.processed_ticks.is_multiple_of(200)
            && let Err(err) = state.persist_world().await
        {
            warn!(?err, "catch-up checkpoint persist failed");
        }
        tokio::task::yield_now().await;
    }
}
#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use persistence::MemoryWorldStore;
    use serde_json::json;

    use super::idle_check_once;
    use crate::bootstrap::{ServerConfig, bootstrap_with_store, default_data_dir};
    use crate::hardening::HardeningConfig;
    use crate::state::now_ms;

    async fn test_state() -> crate::state::AppState {
        let config = ServerConfig {
            data_dir: default_data_dir(),
            database_url: None,
            operator_key: "test-key".to_string(),
            session_secret: "test-secret".to_string(),
            world_seed: Some(42),
            version: "0.1.0",
            test_helpers: false,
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
