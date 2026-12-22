//! Locker CRUD, moves and auto-file rule HTTP handlers.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use engine::inventory::{AutoFileRuleInput, AutoFileRuleUpdate, MoveInventoryRequest};
use serde::Deserialize;

use super::{locker_dto, locker_dtos};
use crate::dto::inventory::{
    ApplyRulesResponse, LockerDeleteResponse, LockerMutationResponse, MoveInventoryResponse,
    RulesResponse,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::AppState;

/// Request body for `POST /api/inventory/lockers`.
#[derive(Debug, Deserialize)]
pub struct LockerCreateRequest {
    /// Display name.
    pub name: String,
    /// Icon key.
    pub icon: String,
    /// `#rrggbb` color.
    pub color: String,
}

/// Request body for `PATCH /api/inventory/lockers/{id}`.
#[derive(Debug, Deserialize)]
pub struct LockerUpdateRequest {
    /// New display name.
    #[serde(default)]
    pub name: Option<String>,
    /// New icon key.
    #[serde(default)]
    pub icon: Option<String>,
    /// New `#rrggbb` color.
    #[serde(default)]
    pub color: Option<String>,
}

/// `POST /api/inventory/lockers` — create a locker.
///
/// # Errors
///
/// Returns structured auth/validation/limit/persistence errors.
pub async fn create_locker(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LockerCreateRequest>,
) -> Result<Json<LockerMutationResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (locker, rules, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let locker = world
                .create_locker(&owner, &request.name, &request.icon, &request.color)
                .map_err(ApiError::from)?;
            let rules = world
                .profile(&owner)
                .map(|profile| profile.auto_file_rules.clone())
                .unwrap_or_default();
            Ok((locker, rules))
        })
        .await
        .map(|((locker, rules), revision, world_time_ms)| {
            (locker, rules, revision, world_time_ms)
        })?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_locker");
    Ok(Json(LockerMutationResponse {
        revision,
        world_time_ms,
        locker: locker_dto(&locker),
        lockers: locker_dtos(&world, &claims.profile_id),
        auto_file_rules: rules,
    }))
}

/// `PATCH /api/inventory/lockers/{id}` — rename/recolor a locker.
///
/// # Errors
///
/// Returns structured auth/not-found/validation/persistence errors.
pub async fn update_locker(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(locker_id): Path<String>,
    ApiJson(request): ApiJson<LockerUpdateRequest>,
) -> Result<Json<LockerMutationResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (locker, rules, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let locker = world
                .update_locker(
                    &owner,
                    &locker_id,
                    request.name.as_deref(),
                    request.icon.as_deref(),
                    request.color.as_deref(),
                )
                .map_err(ApiError::from)?;
            let rules = world
                .profile(&owner)
                .map(|profile| profile.auto_file_rules.clone())
                .unwrap_or_default();
            Ok((locker, rules))
        })
        .await
        .map(|((locker, rules), revision, world_time_ms)| {
            (locker, rules, revision, world_time_ms)
        })?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_locker");
    Ok(Json(LockerMutationResponse {
        revision,
        world_time_ms,
        locker: locker_dto(&locker),
        lockers: locker_dtos(&world, &claims.profile_id),
        auto_file_rules: rules,
    }))
}

/// `DELETE /api/inventory/lockers/{id}` — delete a non-Main locker and move
/// contents to Main Shelf.
///
/// # Errors
///
/// Returns structured auth/not-found/validation/persistence errors.
pub async fn delete_locker(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(locker_id): Path<String>,
) -> Result<Json<LockerDeleteResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (result, rules, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .delete_locker(&owner, &locker_id)
                .map_err(ApiError::from)?;
            let rules = world
                .profile(&owner)
                .map(|profile| profile.auto_file_rules.clone())
                .unwrap_or_default();
            Ok((result, rules))
        })
        .await
        .map(|((result, rules), revision, world_time_ms)| {
            (result, rules, revision, world_time_ms)
        })?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_locker_delete");
    Ok(Json(LockerDeleteResponse {
        revision,
        world_time_ms,
        result,
        lockers: locker_dtos(&world, &claims.profile_id),
        auto_file_rules: rules,
    }))
}

/// `POST /api/inventory/move` — move instances and whole/partial stacks to a
/// locker without changing ownership, locks or valuation.
///
/// # Errors
///
/// Returns structured auth/locker/quantity/instance/persistence errors.
pub async fn move_inventory(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<MoveInventoryRequest>,
) -> Result<Json<MoveInventoryResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .move_inventory(&owner, &request)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_move");
    Ok(Json(MoveInventoryResponse {
        revision,
        world_time_ms,
        result,
    }))
}

/// `GET /api/inventory/rules` — ordered auto-file rules.
///
/// # Errors
///
/// Returns structured auth errors.
pub async fn list_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<RulesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let rules = world
        .profile(&owner)
        .map(|profile| profile.auto_file_rules.clone())
        .unwrap_or_default();
    Ok(Json(RulesResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        total: rules.len(),
        rules,
        rule: None,
    }))
}

