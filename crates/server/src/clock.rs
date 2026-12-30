//! Server adapter for background virtual-clock tasks.
//!
//! The clock/catch-up/keepalive core lives in the transport-neutral
//! [`crate::runtime::clock`] module; these wrappers keep the existing
//! [`AppState`] signatures for the server.

use std::sync::Arc;

use tokio::task::JoinHandle;

use crate::state::AppState;

#[cfg(test)]
pub(crate) use crate::runtime::clock::MAX_TICKS_PER_TICK_SLICE;
pub use crate::runtime::clock::{
    idle_check_once, shutdown_background_tasks, tick_once, writer_keepalive_once,
};

/// Spawns the runtime background tasks for `state`.
#[must_use]
#[allow(clippy::needless_pass_by_value)]
pub fn spawn_background_tasks(state: AppState) -> Vec<JoinHandle<()>> {
    crate::runtime::clock::spawn_background_tasks(Arc::clone(&state.runtime))
}

/// Spawns the chunked catch-up worker for `session_id` on `state`.
#[must_use]
#[allow(clippy::needless_pass_by_value)]
pub fn spawn_catchup_task(state: AppState, session_id: String) -> JoinHandle<()> {
    crate::runtime::clock::spawn_catchup_task(Arc::clone(&state.runtime), session_id)
}

/// Spawns the chunked startup/restart recovery catch-up worker on `state`.
#[must_use]
#[allow(clippy::needless_pass_by_value)]
pub fn spawn_recovery_catchup_task(state: AppState) -> JoinHandle<()> {
    crate::runtime::clock::spawn_recovery_catchup_task(Arc::clone(&state.runtime))
}

#[cfg(test)]
mod tests;
