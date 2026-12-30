use axum::Json;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use engine::WorldError;
use engine::games::{
    GameFeedPage, GameHistoryPage, GameStatsView, OpenGameCasesRequest, OpenGameCasesResult,
};
use serde::Serialize;

use crate::dto::games::{
    GameCaseDetailResponse, GameFeedResponse, GameHistoryResponse, GameOverviewResponse,
    GameStatsResponse, OpenCaseBody, parse_case_query, parse_feed_limit, parse_history_query,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::http_cache::{CacheMeta, not_modified, with_cache_headers};
use crate::idempotency::{
    into_http_response, request_hash, require_idempotency_key, response_value,
};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::{AppState, now_ms};

use super::query::{
    case_detail_etag, envelope, feed_etag, overview_etag, parse_query, validate_season_in_world,
};

#[derive(Serialize)]
struct OpenCaseHash {
    case_id: String,
    qty: Option<u32>,
}

/// `GET /api/games/overview` and alias `GET /api/games/cases` — public case
/// catalog with strict filters/sort, availability, Case of the Day and live
/// EV/RTP, plus strong ETag/304 caching.
///
/// # Errors
///
/// Returns `400 invalid_request` for unknown/invalid/duplicate query
/// parameters and fail-closed pricing errors.
#[allow(clippy::too_many_lines)]
pub async fn overview(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, ApiError> {
    let query = parse_case_query(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    validate_season_in_world(&world, &query)?;
    let overview: engine::games::GameCasesOverview =
        world.games_overview(&query).map_err(ApiError::from)?;
    let etag = overview_etag(&state, &world, &query);
    let cache = CacheMeta::public(etag);
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let body: GameOverviewResponse = envelope(world.revision, world.world_time_ms, overview);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}

/// `GET /api/games/cases/{case_id}` — public full case detail with explicit
/// drop table and strong ETag/304 caching.
///
/// # Errors
///
/// Returns `503 games_unavailable` without an artifact, `404
/// game_case_not_found` for unknown ids and fail-closed pricing errors.
pub async fn case_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(case_id): Path<String>,
) -> Result<Response, ApiError> {
    let world = state.world.lock().await;
    if !world.games_catalog.is_available() {
        return Err(ApiError::from(WorldError::GamesUnavailable));
    }
    if world.games_catalog.case(&case_id).is_none() {
        return Err(ApiError::from(WorldError::GameCaseNotFound(case_id)));
    }
    let detail = world.game_case_detail(&case_id).map_err(ApiError::from)?;
    let etag = case_detail_etag(&state, &world, &case_id);
    let cache = CacheMeta::public(etag);
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let body: GameCaseDetailResponse = envelope(world.revision, world.world_time_ms, detail);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}

/// `POST /api/games/cases/{case_id}/open` — atomic single/bulk case open with
/// a required idempotency key and persisted replay cache.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/funds/case-availability errors or
/// `503 games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn open_case(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(case_id): Path<String>,
    ApiJson(body): ApiJson<OpenCaseBody>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&OpenCaseHash {
        case_id: case_id.clone(),
        qty: body.qty,
    })?;
    let request = OpenGameCasesRequest { qty: body.qty };
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.cases.open",
            Some(&key),
            hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .open_game_cases(&owner, &case_id, &request, now)
                    .map_err(ApiError::from)
            },
            |outcome: OpenGameCasesResult, revision, world_time_ms| {
                response_value(&envelope::<OpenGameCasesResult>(
                    revision,
                    world_time_ms,
                    outcome,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_case_open");
    }
    Ok(into_http_response(commit))
}

/// `GET /api/games/history` — session-scoped bounded history page readable
/// even without a games artifact.
///
/// # Errors
///
/// Returns structured auth/query/profile errors.
pub async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Json<GameHistoryResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let query = parse_history_query(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let page: GameHistoryPage = world
        .game_history(&owner, query.cursor.as_deref(), query.limit)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, page)))
}

/// `GET /api/games/stats` — session-scoped lifetime and current-season stats.
///
/// # Errors
///
/// Returns structured auth/profile errors.
pub async fn stats(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<GameStatsResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let view: GameStatsView = world.game_stats(&owner).map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, view)))
}

/// `GET /api/games/feed` — public bounded live-drop feed with strong ETag/304
/// caching.
///
/// # Errors
///
/// Returns `400 invalid_request` for invalid/duplicate query parameters.
pub async fn feed(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, ApiError> {
    let limit = parse_feed_limit(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    let cache = CacheMeta::public(feed_etag(&state, &world, limit));
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let page: GameFeedPage = world.game_feed(Some(limit)).map_err(ApiError::from)?;
    let body: GameFeedResponse = envelope(world.revision, world.world_time_ms, page);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}
