//! Public VAULT730 promotions, hero campaign and deals reads evaluated at
//! the effective (idle-projected) world time without mutating state.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use serde::Deserialize;

use crate::dto::vault::{VaultCampaignsResponse, VaultDealsResponse, VaultPromosResponse};
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{optional_viewer, query_bool, query_u64};
use crate::routes::pagination::QueryParamSource;
use crate::state::{AppState, now_ms};

#[derive(Debug, Deserialize)]
pub struct VaultPromosQuery {
    #[serde(default)]
    include_history: Option<String>,
}

impl QueryParamSource for VaultPromosQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "include_history" => self.include_history.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct VaultCampaignsQuery {
    #[serde(default)]
    include_ended: Option<String>,
}

impl QueryParamSource for VaultCampaignsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "include_ended" => self.include_ended.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct VaultDealsQuery {
    #[serde(default)]
    limit: Option<String>,
}

impl QueryParamSource for VaultDealsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            _ => None,
        }
    }
}

/// `GET /api/vault/promos` — active promos (or bounded history with
/// `include_history=true`), evaluated at effective projected world time.
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed query flags.
pub async fn promos(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<VaultPromosQuery>,
) -> Result<Json<VaultPromosResponse>, ApiError> {
    let include_history = query_bool(&query, "include_history")?;
    let world = state.world.lock().await;
    let effective_now = world.projected_world_time_ms(now_ms());
    let views = if include_history {
        world.vault_all_promo_views_at(effective_now)
    } else {
        world.vault_active_promo_views_at(effective_now)
    };
    Ok(Json(VaultPromosResponse {
        total: views.len(),
        items: views,
        revision: world.revision,
        world_time_ms: effective_now,
    }))
}

/// `GET /api/vault/campaigns` — public active + upcoming hero campaigns with
/// real featured stock/promos, plus active boom state at effective time.
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed query flags or pricing errors.
#[allow(clippy::too_many_lines)]
pub async fn campaigns(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<VaultCampaignsQuery>,
) -> Result<Json<VaultCampaignsResponse>, ApiError> {
    let include_ended = query_bool(&query, "include_ended")?;
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let effective_now = world.projected_world_time_ms(now_ms());
    let active = world
        .vault_active_campaign_views_at(viewer.as_deref(), effective_now)
        .map_err(ApiError::from)?;
    let upcoming = world
        .vault_upcoming_campaign_views_at(viewer.as_deref(), effective_now)
        .map_err(ApiError::from)?;
    let items = world
        .vault_campaign_views_at(include_ended, viewer.as_deref(), effective_now)
        .map_err(ApiError::from)?;
    Ok(Json(VaultCampaignsResponse {
        active,
        upcoming,
        total: items.len(),
        items,
        active_boom_kinds: world.active_boom_kinds_at(effective_now),
        active_booms: world.active_boom_views_at(effective_now),
        revision: world.revision,
        world_time_ms: effective_now,
    }))
}

/// `GET /api/vault/deals` — CS.MONEY-style public deals rows/sections with
/// real discounted stock only, evaluated at effective projected world time.
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed query params or pricing errors.
pub async fn deals(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<VaultDealsQuery>,
) -> Result<Json<VaultDealsResponse>, ApiError> {
    let limit = usize::try_from(query_u64(&query, "limit")?.unwrap_or(8).clamp(1, 20)).unwrap_or(8);
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let effective_now = world.projected_world_time_ms(now_ms());
    let sections = world
        .vault_deal_sections_at(viewer.as_deref(), limit, effective_now)
        .map_err(ApiError::from)?;
    let total = sections.len();
    Ok(Json(VaultDealsResponse {
        sections,
        total,
        revision: world.revision,
        world_time_ms: effective_now,
    }))
}
