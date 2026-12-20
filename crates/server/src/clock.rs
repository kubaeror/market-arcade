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

/// Spawns the virtual-clock ticker and idle-session watchdog tasks.
#[must_use]
pub fn spawn_background_tasks(state: AppState) -> Vec<JoinHandle<()>> {
    let ticker_state = state.clone();
    let ticker = tokio::spawn(async move {
        let mut interval = tokio::time::interval(TICK_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            tick_once(&ticker_state).await;
        }
    });
    let idle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(IDLE_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            idle_check_once(&state).await;
        }
    });
    vec![ticker, idle]
}

/// One ticker pass: advances virtual time by real elapsed × active speed while
/// a session is active, broadcasts a `tick` event and persists when tick
/// boundaries were crossed.
pub async fn tick_once(state: &AppState) {
    let now = now_ms();
    let outcome = {
        let mut world = state.world.lock().await;
        if world.active_session.is_none() {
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
    if let Err(err) = state.persist_world().await {
        warn!(?err, "tick snapshot persist failed");
    }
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
    let now = now_ms();
    let ended = {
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use persistence::MemoryWorldStore;
    use serde_json::json;

    use super::idle_check_once;
    use crate::bootstrap::{ServerConfig, bootstrap_with_store, default_data_dir};
    use crate::state::now_ms;

    async fn test_state() -> crate::state::AppState {
        let config = ServerConfig {
            data_dir: default_data_dir(),
            database_url: None,
            operator_key: "test-key".to_string(),
            session_secret: "test-secret".to_string(),
            world_seed: Some(42),
            version: "0.1.0",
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
