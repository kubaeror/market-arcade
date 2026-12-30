use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use engine::games::{GameResultSellPreview, GameResultSellRequest, GameResultSellResult};
use serde::Serialize;

use crate::dto::games::GameResultSellPreviewResponse;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{
    into_http_response, request_hash, require_idempotency_key, response_value,
};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::{AppState, now_ms};

use super::query::envelope;

#[derive(Serialize)]
struct ResultSellHash<'a> {
    items: &'a [engine::games::GameResultItemRef],
    threshold_cents: Option<i64>,
}

/// `POST /api/games/result-actions/sell-to-vault/preview` — session-scoped
/// read-only batch preview. Business-invalid items return HTTP 200 per-item
/// errors with `can_execute: false`; never mutates, caches or broadcasts.
///
/// # Errors
///
/// Returns structured auth/profile/request/games-unavailable errors.
pub async fn result_action_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<GameResultSellRequest>,
) -> Result<Json<GameResultSellPreviewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let preview: GameResultSellPreview = world
        .sell_game_results_preview(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, preview)))
}

/// `POST /api/games/result-actions/sell-to-vault` — all-or-nothing atomic
/// batch sale delegating to exact-lot VAULT buyback with a required
/// idempotency key and persisted replay cache.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/result-action errors or `503
/// games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn result_action_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<GameResultSellRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&ResultSellHash {
        items: &request.items,
        threshold_cents: request.threshold_cents,
    })?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.result_actions.sell_to_vault",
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
                    .sell_game_results_to_vault(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: GameResultSellResult, revision, world_time_ms| {
                response_value(&envelope::<GameResultSellResult>(
                    revision,
                    world_time_ms,
                    result,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_result_sell_to_vault");
    }
    Ok(into_http_response(commit))
}