/// `POST /api/inventory/rules` — create an auto-file rule.
///
/// # Errors
///
/// Returns structured auth/validation/limit/persistence errors.
pub async fn create_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<AutoFileRuleInput>,
) -> Result<Json<RulesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (rule, rules, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let rule = world
                .create_auto_file_rule(&owner, &input)
                .map_err(ApiError::from)?;
            let rules = world
                .profile(&owner)
                .map(|profile| profile.auto_file_rules.clone())
                .unwrap_or_default();
            Ok((rule, rules))
        })
        .await
        .map(|((rule, rules), revision, world_time_ms)| (rule, rules, revision, world_time_ms))?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_rule");
    Ok(Json(RulesResponse {
        revision,
        world_time_ms,
        total: rules.len(),
        rules,
        rule: Some(rule),
    }))
}

/// `PUT /api/inventory/rules/{id}` — update a rule in place.
///
/// # Errors
///
/// Returns structured auth/not-found/validation/persistence errors.
pub async fn update_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(rule_id): Path<String>,
    ApiJson(update): ApiJson<AutoFileRuleUpdate>,
) -> Result<Json<RulesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (rule, rules, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let rule = world
                .update_auto_file_rule(&owner, &rule_id, &update)
                .map_err(ApiError::from)?;
            let rules = world
                .profile(&owner)
                .map(|profile| profile.auto_file_rules.clone())
                .unwrap_or_default();
            Ok((rule, rules))
        })
        .await
        .map(|((rule, rules), revision, world_time_ms)| (rule, rules, revision, world_time_ms))?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_rule");
    Ok(Json(RulesResponse {
        revision,
        world_time_ms,
        total: rules.len(),
        rules,
        rule: Some(rule),
    }))
}

/// `DELETE /api/inventory/rules/{id}` — delete a rule.
///
/// # Errors
///
/// Returns structured auth/not-found/persistence errors.
pub async fn delete_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(rule_id): Path<String>,
) -> Result<Json<RulesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (rule, rules, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let rule = world
                .delete_auto_file_rule(&owner, &rule_id)
                .map_err(ApiError::from)?;
            let rules = world
                .profile(&owner)
                .map(|profile| profile.auto_file_rules.clone())
                .unwrap_or_default();
            Ok((rule, rules))
        })
        .await
        .map(|((rule, rules), revision, world_time_ms)| (rule, rules, revision, world_time_ms))?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_rule_delete");
    Ok(Json(RulesResponse {
        revision,
        world_time_ms,
        total: rules.len(),
        rules,
        rule: Some(rule),
    }))
}

/// Request body for `POST /api/inventory/rules/reorder`.
#[derive(Debug, Deserialize)]
pub struct RuleReorderRequest {
    /// Every existing rule id in the new priority order.
    pub rule_ids: Vec<String>,
}

/// `POST /api/inventory/rules/reorder` — reorder auto-file rules.
///
/// # Errors
///
/// Returns structured auth/validation/persistence errors.
pub async fn reorder_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<RuleReorderRequest>,
) -> Result<Json<RulesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (rules, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let rules = world
                .reorder_auto_file_rules(&owner, &request.rule_ids)
                .map_err(ApiError::from)?;
            Ok(rules)
        })
        .await?;
    let world = state.world.lock().await;
    broadcast_market_revision(&state, &world, "inventory_rule_reorder");
    Ok(Json(RulesResponse {
        revision,
        world_time_ms,
        total: rules.len(),
        rules,
        rule: None,
    }))
}

/// Request body for `POST /api/inventory/rules/apply`.
#[derive(Debug, Deserialize)]
pub struct ApplyRulesRequest {
    /// When true, return a dry-run preview without mutating state.
    #[serde(default)]
    pub dry_run: bool,
}

/// `POST /api/inventory/rules/apply` — dry-run preview or execute rules now.
///
/// # Errors
///
/// Returns structured auth/persistence errors.
pub async fn apply_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ApplyRulesRequest>,
) -> Result<Json<ApplyRulesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    if request.dry_run {
        // Preview is read-only: never clone/persist or flush volatile clock
        // changes into the snapshot.
        let world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        if world.profile(&owner).is_none() {
            return Err(engine::WorldError::ProfileNotFound.into());
        }
        let moves = world.preview_apply_auto_file_rules(&owner);
        let moved_instances = moves.iter().filter(|m| m.kind == "instance").count();
        let moved_stacks = moves.iter().filter(|m| m.kind == "stack").count();
        return Ok(Json(ApplyRulesResponse {
            revision: world.revision,
            world_time_ms: world.world_time_ms,
            dry_run: true,
            moves,
            moved_instances,
            moved_stacks,
        }));
    }
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .apply_auto_file_rules(&owner, false)
                .map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "inventory_rule_apply");
    }
    Ok(Json(ApplyRulesResponse {
        revision,
        world_time_ms,
        dry_run: result.dry_run,
        moves: result.moves,
        moved_instances: result.moved_instances,
        moved_stacks: result.moved_stacks,
    }))
}
