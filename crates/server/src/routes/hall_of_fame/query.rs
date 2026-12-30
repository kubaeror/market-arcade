use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::optional_viewer;
use crate::routes::pagination::QueryParamSource;
use crate::state::AppState;

use super::actors::parse_limit;
use super::assemble::assemble_response;
use super::snapshots::collect_snapshot;

#[derive(Debug, Deserialize)]
pub struct HallOfFameQuery {
    #[serde(default)]
    limit: Option<String>,
}

impl QueryParamSource for HallOfFameQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            _ => None,
        }
    }
}

/// `GET /api/hall-of-fame` — public Hall of Fame / Float Museum read model
/// with optional active-session viewer standing.
///
/// Query `limit` is an integer from `1` to `25` (default `10`). Responses are
/// cacheable with a strong conditional `ETag`; optional-session responses use
/// `private, no-cache` and `Vary: Cookie`, anonymous responses are public.
///
/// # Errors
///
/// Returns `400 invalid_request` for a malformed or out-of-range `limit`.
pub async fn get_hall_of_fame(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<HallOfFameQuery>,
) -> Result<Response, ApiError> {
    let limit = parse_limit(&query)?;
    let index = state.catalog_lookup();
    let (cache, snapshot) = {
        let world = state.world.lock().await;
        let viewer = optional_viewer(&state, &headers, &world);
        let etag = EtagBuilder::new("hall_of_fame")
            .field("catalog_version", state.catalog.catalog_version.as_str())
            .field("content_version", state.content.content_version.as_str())
            .field("world_revision", world.revision.to_string())
            .field("world_time_ms", world.world_time_ms.to_string())
            .field("limit", limit.to_string())
            .opt_field("viewer", viewer.clone())
            .finish();
        let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
        if let Some(response) = not_modified(&headers, &cache) {
            return Ok(response);
        }
        state.record_read_model_build();
        let snapshot = collect_snapshot(index, &world, limit, viewer.as_deref());
        (cache, snapshot)
    };
    let model = assemble_response(index, snapshot);
    Ok(with_cache_headers(Json(model).into_response(), &cache))
}
