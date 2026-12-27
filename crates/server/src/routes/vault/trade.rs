//! VAULT730 cart checkout and buyback mutation/preview routes.

use crate::dto::vault::{BuybackRequestDto, CheckoutRequestDto, RevisionEnvelope};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::routes::market::{broadcast_market_revision, mutation_claims, verified_owner};
use crate::state::AppState;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;

/// `POST /api/vault/checkout/preview` — requires active session cookie;
/// computes current prices/stock/promos and structured changed lines.
///
/// # Errors
///
/// Returns structured auth/validation errors.
pub async fn checkout_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(payload): ApiJson<CheckoutRequestDto>,
) -> Result<Json<RevisionEnvelope<engine::vault::CheckoutPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let (request, selection) = payload.into_parts();
    let preview = world
        .preview_checkout_with_selection(&owner, &request, &selection)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

/// `POST /api/vault/checkout` — atomic all-or-nothing purchase; rejects with
/// `409 vault_checkout_conflict` (changed lines + new total) unless
/// `accept_changed: true`.
///
/// # Errors
///
/// Returns structured conflict/stock/funds/auth/persistence errors.
pub async fn checkout_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(payload): ApiJson<CheckoutRequestDto>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&payload)?;
    let (request, selection) = payload.into_parts();
    let now = crate::state::now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "vault.checkout",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .execute_checkout_with_selection(&owner, &request, &selection, now)
                    .map_err(ApiError::from)
            },
            |result, revision, world_time_ms| {
                response_value(&RevisionEnvelope {
                    revision,
                    world_time_ms,
                    data: result,
                })
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "vault_checkout");
    }
    Ok(into_http_response(commit))
}

/// `POST /api/vault/buyback/preview` — requires active session cookie.
///
/// # Errors
///
/// Returns typed `vault_intake_full`, `vault_quota_exceeded`,
/// `vault_reserve_low`, `vault_buyback_suspended`, lock/ownership errors.
pub async fn buyback_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(payload): ApiJson<BuybackRequestDto>,
) -> Result<Json<RevisionEnvelope<engine::vault::BuybackPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let (request, selection) = payload.into_parts();
    let preview = world
        .preview_buyback_with_selection(&owner, &request, &selection)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

/// `POST /api/vault/buyback` — atomic sell to VAULT730.
///
/// # Errors
///
/// Returns structured availability/quota/reserve/auth/persistence errors.
pub async fn buyback_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(payload): ApiJson<BuybackRequestDto>,
) -> Result<Json<RevisionEnvelope<engine::vault::BuybackResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (request, selection) = payload.into_parts();
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .execute_buyback_with_selection(&owner, &request, &selection, now)
                .map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "vault_buyback");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}
