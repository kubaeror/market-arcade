//! Ladder and basket routes (preview, create, cancel, execute).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use engine::market::requests::{BasketRequest, LadderRequest};

use crate::dto::market::{
    BasketExecuteResponse, BasketPreviewResponse, CancelLadderResponse, LadderPreviewResponse,
    PlaceLadderResponse,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{broadcast_market_revision, mutation_claims, verified_owner};
use crate::state::{AppState, now_ms};

/// `POST /api/market/ladders/preview` — requires active session cookie.
///
/// # Errors
///
/// Returns structured auth/ladder/validation/items errors.
pub async fn preview_ladder(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LadderRequest>,
) -> Result<Json<LadderPreviewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_owner(&mut world, &claims)?;
    let preview = world
        .preview_ladder(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(LadderPreviewResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        preview,
    }))
}

/// `POST /api/market/ladders` — create a ladder of 2–10 child limit orders.
///
/// # Errors
///
/// Returns structured auth/ladder/funds/items/order-limit/persistence errors.
pub async fn create_ladder(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LadderRequest>,
) -> Result<Json<PlaceLadderResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (outcome, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let outcome = world
            .create_ladder(&owner, &request, now)
            .map_err(ApiError::from)?;
        (outcome, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_ladder");
    }
    Ok(Json(PlaceLadderResponse {
        revision,
        world_time_ms,
        outcome,
    }))
}

/// `DELETE /api/market/ladders/{id}` — cancel all open children of a ladder.
///
/// # Errors
///
/// Returns structured auth/not-found/persistence errors.
pub async fn cancel_ladder(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(ladder_id): Path<String>,
) -> Result<Json<CancelLadderResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (outcome, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let outcome = world
            .cancel_ladder(&owner, &ladder_id, now)
            .map_err(ApiError::from)?;
        (outcome, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_ladder_cancel");
    }
    Ok(Json(CancelLadderResponse {
        revision,
        world_time_ms,
        outcome,
    }))
}

/// `POST /api/market/baskets/preview` — preview ordered legs sequentially on a
/// clone (no mutation/persistence).
///
/// # Errors
///
/// Returns structured auth or basket shape errors.
pub async fn preview_basket(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<BasketRequest>,
) -> Result<Json<BasketPreviewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let mut world = state.world.lock().await;
    let owner = verified_owner(&mut world, &claims)?;
    let preview = world
        .preview_basket(&owner, &request, now)
        .map_err(ApiError::from)?;
    Ok(Json(BasketPreviewResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        preview,
    }))
}

/// `POST /api/market/baskets/execute` — execute legs sequentially (not atomic
/// across SKUs); returns per-leg results and final revision.
///
/// # Errors
///
/// Returns structured auth or basket shape errors; leg failures are reported
/// in the response `legs` array.
pub async fn execute_basket(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<BasketRequest>,
) -> Result<Json<BasketExecuteResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .execute_basket(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_basket");
    }
    Ok(Json(BasketExecuteResponse {
        revision,
        world_time_ms,
        result,
    }))
}
