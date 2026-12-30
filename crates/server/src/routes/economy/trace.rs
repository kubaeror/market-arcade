//! `GET /api/operator/economy/trace`.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};

use crate::error::ApiError;
use crate::state::{AppState, now_ms};

/// `GET /api/operator/economy/trace` — bounded read-only event/command trace
/// with account delta names, catalog names and formatted USD values. Supports
/// `revision`/`tick` reconstruction, `command`/`venue`/`profile_id` filters and
/// cursor pagination. No secrets, cookies, raw deltas or session material are
/// returned.
///
/// # Errors
///
/// Returns validation, unavailable revision/tick or invalid event log errors.
pub async fn event_trace(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<crate::event_trace::OperatorTraceResponse>, ApiError> {
    let world = state.world.lock().await;
    let log = state
        .event_log
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let response = crate::event_trace::build_operator_trace(&world, &log, &query, now_ms())?;
    Ok(Json(response))
}
