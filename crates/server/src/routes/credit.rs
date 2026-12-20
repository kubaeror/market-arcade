//! Task 10 Credit / Inventory Lombard routes: summary, limit, loan, rates,
//! collateral, preview, borrow, repay, collateral add/remove and history.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
    verified_read_owner,
};
use crate::state::{AppState, now_ms};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/credit", get(get_summary))
        .route("/credit/limit", get(get_limit))
        .route("/credit/loan", get(get_loan))
        .route("/credit/rates", get(get_rates))
        .route("/credit/collateral", get(get_collateral))
        .route("/credit/preview", post(preview))
        .route("/credit/borrow", post(borrow))
        .route("/credit/repay", post(repay))
        .route("/credit/collateral/add", post(collateral_add))
        .route("/credit/collateral/remove", post(collateral_remove))
        .route("/credit/history", get(get_history))
}

#[derive(Debug, Deserialize)]
struct CreditActionRequest {
    /// `borrow`, `repay`, `collateral_add` or `collateral_remove`.
    action: String,
    #[serde(default)]
    principal_cents: Option<i64>,
    #[serde(default)]
    amount_cents: Option<i64>,
    #[serde(default)]
    instance_ids: Vec<String>,
    #[serde(default)]
    stacks: Vec<engine::venues::StackLine>,
}

async fn get_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    if !world
        .active_session
        .as_ref()
        .is_some_and(|session| session.catching_up)
    {
        world.credit_sync_actor(&owner, now_ms());
    }
    let summary = world.credit_summary(&owner);
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "summary": summary,
    })))
}

async fn get_limit(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    if !world
        .active_session
        .as_ref()
        .is_some_and(|session| session.catching_up)
    {
        world.credit_sync_actor(&owner, now_ms());
    }
    let summary = world.credit_summary(&owner);
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "credit_limit_cents": summary.credit_limit_cents,
        "available_credit_cents": summary.available_credit_cents,
        "collateral_value_cents": summary.collateral_value_cents,
        "collateral_market_value_cents": summary.collateral_market_value_cents,
        "ltv_bps": summary.ltv_bps,
        "max_ltv_bps": summary.rates.effective_max_ltv_bps,
        "house_credit_budget_cents": summary.rates.house_credit_budget_cents,
        "house_outstanding_cents": summary.rates.house_outstanding_cents,
        "house_available_cents": summary.rates.house_available_cents,
        "utilization_bps": summary.rates.utilization_bps,
    })))
}

async fn get_loan(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    if !world
        .active_session
        .as_ref()
        .is_some_and(|session| session.catching_up)
    {
        world.credit_sync_actor(&owner, now_ms());
    }
    let summary = world.credit_summary(&owner);
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "loan": summary.loan,
        "ltv_bps": summary.ltv_bps,
        "debt_cents": summary.loan.as_ref().map_or(0, |loan| loan.debt_cents),
    })))
}

async fn get_rates(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<RevisionEnvelope<engine::credit::CreditRatesView>> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let rates = world.credit_rates_view(viewer.as_deref().unwrap_or(""));
    Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: rates,
    })
}

async fn get_collateral(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    if !world
        .active_session
        .as_ref()
        .is_some_and(|session| session.catching_up)
    {
        world.credit_sync_actor(&owner, now_ms());
    }
    let summary = world.credit_summary(&owner);
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "collateral": summary.collateral,
        "collateral_value_cents": summary.collateral_value_cents,
        "collateral_market_value_cents": summary.collateral_market_value_cents,
        "ltv_bps": summary.ltv_bps,
    })))
}

async fn get_history(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    if !world
        .active_session
        .as_ref()
        .is_some_and(|session| session.catching_up)
    {
        world.credit_sync_actor(&owner, now_ms());
    }
    let items = world.credit_history(&owner);
    let total = items.len();
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "items": items,
        "total": total,
    })))
}

async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreditActionRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let mut world = state.world.lock().await;
    let owner = verified_owner(&mut world, &claims)?;
    world.credit_sync_actor(&owner, now);
    let action = request.action.trim().to_ascii_lowercase();
    let payload = match action.as_str() {
        "borrow" => json!(
            world
                .preview_credit_borrow(
                    &owner,
                    &CreditBorrowRequest {
                        principal_cents: request.principal_cents.unwrap_or(0),
                        instance_ids: request.instance_ids,
                        stacks: request.stacks,
                    }
                )
                .map_err(ApiError::from)?
        ),
        "repay" => json!(
            world
                .preview_credit_repay_with_now(
                    &owner,
                    &CreditRepayRequest {
                        amount_cents: request.amount_cents,
                    },
                    now,
                )
                .map_err(ApiError::from)?
        ),
        "collateral_add" | "add_collateral" => json!(
            world
                .preview_credit_collateral_add(
                    &owner,
                    &CreditCollateralRequest {
                        instance_ids: request.instance_ids,
                        stacks: request.stacks,
                    }
                )
                .map_err(ApiError::from)?
        ),
        "collateral_remove" | "remove_collateral" => json!(
            world
                .preview_credit_collateral_remove_at(
                    &owner,
                    &CreditCollateralRequest {
                        instance_ids: request.instance_ids,
                        stacks: request.stacks,
                    },
                    now,
                )
                .map_err(ApiError::from)?
        ),
        _ => {
            return Err(ApiError::bad_request(
                "invalid_request",
                "action must be borrow, repay, collateral_add or collateral_remove",
            ));
        }
    };
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "action": action,
        "preview": payload,
    })))
}

async fn borrow(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreditBorrowRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .borrow_credit(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    broadcast_revision(&state, "credit_borrow").await;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "borrowed": result,
    })))
}

async fn repay(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreditRepayRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .repay_credit(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    broadcast_revision(&state, "credit_repay").await;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "repaid": result,
    })))
}

async fn collateral_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreditCollateralRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .add_credit_collateral(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    broadcast_revision(&state, "credit_collateral_add").await;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "collateral": result,
    })))
}

async fn collateral_remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreditCollateralRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .remove_credit_collateral(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    broadcast_revision(&state, "credit_collateral_remove").await;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "collateral": result,
    })))
}

async fn broadcast_revision(state: &AppState, reason: &str) {
    let world = state.world.lock().await;
    broadcast_market_revision(state, &world, reason);
}
