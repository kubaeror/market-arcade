use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use domain::Wallet;
use domain::enums::LockKind;
use engine::codes::NewCode;
use serde::Deserialize;
use serde_json::json;

use super::{MAX_TEST_ITEMS, ensure_enabled, require_profile};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::{AppState, now_ms};

/// Body for `POST /api/test/funds`.
#[derive(Debug, Deserialize)]
pub struct GrantFundsRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Wallet key (`market` or `vault`).
    pub wallet: String,
    /// Amount to credit in USD cents (positive).
    pub amount_cents: i64,
}

pub(super) async fn grant_funds(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<GrantFundsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let wallet = Wallet::parse(&request.wallet).map_err(ApiError::from)?;
    let now = now_ms();
    let ((code, market_cents, vault_cents), revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            let mut serial = world.codes.len().saturating_add(1);
            let code = loop {
                let candidate = format!("TEST-{serial}");
                if !world.codes.contains_key(&candidate) {
                    break candidate;
                }
                serial = serial.saturating_add(1);
            };
            let new = NewCode {
                code: Some(code),
                wallet,
                amount_cents: request.amount_cents,
                max_redemptions: Some(1),
                per_profile_once: Some(true),
                expires_at_ms: None,
                note: Some("test helper grant".to_string()),
            };
            let created = world.create_code(&new, now).map_err(ApiError::from)?;
            world
                .redeem_code(&created.code, &request.profile_id, now)
                .map_err(ApiError::from)?;
            let profile = world.profile(&request.profile_id).ok_or_else(|| {
                ApiError::new(
                    StatusCode::NOT_FOUND,
                    "profile_not_found",
                    "Profile not found",
                )
            })?;
            Ok((
                created.code,
                profile.balances.market_cents,
                profile.balances.vault_cents,
            ))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_funds",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "profile_id": request.profile_id,
        "code": code,
        "wallet": request.wallet,
        "amount_cents": request.amount_cents,
        "market_cents": market_cents,
        "vault_cents": vault_cents,
    })))
}

/// Body for `POST /api/test/items`.
#[derive(Debug, Deserialize)]
pub struct GrantItemsRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Catalog SKU to mint.
    pub sku: String,
    /// Stack quantity or number of unique instances (default 1).
    #[serde(default)]
    pub quantity: Option<u64>,
    /// Optional total cost basis (stacks) or per-instance basis (unique).
    #[serde(default)]
    pub cost_basis_cents: Option<i64>,
    /// Optional float in micro-units for unique instances.
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Optional explicit wear code for unique instances.
    #[serde(default)]
    pub wear: Option<String>,
    /// Optional explicit edition code for unique instances.
    #[serde(default)]
    pub edition: Option<String>,
    /// When true, mint locked with a 6-hour reward lock.
    #[serde(default)]
    pub locked: Option<bool>,
}

#[allow(clippy::too_many_lines)]
pub(super) async fn grant_items(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<GrantItemsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let quantity = request.quantity.unwrap_or(1);
    if quantity == 0 || quantity > MAX_TEST_ITEMS {
        return Err(ApiError::bad_request(
            "invalid_qty",
            format!("quantity must be between 1 and {MAX_TEST_ITEMS}"),
        ));
    }
    let ((stack_ids, instance_ids), revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            let meta = world.catalog.sku(&request.sku).cloned().ok_or_else(|| {
                ApiError::new(StatusCode::NOT_FOUND, "sku_not_found", "Unknown SKU")
            })?;
            let lock = request.locked.unwrap_or(false).then(|| {
                (
                    world
                        .world_time_ms
                        .saturating_add(i64::try_from(world.rules.reward_lock_ms).unwrap_or(0)),
                    LockKind::Reward,
                )
            });
            let mut stack_ids = Vec::new();
            let mut instance_ids = Vec::new();
            if meta.stackable {
                let total_basis = match request.cost_basis_cents {
                    Some(value) if value >= 0 => value,
                    Some(_) => {
                        return Err(ApiError::bad_request(
                            "invalid_amount",
                            "cost_basis_cents must not be negative",
                        ));
                    }
                    None => meta
                        .seed_price_cents
                        .saturating_mul(i64::try_from(quantity).unwrap_or(i64::MAX)),
                };
                let stack_id = world
                    .mint_stack(
                        &request.profile_id,
                        &request.sku,
                        quantity,
                        total_basis,
                        "test_helper",
                        lock.map(|(unlock, _)| unlock),
                        lock.map(|(_, kind)| kind),
                    )
                    .map_err(ApiError::from)?;
                stack_ids.push(stack_id);
            } else {
                let min = meta.min_float_micro.unwrap_or(0);
                let max = meta.max_float_micro.unwrap_or(1_000_000);
                let default_float = min.saturating_add(max.saturating_sub(min) / 2);
                let float = request
                    .float_micro
                    .unwrap_or(default_float)
                    .clamp(min.max(0), max.clamp(0, 1_000_000));
                let basis = match request.cost_basis_cents {
                    Some(value) if value >= 0 => value,
                    Some(_) => {
                        return Err(ApiError::bad_request(
                            "invalid_amount",
                            "cost_basis_cents must not be negative",
                        ));
                    }
                    None => meta.seed_price_cents.max(0),
                };
                for _ in 0..quantity {
                    let instance_id = world
                        .mint_instance(
                            &request.profile_id,
                            &request.sku,
                            float,
                            request.wear.clone().or_else(|| meta.wear.clone()),
                            request.edition.clone().or_else(|| meta.edition.clone()),
                            basis,
                            "test_helper",
                            lock.map(|(unlock, _)| unlock),
                            lock.map(|(_, kind)| kind),
                        )
                        .map_err(ApiError::from)?;
                    instance_ids.push(instance_id);
                }
            }
            world.revision = world.revision.saturating_add(1);
            Ok((stack_ids, instance_ids))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_items",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "profile_id": request.profile_id,
        "sku": request.sku,
        "quantity": quantity,
        "stack_ids": stack_ids,
        "instance_ids": instance_ids,
    })))
}

/// Body for `POST /api/test/armory`.
#[derive(Debug, Deserialize)]
pub struct GrantArmoryRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Credits to grant (`1..=10_000`).
    pub credits: u64,
}

pub(super) async fn grant_armory_credits_route(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<GrantArmoryRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    if request.credits == 0 || request.credits > 10_000 {
        return Err(ApiError::bad_request(
            "invalid_credits",
            "credits must be between 1 and 10000",
        ));
    }
    let now = now_ms();
    let (credits, revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            engine::progression::armory::grant_armory_credits(
                world,
                &request.profile_id,
                request.credits,
                "test_helper",
                now,
            );
            world.revision = world.revision.saturating_add(1);
            Ok(world.armory_credits_for(&request.profile_id))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_armory",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "profile_id": request.profile_id,
        "credits": credits,
    })))
}
