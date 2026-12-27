//! Task 10 Credit / Inventory Lombard routes: summary, limit, loan, rates,
//! collateral, preview, borrow, repay, collateral add/remove and history.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use engine::credit::{
    CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest, InterbankDrawRequest,
    InterbankLoan, InterbankOffer, InterbankOfferRequest, InterbankRepayRequest, InterbankState,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::credit::{
    InterbankLoanResponse, InterbankLoanView, InterbankOfferResponse, InterbankOfferView,
    InterbankView, InterbankViewResponse,
};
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
        .route("/credit/interbank", get(get_interbank))
        .route("/credit/interbank/offer", post(open_interbank_offer))
        .route(
            "/credit/interbank/offer/cancel",
            post(cancel_interbank_offer),
        )
        .route("/credit/interbank/draw", post(draw_interbank_loan))
        .route("/credit/interbank/repay", post(repay_interbank_loan))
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
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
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
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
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
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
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
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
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
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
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
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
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
                .preview_credit_collateral_add_at(
                    &owner,
                    &CreditCollateralRequest {
                        instance_ids: request.instance_ids,
                        stacks: request.stacks,
                    },
                    now,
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
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .borrow_credit(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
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
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .repay_credit(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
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
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .add_credit_collateral(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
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
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .remove_credit_collateral(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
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

fn interbank_offer_view(
    world: &engine::world::World,
    offer: &InterbankOffer,
) -> InterbankOfferView {
    InterbankOfferView {
        id: offer.id.clone(),
        lender_label: engine::economy::public_actor_label(world, &offer.lender_actor),
        original_amount_cents: offer.original_amount_cents,
        remaining_cents: offer.remaining_cents,
        daily_rate_bps: offer.daily_rate_bps,
        tenor_days: offer.tenor_days,
        max_ltv_bps: offer.max_ltv_bps,
        created_at_ms: offer.created_at_ms,
        active: offer.active,
    }
}

fn interbank_loan_view(world: &engine::world::World, loan: &InterbankLoan) -> InterbankLoanView {
    let (collateral_value_cents, _) = world.interbank_loan_collateral_value(loan);
    InterbankLoanView {
        id: loan.id.clone(),
        lender_label: engine::economy::public_actor_label(world, &loan.lender_actor),
        borrower_label: engine::economy::public_actor_label(world, &loan.borrower_actor),
        principal_cents: loan.principal_cents,
        accrued_interest_cents: loan.accrued_interest_cents,
        debt_cents: loan.debt_cents(),
        daily_rate_bps: loan.daily_rate_bps,
        opened_at_ms: loan.opened_at_ms,
        due_at_ms: loan.due_at_ms,
        status: loan.status.clone(),
        collateral_instance_count: loan.collateral_instances.len(),
        collateral_stack_count: loan.collateral_stacks.len(),
        collateral_value_cents,
        written_off_cents: loan.written_off_cents,
        closed_at_ms: loan.closed_at_ms,
    }
}

/// Builds a session-scoped interbank view (public labels only; loans filtered
/// to the requesting actor as lender or borrower).
fn interbank_view_for(world: &engine::world::World, viewer: &str) -> InterbankView {
    let cfg = &world.rules.credit.interbank;
    let state: &InterbankState = &world.credit.interbank;
    let mut offers: Vec<InterbankOfferView> = state
        .offers
        .values()
        .filter(|offer| offer.active && offer.remaining_cents > 0)
        .map(|offer| interbank_offer_view(world, offer))
        .collect();
    offers.sort_by(|a, b| a.id.cmp(&b.id));
    let mut loans: Vec<InterbankLoanView> = state
        .loans
        .values()
        .filter(|loan| loan.lender_actor == viewer || loan.borrower_actor == viewer)
        .map(|loan| interbank_loan_view(world, loan))
        .collect();
    loans.sort_by(|a, b| a.id.cmp(&b.id));
    InterbankView {
        enabled: cfg.enabled,
        agent_hooks_enabled: cfg.agent_hooks_enabled,
        require_collateral: cfg.require_collateral,
        min_daily_rate_bps: i64::try_from(cfg.min_daily_rate_bps).unwrap_or(10),
        max_daily_rate_bps: i64::try_from(cfg.max_daily_rate_bps).unwrap_or(1_000),
        max_risk_premium_bps: i64::try_from(cfg.max_risk_premium_bps).unwrap_or(300),
        max_ltv_bps: i64::try_from(cfg.max_ltv_bps).unwrap_or(6_000),
        liquidation_ltv_bps: i64::try_from(cfg.liquidation_ltv_bps).unwrap_or(8_000),
        max_tenor_days: cfg.max_tenor_days,
        min_principal_cents: cfg.min_principal_cents,
        max_principal_cents: cfg.max_principal_cents,
        house_fee_bps: i64::try_from(cfg.house_fee_bps).unwrap_or(0),
        offers,
        loans,
        total_principal_lent_cents: state.total_principal_lent_cents,
        total_interest_paid_cents: state.total_interest_paid_cents,
        total_house_fees_cents: state.total_house_fees_cents,
        total_repayments_cents: state.total_repayments_cents,
        total_defaults: state.total_defaults,
        total_liquidations: state.total_liquidations,
        total_bad_debt_cents: state.total_bad_debt_cents,
    }
}

async fn get_interbank(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<InterbankViewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    Ok(Json(InterbankViewResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        interbank: interbank_view_for(&world, &owner),
    }))
}

async fn open_interbank_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<InterbankOfferRequest>,
) -> Result<Json<InterbankOfferResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (offer, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let offer = world
                .open_interbank_offer(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(offer)
        })
        .await?;
    broadcast_revision(&state, "credit_interbank_offer").await;
    let world = state.world.lock().await;
    let view = interbank_offer_view(&world, &offer);
    drop(world);
    Ok(Json(InterbankOfferResponse {
        revision,
        world_time_ms,
        offer: view,
        cancelled_offer_id: None,
    }))
}

async fn cancel_interbank_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<serde_json::Value>,
) -> Result<Json<InterbankOfferResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let offer_id = request
        .get("offer_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("invalid_request", "offer_id is required"))?
        .to_string();
    let now = now_ms();
    let (cancelled, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .cancel_interbank_offer(&owner, &offer_id, now)
                .map_err(ApiError::from)?;
            let offer = world
                .credit
                .interbank
                .offers
                .get(&offer_id)
                .cloned()
                .ok_or_else(ApiError::not_found)?;
            Ok(offer)
        })
        .await?;
    broadcast_revision(&state, "credit_interbank_offer_cancel").await;
    let world = state.world.lock().await;
    let view = interbank_offer_view(&world, &cancelled);
    drop(world);
    Ok(Json(InterbankOfferResponse {
        revision,
        world_time_ms,
        offer: view,
        cancelled_offer_id: Some(offer_id),
    }))
}

async fn draw_interbank_loan(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<InterbankDrawRequest>,
) -> Result<Json<InterbankLoanResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (loan, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let loan = world
                .draw_interbank_loan(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(loan)
        })
        .await?;
    broadcast_revision(&state, "credit_interbank_draw").await;
    let world = state.world.lock().await;
    let view = interbank_loan_view(&world, &loan);
    drop(world);
    Ok(Json(InterbankLoanResponse {
        revision,
        world_time_ms,
        loan: view,
    }))
}

async fn repay_interbank_loan(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<InterbankRepayRequest>,
) -> Result<Json<InterbankLoanResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (loan, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let loan = world
                .repay_interbank_loan(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(loan)
        })
        .await?;
    broadcast_revision(&state, "credit_interbank_repay").await;
    let world = state.world.lock().await;
    let view = interbank_loan_view(&world, &loan);
    drop(world);
    Ok(Json(InterbankLoanResponse {
        revision,
        world_time_ms,
        loan: view,
    }))
}
