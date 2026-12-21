//! `GET /api/health`.

use axum::Json;
use axum::extract::State;

use crate::dto::{DatabaseStatus, HealthResponse};
use crate::state::AppState;

/// Process liveness plus database reachability.
pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let database = match &state.db {
        Some(pool) if persistence::db::is_healthy(pool).await => DatabaseStatus::Ok,
        _ => DatabaseStatus::Unavailable,
    };
    Json(HealthResponse {
        status: "ok",
        version: state.version,
        database,
        catalog_version: state.catalog.catalog_version.clone(),
        content_version: state.content.content_version.clone(),
        catalog_counts: state.catalog.counts(),
        content_counts: state.content.counts,
    })
}
