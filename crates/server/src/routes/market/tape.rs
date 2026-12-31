//! Public Global Tape route and shared tape filter parser.

use axum::Json;
use axum::extract::State;
use domain::enums::Venue;
use engine::tape::{TAPE_ROLLUP_BUCKET_MS, TapeFilter};
use serde::Deserialize;

use crate::dto::market::TapeResponse;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{query_bool, query_i64, query_u64};
use crate::routes::pagination::{MAX_CURSOR_BYTES, QueryParamSource, parse_cursor, parse_limit};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct TapeQuery {
    #[serde(default)]
    pub actor: Option<String>,
    #[serde(default)]
    pub before_id: Option<String>,
    #[serde(default)]
    pub big: Option<String>,
    #[serde(default)]
    pub big_only: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub from_ms: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub rollup_ms: Option<String>,
    #[serde(default)]
    pub sku: Option<String>,
    #[serde(default)]
    pub to_ms: Option<String>,
    #[serde(default)]
    pub venue: Option<String>,
}

impl QueryParamSource for TapeQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "actor" => self.actor.as_deref(),
            "before_id" => self.before_id.as_deref(),
            "big" => self.big.as_deref(),
            "big_only" => self.big_only.as_deref(),
            "cursor" => self.cursor.as_deref(),
            "from_ms" => self.from_ms.as_deref(),
            "limit" => self.limit.as_deref(),
            "rollup_ms" => self.rollup_ms.as_deref(),
            "sku" => self.sku.as_deref(),
            "to_ms" => self.to_ms.as_deref(),
            "venue" => self.venue.as_deref(),
            _ => None,
        }
    }
}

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

fn parse_rollup_bucket_ms(query: &TapeQuery) -> Result<Option<i64>, ApiError> {
    let Some(raw) = query.rollup_ms.as_deref().map(str::trim) else {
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
    query: &TapeQuery,
    forced_sku: Option<String>,
) -> Result<(TapeFilter, Option<i64>), ApiError> {
    let sku = forced_sku.or_else(|| {
        query
            .sku
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    });
    let venue = match query.venue.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(raw.parse::<Venue>().map_err(|_| {
            ApiError::bad_request("invalid_venue", format!("unknown venue `{raw}`"))
        })?),
    };
    let actor_id = query
        .actor
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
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
    ApiQuery(query): ApiQuery<TapeQuery>,
) -> Result<Json<TapeResponse>, ApiError> {
    let (filter, rollup_bucket_ms) = parse_tape_query(&query, None)?;
    let world = state.world.lock().await;
    let page = world.tape_query(&filter);
    let mut response = TapeResponse::from(page);
    response.limit = filter.limit;
    response.revision = world.revision;
    response.world_time_ms = world.world_time_ms;
    if let Some(bucket_ms) = rollup_bucket_ms {
        response.rollups = world.tape_rollups_for_filter(&filter, bucket_ms, filter.limit);
        response.rollup_bucket_ms = Some(bucket_ms);
    }
    Ok(Json(response))
}
