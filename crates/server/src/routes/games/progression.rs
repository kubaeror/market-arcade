use axum::Json;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use engine::games::{
    ClaimGameProgressionRequest, ClaimGameProgressionResult, GameLeaderboardPage,
    GamePreferencesPatch, GameProgressionView, GamesPreferences,
};

use crate::dto::games::{
    ClaimGameProgressionResponse, GameLeaderboardResponse, GamePreferencesResponse,
    GameProgressionResponse, parse_leaderboards_query,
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

use super::query::{envelope, leaderboards_etag, parse_query};

/// `GET /api/games/preferences` — session-scoped preferences/favorites.
///
/// # Errors
///
/// Returns structured auth/profile errors.
pub async fn preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<GamePreferencesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let prefs: GamesPreferences = world.game_preferences(&owner).map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, prefs)))
}

/// `PATCH /api/games/preferences` — bounded preferences update with a required
/// idempotency key and canonical absent-vs-null patch hashing.
///
/// # Errors
///
/// Returns structured body/auth/idempotency/preference errors.
pub async fn patch_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(patch): ApiJson<GamePreferencesPatch>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&patch)?;
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.preferences.patch",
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
                    .update_game_preferences(&owner, &patch)
                    .map_err(ApiError::from)
            },
            |prefs: GamesPreferences, revision, world_time_ms| {
                response_value(&envelope::<GamesPreferences>(
                    revision,
                    world_time_ms,
                    prefs,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_preferences_patch");
    }
    Ok(into_http_response(commit))
}

/// `GET /api/games/progression` — session-scoped read-only Arcade Pass,
/// season missions, achievements and earned titles with an effective
/// current-season view; never commits a mutation or resets stored state.
///
/// # Errors
///
/// Returns structured auth/profile errors or `503 games_unavailable` without
/// an attached games artifact.
pub async fn progression(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<GameProgressionResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let view: GameProgressionView = world.game_progression(&owner).map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, view)))
}

/// `POST /api/games/progression/claim` — session-scoped atomic cosmetic claim
/// with a required idempotency key and persisted replay cache; canonical hash
/// covers the decoded request including expected `season_index`.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/claim errors (`409
/// stale_season_claim`, `400 invalid_game_request`) or `503 games_unavailable`.
pub async fn progression_claim(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ClaimGameProgressionRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.progression.claim",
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
                    .claim_game_progression(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: ClaimGameProgressionResult, revision, world_time_ms| {
                let body: ClaimGameProgressionResponse = envelope(revision, world_time_ms, result);
                response_value(&body)
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_progression_claim");
    }
    Ok(into_http_response(commit))
}

/// `GET /api/games/leaderboards` — public derived leaderboard page with a
/// strict whitelist query (`scope` and `board` required, optional `limit`
/// `1..=20`), strong public ETag/304 revalidation and no private profile data.
///
/// # Errors
///
/// Returns `400 invalid_request` for missing/invalid/duplicate query
/// parameters or `503 games_unavailable` without an attached games artifact.
pub async fn leaderboards(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, ApiError> {
    let query = parse_leaderboards_query(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    let page: GameLeaderboardPage = world.game_leaderboards(&query).map_err(ApiError::from)?;
    let cache = CacheMeta::public(leaderboards_etag(&state, &world, &query, page.limit));
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let body: GameLeaderboardResponse = envelope(world.revision, world.world_time_ms, page);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}
