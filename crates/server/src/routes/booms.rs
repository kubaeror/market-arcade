//! Public boom hub API (`GET /api/booms`) backing the `/sticker-boom` page.

use axum::Json;
use axum::Router;
use axum::extract::State;
use engine::world_events::BoomsOverview;
use serde::{Deserialize, Serialize};

use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::query_u64;
use crate::routes::pagination::QueryParamSource;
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

#[derive(Debug, Deserialize)]
pub struct BoomsQuery {
    #[serde(default)]
    limit: Option<String>,
}

impl QueryParamSource for BoomsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            _ => None,
        }
    }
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
    ApiQuery(query): ApiQuery<BoomsQuery>,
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
