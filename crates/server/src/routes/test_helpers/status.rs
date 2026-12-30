use axum::Json;
use axum::extract::State;
use serde_json::json;

use super::ensure_enabled;
use crate::error::ApiError;
use crate::state::AppState;

pub(super) async fn test_status(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let world = state.world.lock().await;
    Ok(Json(json!({
        "enabled": true,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "ticks_processed": world.ticks_processed,
        "profile_count": world.profiles.len(),
        "active_profile_id": world.active_session.as_ref().map(|s| s.profile_id.clone()),
        "active_event_kinds": world.active_event_kinds(),
    })))
}
