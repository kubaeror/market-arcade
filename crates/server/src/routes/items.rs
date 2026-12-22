//! Task 6 item routes: Container Bay preview/open, Trade-Up preview/execute,
//! sticker craft preview/apply/scrape, public pedigree and curator certification.

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use engine::items::{
    CertificationPreview, CertificationResult, ContainerOpenRequest, ContainerOpenResult,
    ContainerPreview, PedigreeView, StickerCraftPreview, StickerCraftRequest, StickerCraftResult,
    StickerScrapeRequest, StickerScrapeResult, TradeUpPreview, TradeUpRequest, TradeUpResult,
};
use serde::Deserialize;

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{broadcast_market_revision, mutation_claims, verified_owner};
use crate::state::AppState;

/// Item systems sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/containers/preview", post(containers_preview))
        .route("/containers/open", post(containers_open))
        .route("/tradeups/preview", post(tradeups_preview))
        .route("/tradeups/execute", post(tradeups_execute))
        .route(
            "/items/{instance_id}/stickers/preview",
            post(stickers_preview),
        )
        .route("/items/{instance_id}/stickers/apply", post(stickers_apply))
        .route(
            "/items/{instance_id}/stickers/scrape",
            post(stickers_scrape),
        )
        .route("/items/{instance_id}/pedigree", get(pedigree))
        .route("/certify/preview", post(certify_preview))
        .route("/certify/execute", post(certify_execute))
}

/// Request body for certification preview/execute.
#[derive(Debug, Deserialize)]
pub struct CertifyRequest {
    /// Unique instance id.
    pub instance_id: String,
}

/// `POST /api/containers/preview` — requires active session cookie.
///
/// # Errors
///
/// Returns structured auth/container errors.
pub async fn containers_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ContainerOpenRequest>,
) -> Result<Json<RevisionEnvelope<ContainerPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = world
        .preview_container_open(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

/// `POST /api/containers/open` — atomically consumes containers/keys and
/// mints locked outputs.
///
/// # Errors
///
/// Returns structured auth/quantity/key/container/persistence errors.
pub async fn containers_open(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ContainerOpenRequest>,
) -> Result<Json<RevisionEnvelope<ContainerOpenResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .open_containers(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "containers_open");
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

/// `POST /api/tradeups/preview` — requires active session cookie.
///
/// # Errors
///
/// Returns structured auth/trade-up validation errors.
pub async fn tradeups_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<TradeUpRequest>,
) -> Result<Json<RevisionEnvelope<TradeUpPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = world
        .preview_trade_up(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

/// `POST /api/tradeups/execute` — consumes inputs and mints a locked output.
///
/// # Errors
///
/// Returns structured auth/trade-up/persistence errors.
pub async fn tradeups_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<TradeUpRequest>,
) -> Result<Json<RevisionEnvelope<TradeUpResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .execute_trade_up(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "tradeup_execute");
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

/// `POST /api/items/{instanceId}/stickers/preview` — requires session cookie.
///
/// # Errors
///
/// Returns structured auth/slot/sticker/ownership/lock errors.
pub async fn stickers_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    ApiJson(request): ApiJson<StickerCraftRequest>,
) -> Result<Json<RevisionEnvelope<StickerCraftPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = world
        .preview_sticker_craft(&owner, &instance_id, &request)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

/// `POST /api/items/{instanceId}/stickers/apply` — applies stickers and
/// updates cost basis.
///
/// # Errors
///
/// Returns structured auth/slot/sticker/ownership/lock/persistence errors.
pub async fn stickers_apply(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    ApiJson(request): ApiJson<StickerCraftRequest>,
) -> Result<Json<RevisionEnvelope<StickerCraftResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .apply_sticker_craft(&owner, &instance_id, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "stickers_apply");
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

/// `POST /api/items/{instanceId}/stickers/scrape` — destroys one applied
/// sticker from its slot without refund or stack return.
///
/// # Errors
///
/// Returns structured auth/slot/ownership/lock/escrow/collateral/persistence
/// errors.
pub async fn stickers_scrape(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    ApiJson(request): ApiJson<StickerScrapeRequest>,
) -> Result<Json<RevisionEnvelope<StickerScrapeResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .scrape_sticker(&owner, &instance_id, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "stickers_scrape");
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

/// `GET /api/items/{instanceId}/pedigree` — public pedigree view.
///
/// # Errors
///
/// Returns `404 instance_not_found` for unknown instances.
pub async fn pedigree(
    State(state): State<AppState>,
    Path(instance_id): Path<String>,
) -> Result<Json<RevisionEnvelope<PedigreeView>>, ApiError> {
    // Common case: provenance is already activated (or not eligible). Serve
    // the view under a plain read lock without cloning/serializing the world.
    let read_only = {
        let world = state.world.lock().await;
        if world
            .pedigree_needs_activation(&instance_id)
            .map_err(ApiError::from)?
        {
            None
        } else {
            let view = world.pedigree_view(&instance_id).map_err(ApiError::from)?;
            Some((view, world.revision, world.world_time_ms))
        }
    };
    if let Some((view, revision, world_time_ms)) = read_only {
        return Ok(Json(RevisionEnvelope {
            revision,
            world_time_ms,
            data: view,
        }));
    }
    let ((view, changed), revision, world_time_ms) = state
        .commit_mutation_if(|world| {
            let (view, changed) = world
                .refresh_instance_pedigree(&instance_id)
                .map_err(ApiError::from)?;
            Ok(((view, changed), changed))
        })
        .await?;
    if changed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "provenance_activation");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}

/// `POST /api/certify/preview` — requires session cookie.
///
/// # Errors
///
/// Returns structured auth/instance errors.
pub async fn certify_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CertifyRequest>,
) -> Result<Json<RevisionEnvelope<CertificationPreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = world
        .preview_curator_certification(&owner, &request.instance_id)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

/// `POST /api/certify/execute` — issues a one-time curator certificate.
///
/// # Errors
///
/// Returns structured auth/contact/trust/provenance/cert/funds/persistence
/// errors.
pub async fn certify_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CertifyRequest>,
) -> Result<Json<RevisionEnvelope<CertificationResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .curator_certify(&owner, &request.instance_id, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "certify_execute");
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}
