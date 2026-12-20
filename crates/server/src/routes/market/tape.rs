//! Public Global Tape route and shared tape filter parser.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use domain::enums::Venue;
use engine::tape::TapeFilter;

use crate::dto::market::TapeResponse;
use crate::error::ApiError;
use crate::routes::market::{query_bool, query_i64, query_u64};
use crate::state::AppState;

/// Parses public tape filters/pagination from query parameters.
///
/// # Errors
///
/// Returns structured validation errors for bad venue/time/limit values.
pub(crate) fn parse_tape_filter(
    query: &BTreeMap<String, String>,
    forced_sku: Option<String>,
) -> Result<TapeFilter, ApiError> {
    let sku = forced_sku.or_else(|| {
        query
            .get("sku")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    });
    let venue = match query.get("venue").map(|value| value.trim()) {
        None | Some("") => None,
        Some(raw) => Some(raw.parse::<Venue>().map_err(|_| {
            ApiError::bad_request("invalid_venue", format!("unknown venue `{raw}`"))
        })?),
    };
    let actor_id = query
        .get("actor")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let big_only = query_bool(query, "big_only")? || query_bool(query, "big")?;
    let from_ms = query_i64(query, "from_ms")?;
    let to_ms = query_i64(query, "to_ms")?;
    if let (Some(from), Some(to)) = (from_ms, to_ms)
        && from > to
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`from_ms` must be less than or equal to `to_ms`",
        ));
    }
    let limit =
        usize::try_from(query_u64(query, "limit")?.unwrap_or(50).clamp(1, 200)).unwrap_or(50);
    let before_id = query_u64(query, "before_id")?;
    Ok(TapeFilter {
        sku,
        venue,
        actor_id,
        big_only,
        from_ms,
        to_ms,
        before_id,
        limit,
    })
}

/// `GET /api/tape` — public Global Tape with filters and cursor pagination.
/// No auth required.
///
/// # Errors
///
/// Returns structured query validation errors.
pub async fn tape(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<TapeResponse>, ApiError> {
    let filter = parse_tape_filter(&query, None)?;
    let world = state.world.lock().await;
    let page = world.tape_query(&filter);
    let mut response = TapeResponse::from(page);
    response.revision = world.revision;
    response.world_time_ms = world.world_time_ms;
    Ok(Json(response))
}
