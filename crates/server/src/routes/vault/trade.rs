//! VAULT730 cart checkout and buyback mutation/preview routes.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use engine::vault::{BuybackRequest, CheckoutRequest};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{broadcast_market_revision, mutation_claims, verified_owner};
use crate::state::AppState;

/// `POST /api/vault/checkout/preview` — requires active session cookie;
/// computes current prices/stock/promos and structured changed lines.
///
/// # Errors
///
/// Returns structured auth/validation errors.
pub async fn checkout_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CheckoutRequest>,
) -> Result<Json<RevisionEnvelope<engine::vault::CheckoutPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_owner(&mut world, &claims)?;
    let preview = world
        .preview_checkout(&owner, &request)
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
    ApiJson(request): ApiJson<CheckoutRequest>,
) -> Result<Json<RevisionEnvelope<engine::vault::CheckoutResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .execute_checkout(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "vault_checkout");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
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
    ApiJson(request): ApiJson<BuybackRequest>,
) -> Result<Json<RevisionEnvelope<engine::vault::BuybackPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_owner(&mut world, &claims)?;
    let preview = world
        .preview_buyback(&owner, &request)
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
    ApiJson(request): ApiJson<BuybackRequest>,
) -> Result<Json<RevisionEnvelope<engine::vault::BuybackResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .execute_buyback(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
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
