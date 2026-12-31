use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use engine::games::{
    UpgradePreviewResult, UpgradeRequest, UpgradeResult, UpgraderTargetPage, UpgraderTargetRequest,
};

use crate::dto::games::{UpgradePreviewResponse, UpgraderTargetResponse};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{
    into_http_response, request_hash, require_idempotency_key, response_value,
};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
    verified_read_owner,
};
use crate::state::{AppState, now_ms};

use super::query::envelope;

/// `POST /api/games/upgrader/targets` — public/optional-session read-only
/// Upgrader target search with presets, filters and profile favorites.
/// POST responses are not cached.
///
/// # Errors
///
/// Returns `401 unauthorized` for anonymous `favorites_only`, `400
/// invalid_game_request` for invalid bounds/cursors/categories/presets,
/// `422 invalid_request` for unknown fields/shapes and `503
/// games_unavailable` without an artifact.
pub async fn upgrader_targets(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<UpgraderTargetRequest>,
) -> Result<Json<UpgraderTargetResponse>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    if request.favorites_only == Some(true) && viewer.is_none() {
        return Err(ApiError::unauthorized(
            "favorites_only requires an active profile session",
        ));
    }
    let page: UpgraderTargetPage = world
        .upgrader_targets(viewer.as_deref(), &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, page)))
}

/// `POST /api/games/upgrader/preview` — session-scoped read-only Upgrader
/// preview. Business-invalid requests return HTTP 200 with `valid: false` and
/// structured errors; never mutates, caches or consumes the serial/RNG.
///
/// # Errors
///
/// Returns structured auth/profile/request errors or `503 games_unavailable`.
pub async fn upgrader_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<UpgradeRequest>,
) -> Result<Json<UpgradePreviewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let preview: UpgradePreviewResult = world
        .preview_upgrade(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, preview)))
}

/// `POST /api/games/upgrader/execute` — session-scoped atomic single/ladder
/// Upgrader execution with a required idempotency key and persisted replay
/// cache; validation failures are structured and never cached.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/upgrade errors or `503
/// games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn upgrader_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<UpgradeRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.upgrader.execute",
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
                    .execute_upgrade(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: UpgradeResult, revision, world_time_ms| {
                response_value(&envelope::<UpgradeResult>(revision, world_time_ms, result))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_upgrader_execute");
    }
    Ok(into_http_response(commit))
}
