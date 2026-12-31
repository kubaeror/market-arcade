//! Portfolio read routes: bounded net-worth history.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::get;
use serde::Deserialize;

use crate::dto::PortfolioHistoryResponse;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::pagination::{
    MAX_CURSOR_BYTES, QueryParamSource, decode_offset_cursor, encode_offset_cursor, parse_cursor,
    parse_limit,
};
use crate::session::{require_claims, verify_session};
use crate::state::AppState;

/// Portfolio sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/portfolio/history", get(history))
}

#[derive(Debug, Deserialize)]
struct PortfolioHistoryQuery {
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for PortfolioHistoryQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<PortfolioHistoryQuery>,
) -> Result<Json<PortfolioHistoryResponse>, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let limit = parse_limit(&query, "limit", 90, 90)?;
    let cursor = parse_cursor(&query, "cursor", MAX_CURSOR_BYTES)?;
    let world = state.world.lock().await;
    let profile = verify_session(&world, &claims)?;
    let all_items = world
        .portfolio_history(&profile.id, usize::MAX)
        .map_err(ApiError::from)?;
    let total = all_items.len();
    // Legacy default returns the newest `limit` samples (oldest-first within
    // the window); `next_cursor` points backward to the next older window.
    let end = match cursor.as_deref() {
        Some(raw) => decode_offset_cursor(raw)?.min(total),
        None => total,
    };
    let start = end.saturating_sub(limit);
    let next_cursor = (start > 0).then(|| encode_offset_cursor(start));
    let items = all_items[start..end].to_vec();
    let realized_profit_cents = world.profile_realized_pnl_cents(&profile.id);
    let inventory_cost_basis_cents = world.profile_inventory_cost_basis(&profile.id);
    let live_inventory_fvm_cents = world.live_inventory_fvm_cents(&profile.id);
    let unrealized_pnl_cents = live_inventory_fvm_cents.saturating_sub(inventory_cost_basis_cents);
    let financials = world.profile_financials(&profile.id).unwrap_or_default();
    Ok(Json(PortfolioHistoryResponse {
        profile_id: profile.id.clone(),
        count: items.len(),
        total,
        items,
        limit,
        next_cursor,
        realized_profit_cents,
        inventory_cost_basis_cents,
        inventory_value_cents: live_inventory_fvm_cents,
        unrealized_pnl_cents,
        financials,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}
