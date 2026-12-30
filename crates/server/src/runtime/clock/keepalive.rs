//! Writer advisory-lock keepalive probe.

use tracing::warn;

use crate::runtime::state::RuntimeState;

/// One writer-lock keepalive probe: pings the held advisory-lock connection
/// and warns once on the healthy -> lost transition. Losing the lock is sticky
/// (the guard never flips back to healthy; restart is required).
pub async fn writer_keepalive_once(state: &RuntimeState) {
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
