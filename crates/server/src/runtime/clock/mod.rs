//! Transport-neutral virtual-clock ticker, idle-session watchdog, chunked
//! catch-up workers and cooperative shutdown draining.

use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinHandle;
use tracing::warn;

use crate::runtime::state::RuntimeState;

mod catchup;
mod idle;
mod keepalive;
mod ticker;

pub use catchup::{spawn_catchup_task, spawn_recovery_catchup_task};
pub use idle::idle_check_once;
pub use keepalive::writer_keepalive_once;
pub use ticker::tick_once;

/// Ticker cadence: at most four updates per second (design §3.3).
const TICK_INTERVAL: Duration = Duration::from_millis(250);
/// Idle watchdog cadence.
const IDLE_INTERVAL: Duration = Duration::from_secs(1);
/// Maximum ticks applied per ticker lock slice (keeps lock holds ≤1 tick).
pub(crate) const MAX_TICKS_PER_TICK_SLICE: u64 = 1;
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
/// shutdown persistence.
#[must_use]
pub fn spawn_background_tasks(state: Arc<RuntimeState>) -> Vec<JoinHandle<()>> {
    let _ = state.start_tick_persist_worker();
    let ticker_state = Arc::clone(&state);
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
    let idle_state = Arc::clone(&state);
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
    if state.writer_guard.is_some() {
        tasks.push(tokio::spawn(async move {
            let mut interval = tokio::time::interval(WRITER_KEEPALIVE_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    () = state.shutdown.cancelled() => break,
                    _ = interval.tick() => writer_keepalive_once(&state).await,
                }
            }
        }));
    }
    tasks
}

/// Cancels and drains background tasks and catches up workers cooperatively,
/// then stops/drains the coalesced tick persistence worker. The caller may
/// persist the final snapshot and release the writer guard afterwards.
pub async fn shutdown_background_tasks(state: &RuntimeState, tasks: Vec<JoinHandle<()>>) {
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
