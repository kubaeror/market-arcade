//! Public boom hub API (`GET /api/booms`) backing the `/sticker-boom` page.

use std::collections::BTreeMap;

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use engine::world_events::BoomsOverview;
use serde::Serialize;

use crate::error::ApiError;
use crate::routes::market::query_u64;
use crate::state::{AppState, now_ms};

/// Response wrapper adding revision to the engine overview.
#[derive(Debug, Clone, Serialize)]
pub struct BoomsResponse {
    /// Engine overview payload (flattened).
    #[serde(flatten)]
    pub overview: BoomsOverview,
    /// World revision.
    pub revision: u64,
}

pub fn router() -> Router<AppState> {
    Router::new().route("/booms", axum::routing::get(booms))
}

/// `GET /api/booms` — active/upcoming booms, past boom history and real top
/// gainers scoped to active booms plus stickers. Evaluated at effective
/// projected world time without mutating state.
///
/// # Errors
///
/// Returns `400 invalid_request` for a non-integer `limit`.
pub async fn booms(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<BoomsResponse>, ApiError> {
    let limit =
        usize::try_from(query_u64(&query, "limit")?.unwrap_or(12).clamp(1, 20)).unwrap_or(12);
    let world = state.world.lock().await;
    let effective_now = world.projected_world_time_ms(now_ms());
    let overview = world.booms_overview_at(effective_now, limit);
    Ok(Json(BoomsResponse {
        overview,
        revision: world.revision,
    }))
}
