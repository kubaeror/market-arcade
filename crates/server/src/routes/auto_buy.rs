//! Player Auto-Buy / Sniper rules HTTP routes: list, create, patch, toggle and
//! delete. Rules are profile-scoped and require an active session cookie.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, patch, post};
use engine::auto_buy::{AutoBuyRuleRequest, AutoBuyRuleUpdate};
use serde::Deserialize;

use crate::dto::auto_buy::AutoBuyRulesResponse;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::AppState;

/// Optional desired state body for `POST /api/me/auto-buy-rules/{id}/toggle`.
#[derive(Debug, Default, Deserialize)]
pub struct AutoBuyToggleRequest {
    /// Explicit desired enabled state; omitted toggles.
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// Auto-buy rule sub-router (paths relative to `/api`).
pub fn router() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/me/auto-buy-rules", get(list_rules).post(create_rule))
        .route(
            "/me/auto-buy-rules/{id}",
            patch(update_rule).delete(delete_rule),
        )
        .route("/me/auto-buy-rules/{id}/toggle", post(toggle_rule))
}

fn list_response(
    items: Vec<engine::auto_buy::AutoBuyRuleView>,
    rule: Option<engine::auto_buy::AutoBuyRuleView>,
    removed: Option<bool>,
    revision: u64,
    world_time_ms: i64,
) -> AutoBuyRulesResponse {
    AutoBuyRulesResponse {
        revision,
        world_time_ms,
        total: items.len(),
        items,
        rule,
        removed,
    }
}

/// `GET /api/me/auto-buy-rules` — list the active profile's rules.
///
/// # Errors
///
/// Returns structured auth errors.
pub async fn list_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<AutoBuyRulesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world.auto_buy_rules(&owner).map_err(ApiError::from)?;
    Ok(Json(list_response(
        items,
        None,
        None,
        world.revision,
        world.world_time_ms,
    )))
}

/// `POST /api/me/auto-buy-rules` — create a rule (supports idempotency keys).
///
/// # Errors
///
/// Returns structured auth/validation/limit/persistence errors.
pub async fn create_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<AutoBuyRuleRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let hash = request_hash(&request)?;
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "auto_buy.rule.create",
            key.as_deref(),
            hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                let rule = world
                    .create_auto_buy_rule(&owner, &request)
                    .map_err(ApiError::from)?;
                let items = world.auto_buy_rules(&owner).map_err(ApiError::from)?;
                Ok((rule, items))
            },
            |(rule, items), revision, world_time_ms| {
                response_value(&list_response(
                    items,
                    Some(rule),
                    None,
                    revision,
                    world_time_ms,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "auto_buy_rule_created");
    }
    Ok(into_http_response(commit))
}

/// `PATCH /api/me/auto-buy-rules/{id}` — partial update.
///
/// # Errors
///
/// Returns structured auth/not-found/validation/persistence errors.
pub async fn update_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(rule_id): Path<String>,
    ApiJson(update): ApiJson<AutoBuyRuleUpdate>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let hash = request_hash(&(rule_id.as_str(), &update))?;
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "auto_buy.rule.update",
            key.as_deref(),
            hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                let rule = world
                    .update_auto_buy_rule(&owner, &rule_id, &update)
                    .map_err(ApiError::from)?;
                let items = world.auto_buy_rules(&owner).map_err(ApiError::from)?;
                Ok((rule, items))
            },
            |(rule, items), revision, world_time_ms| {
                response_value(&list_response(
                    items,
                    Some(rule),
                    None,
                    revision,
                    world_time_ms,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "auto_buy_rule_updated");
    }
    Ok(into_http_response(commit))
}

/// `POST /api/me/auto-buy-rules/{id}/toggle` — pause/resume a rule.
///
/// # Errors
///
/// Returns structured auth/not-found/validation/persistence errors.
pub async fn toggle_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(rule_id): Path<String>,
    ApiJson(request): ApiJson<AutoBuyToggleRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let hash = request_hash(&(rule_id.clone(), request.enabled))?;
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "auto_buy.rule.toggle",
            key.as_deref(),
            hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                let rule = world
                    .toggle_auto_buy_rule(&owner, &rule_id, request.enabled)
                    .map_err(ApiError::from)?;
                let items = world.auto_buy_rules(&owner).map_err(ApiError::from)?;
                Ok((rule, items))
            },
            |(rule, items), revision, world_time_ms| {
                response_value(&list_response(
                    items,
                    Some(rule),
                    None,
                    revision,
                    world_time_ms,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "auto_buy_rule_toggled");
    }
    Ok(into_http_response(commit))
}

/// `DELETE /api/me/auto-buy-rules/{id}` — delete a rule.
///
/// # Errors
///
/// Returns structured auth/not-found/persistence errors.
pub async fn delete_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(rule_id): Path<String>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let hash = request_hash(&rule_id)?;
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "auto_buy.rule.delete",
            key.as_deref(),
            hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                let rule = world
                    .delete_auto_buy_rule(&owner, &rule_id)
                    .map_err(ApiError::from)?;
                let items = world.auto_buy_rules(&owner).map_err(ApiError::from)?;
                Ok((rule, items))
            },
            |(rule, items), revision, world_time_ms| {
                response_value(&list_response(
                    items,
                    Some(rule),
                    Some(true),
                    revision,
                    world_time_ms,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "auto_buy_rule_deleted");
    }
    Ok(into_http_response(commit))
}
