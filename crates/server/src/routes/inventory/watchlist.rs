//! Watchlist HTTP handlers (profile watchlist state; alerts are Task 11).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::Deserialize;

use crate::dto::inventory::WatchlistResponse;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::AppState;

/// Request body for watchlist toggle/set.
#[derive(Debug, Deserialize)]
pub struct WatchlistToggleRequest {
    /// SKU id.
    pub sku: String,
    /// Explicit desired state; omitted toggles.
    #[serde(default)]
    pub watched: Option<bool>,
}

async fn watchlist_list(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Json<WatchlistResponse>, ApiError> {
    let claims = mutation_claims(state, headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world.profile_watchlist(&owner).map_err(ApiError::from)?;
    Ok(Json(WatchlistResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        total: items.len(),
        items,
        toggle: None,
    }))
}

async fn watchlist_toggle(
    state: &AppState,
    headers: &HeaderMap,
    request: &WatchlistToggleRequest,
) -> Result<Json<WatchlistResponse>, ApiError> {
    let claims = mutation_claims(state, headers)?;
    let (toggle, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let toggle = world
            .set_profile_watchlist(&owner, &request.sku, request.watched)
            .map_err(ApiError::from)?;
        (toggle, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    let world = state.world.lock().await;
    broadcast_market_revision(state, &world, "watchlist");
    Ok(Json(WatchlistResponse {
        revision,
        world_time_ms,
        total: toggle.items.len(),
        items: toggle.items.clone(),
        toggle: Some(toggle),
    }))
}

/// `GET /api/watchlist` — requires active session cookie.
///
/// # Errors
///
/// Returns structured auth errors.
pub async fn get_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<WatchlistResponse>, ApiError> {
    watchlist_list(&state, &headers).await
}

/// `POST /api/watchlist` — toggle or set a SKU on the watchlist.
///
/// # Errors
///
/// Returns structured auth/SKU/persistence errors.
pub async fn toggle_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<WatchlistToggleRequest>,
) -> Result<Json<WatchlistResponse>, ApiError> {
    watchlist_toggle(&state, &headers, &request).await
}

/// `POST /api/inventory/watchlist` — alias of `POST /api/watchlist`.
///
/// # Errors
///
/// Returns structured auth/SKU/persistence errors.
pub async fn toggle_inventory_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<WatchlistToggleRequest>,
) -> Result<Json<WatchlistResponse>, ApiError> {
    watchlist_toggle(&state, &headers, &request).await
}

/// `DELETE /api/watchlist/{sku}` — removes a SKU from the watchlist.
///
/// # Errors
///
/// Returns structured auth/SKU/persistence errors.
pub async fn remove_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sku): Path<String>,
) -> Result<Json<WatchlistResponse>, ApiError> {
    watchlist_toggle(
        &state,
        &headers,
        &WatchlistToggleRequest {
            sku,
            watched: Some(false),
        },
    )
    .await
}
