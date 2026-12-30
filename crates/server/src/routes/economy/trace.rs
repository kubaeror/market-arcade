//! `GET /api/operator/economy/trace`.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::pagination::QueryParamSource;
use crate::state::{AppState, now_ms};

#[derive(Debug, Deserialize)]
pub struct EventTraceQuery {
    #[serde(default)]
    revision: Option<String>,
    #[serde(default)]
    tick: Option<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    venue: Option<String>,
    #[serde(default)]
    profile_id: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for EventTraceQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "revision" => self.revision.as_deref(),
            "tick" => self.tick.as_deref(),
            "command" => self.command.as_deref(),
            "venue" => self.venue.as_deref(),
            "profile_id" => self.profile_id.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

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
    ApiQuery(query): ApiQuery<EventTraceQuery>,
) -> Result<Json<crate::event_trace::OperatorTraceResponse>, ApiError> {
    let world = state.world.lock().await;
    let log = state
        .event_log
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let response = crate::event_trace::build_operator_trace(&world, &log, &query, now_ms())?;
    Ok(Json(response))
}
