use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use engine::games::{BattleQuote, BattleRequest, BattleResult};

use crate::dto::games::BattleQuoteResponse;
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

/// `POST /api/games/battles/quote` — session-scoped read-only Case Battle
/// quote. Business-invalid requests return HTTP 200 with `valid: false` and
/// structured errors; never mutates, caches, consumes serial/RNG, broadcasts
/// or embeds favorite flags.
///
/// # Errors
///
/// Returns structured auth/profile errors or `503 games_unavailable`.
pub async fn battle_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<BattleRequest>,
) -> Result<Json<BattleQuoteResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let quote: BattleQuote = world
        .battle_quote(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, quote)))
}

/// `POST /api/games/battles` — session-scoped atomic Case Battle execution
/// with a required idempotency key and persisted replay cache; validation
/// failures are structured and never cached.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/battle errors or `503
/// games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn battle_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<BattleRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.battles.execute",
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
                    .execute_case_battle(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: BattleResult, revision, world_time_ms| {
                response_value(&envelope::<BattleResult>(revision, world_time_ms, result))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_battle_execute");
    }
    Ok(into_http_response(commit))
}
