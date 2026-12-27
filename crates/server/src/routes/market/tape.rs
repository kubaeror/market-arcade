//! Public Global Tape route and shared tape filter parser.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use domain::enums::Venue;
use engine::tape::{TAPE_ROLLUP_BUCKET_MS, TapeFilter};

use crate::dto::market::TapeResponse;
use crate::error::ApiError;
use crate::routes::market::{query_bool, query_i64, query_u64};
use crate::routes::pagination::{MAX_CURSOR_BYTES, parse_cursor, parse_limit};
use crate::state::AppState;

fn decode_tape_cursor(raw: &str) -> Result<u64, ApiError> {
    let digits = raw
        .strip_prefix("b:")
        .or_else(|| raw.strip_prefix("id:"))
        .unwrap_or(raw);
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ApiError::bad_request("invalid_request", "invalid cursor"));
    }
    digits
        .parse::<u64>()
        .map_err(|_| ApiError::bad_request("invalid_request", "invalid cursor"))
}

fn parse_rollup_bucket_ms(query: &BTreeMap<String, String>) -> Result<Option<i64>, ApiError> {
    let Some(raw) = query.get("rollup_ms").map(|value| value.trim()) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    let value = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("invalid_request", "invalid `rollup_ms`"))?;
    let max = TAPE_ROLLUP_BUCKET_MS.saturating_mul(24 * 7);
    if value < TAPE_ROLLUP_BUCKET_MS || value > max || value % TAPE_ROLLUP_BUCKET_MS != 0 {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!(
                "rollup_ms must be a multiple of {TAPE_ROLLUP_BUCKET_MS} within {TAPE_ROLLUP_BUCKET_MS}..={max}"
            ),
        ));
    }
    Ok(Some(value))
}

/// Parses public tape filters/pagination/rollup parameters.
///
/// # Errors
///
/// Returns structured validation errors for bad venue/time/limit/cursor values.
pub(crate) fn parse_tape_query(
    query: &BTreeMap<String, String>,
    forced_sku: Option<String>,
) -> Result<(TapeFilter, Option<i64>), ApiError> {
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
    let limit = parse_limit(query, "limit", 50, 200)?;
    let legacy_before_id = query_u64(query, "before_id")?;
    let cursor_before_id = parse_cursor(query, "cursor", MAX_CURSOR_BYTES)?
        .map(|raw| decode_tape_cursor(&raw))
        .transpose()?;
    if let (Some(legacy), Some(cursor)) = (legacy_before_id, cursor_before_id)
        && legacy != cursor
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`before_id` and `cursor` disagree",
        ));
    }
    let before_id = cursor_before_id.or(legacy_before_id);
    let rollup_bucket_ms = parse_rollup_bucket_ms(query)?;
    Ok((
        TapeFilter {
            sku,
            venue,
            actor_id,
            big_only,
            from_ms,
            to_ms,
            before_id,
            limit,
        },
        rollup_bucket_ms,
    ))
}

/// `GET /api/tape` — public Global Tape with filters, cursor pagination and
/// optional exact rollup buckets (`rollup_ms`). No auth required.
///
/// # Errors
///
/// Returns structured query validation errors.
pub async fn tape(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<TapeResponse>, ApiError> {
    let (filter, rollup_bucket_ms) = parse_tape_query(&query, None)?;
    let world = state.world.lock().await;
    let page = world.tape_query(&filter);
    let mut response = TapeResponse::from(page);
    response.limit = filter.limit;
    response.revision = world.revision;
    response.world_time_ms = world.world_time_ms;
    if let Some(bucket_ms) = rollup_bucket_ms {
        response.rollups =
            world.tape_rollups(bucket_ms, filter.from_ms, filter.to_ms, filter.limit);
        response.rollup_bucket_ms = Some(bucket_ms);
    }
    Ok(Json(response))
}
