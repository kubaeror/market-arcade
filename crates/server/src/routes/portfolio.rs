//! Portfolio read routes: bounded net-worth history.

use std::collections::BTreeMap;

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::routing::get;

use crate::dto::PortfolioHistoryResponse;
use crate::error::ApiError;
use crate::routes::market::query_u64;
use crate::session::{require_claims, verify_session};
use crate::state::AppState;

/// Portfolio sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/portfolio/history", get(history))
}

async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<PortfolioHistoryResponse>, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let limit =
        usize::try_from(query_u64(&query, "limit")?.unwrap_or(90).clamp(1, 90)).unwrap_or(90);
    let world = state.world.lock().await;
    let profile = verify_session(&world, &claims)?;
    let items = world
        .portfolio_history(&profile.id, limit)
        .map_err(ApiError::from)?;
    let realized_profit_cents = world.profile_realized_pnl_cents(&profile.id);
    let inventory_cost_basis_cents = world.profile_inventory_cost_basis(&profile.id);
    let live_inventory_fvm_cents = world.live_inventory_fvm_cents(&profile.id);
    let unrealized_pnl_cents = live_inventory_fvm_cents.saturating_sub(inventory_cost_basis_cents);
    let financials = world.profile_financials(&profile.id).unwrap_or_default();
    Ok(Json(PortfolioHistoryResponse {
        profile_id: profile.id.clone(),
        count: items.len(),
        items,
        limit,
        realized_profit_cents,
        inventory_cost_basis_cents,
        inventory_value_cents: live_inventory_fvm_cents,
        unrealized_pnl_cents,
        financials,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}
