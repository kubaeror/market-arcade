//! Config-gated RFQ/dark-pool and deterministic SOR preview routes (T39).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;

use engine::market::rfq::{RfqQuoteInput, RfqRequestInput};
use engine::market::sor::SorRequest;

use crate::dto::market::{
    MarketRfqAcceptResponse, MarketRfqQuoteResponse, MarketRfqRequestResponse,
    MarketRfqViewResponse, MarketSorPreviewResponse,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
    verified_read_owner,
};
use crate::state::{AppState, now_ms};

/// `GET /api/market/rfq` — viewer-scoped RFQ requests, dark quotes (only for
/// requester/provider) and receipts. Session cookie required.
///
/// # Errors
///
/// Returns structured auth or `409 rfq_disabled` errors.
pub async fn rfq_view(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MarketRfqViewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (view, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let viewer = verified_read_owner(&world, &claims)?;
        let view = world.rfq_view(&viewer, now).map_err(ApiError::from)?;
        (view, world.revision, world.world_time_ms)
    };
    Ok(Json(MarketRfqViewResponse {
        view,
        revision,
        world_time_ms,
    }))
}

/// `POST /api/market/rfq/requests` — create an RFQ request (idempotent per
/// request `client_request_id` and optional `Idempotency-Key`).
///
/// # Errors
///
/// Returns structured auth/disabled/validation/caps errors.
pub async fn create_rfq_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<RfqRequestInput>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = crate::idempotency::idempotency_key(&headers)?;
    let request_hash = crate::idempotency::request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "market.rfq.request.create",
            key.as_deref(),
            request_hash,
            axum::http::StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .create_rfq_request(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |view, revision, world_time_ms| {
                crate::idempotency::response_value(&MarketRfqRequestResponse {
                    revision,
                    world_time_ms,
                    request: view,
                })
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_rfq_request");
    }
    Ok(crate::idempotency::into_http_response(commit))
}

/// `POST /api/market/rfq/requests/{id}/cancel` — requester cancels an open
/// request and all open quotes beneath it.
///
/// # Errors
///
/// Returns structured auth/disabled/not-found/not-open errors.
pub async fn cancel_rfq_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(request_id): Path<String>,
) -> Result<Json<MarketRfqRequestResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .cancel_rfq_request(&owner, &request_id, now)
                .map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_rfq_request_cancel");
    }
    Ok(Json(MarketRfqRequestResponse {
        revision,
        world_time_ms,
        request: view,
    }))
}

/// `POST /api/market/rfq/requests/{id}/quotes` — provider submits a dark quote
/// with provider-side escrow.
///
/// # Errors
///
/// Returns structured auth/disabled/validation/caps/escrow errors.
pub async fn submit_rfq_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(request_id): Path<String>,
    ApiJson(request): ApiJson<RfqQuoteInput>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = crate::idempotency::idempotency_key(&headers)?;
    let request_hash = crate::idempotency::request_hash(&(request_id.as_str(), &request))?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "market.rfq.quote.create",
            key.as_deref(),
            request_hash,
            axum::http::StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .submit_rfq_quote(&owner, &request_id, &request, now)
                    .map_err(ApiError::from)
            },
            |view, revision, world_time_ms| {
                crate::idempotency::response_value(&MarketRfqQuoteResponse {
                    revision,
                    world_time_ms,
                    quote: view,
                })
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_rfq_quote");
    }
    Ok(crate::idempotency::into_http_response(commit))
}

/// `POST /api/market/rfq/quotes/{id}/cancel` — provider cancels a dark quote
/// and releases its escrow.
///
/// # Errors
///
/// Returns structured auth/disabled/not-found/not-open errors.
pub async fn cancel_rfq_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(quote_id): Path<String>,
) -> Result<Json<MarketRfqQuoteResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .cancel_rfq_quote(&owner, &quote_id, now)
                .map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_rfq_quote_cancel");
    }
    Ok(Json(MarketRfqQuoteResponse {
        revision,
        world_time_ms,
        quote: view,
    }))
}

/// `POST /api/market/rfq/quotes/{id}/accept` — requester accepts a dark quote
/// and settles atomically.
///
/// # Errors
///
/// Returns structured auth/disabled/not-found/not-open/escrow errors.
pub async fn accept_rfq_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(quote_id): Path<String>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = crate::idempotency::idempotency_key(&headers)?;
    let request_hash = crate::idempotency::request_hash(&("rfq_accept", quote_id.as_str()))?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "market.rfq.quote.accept",
            key.as_deref(),
            request_hash,
            axum::http::StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .accept_rfq_quote(&owner, &quote_id, now)
                    .map_err(ApiError::from)
            },
            |outcome, revision, world_time_ms| {
                crate::idempotency::response_value(&MarketRfqAcceptResponse {
                    revision,
                    world_time_ms,
                    trade: outcome.trade,
                    fill: outcome.fill,
                })
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_rfq_execute");
    }
    Ok(crate::idempotency::into_http_response(commit))
}

/// `POST /api/market/sor/preview` — deterministic fee-net smart-order-routing
/// preview across executable book levels (read-only; optional session cookie
/// supplies the acting owner for self-trade exclusion).
///
/// # Errors
///
/// Returns structured validation errors.
pub async fn sor_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SorRequest>,
) -> Result<Json<MarketSorPreviewResponse>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let preview = world
        .sor_preview(viewer.as_deref(), &request)
        .map_err(ApiError::from)?;
    Ok(Json(MarketSorPreviewResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        preview,
    }))
}
