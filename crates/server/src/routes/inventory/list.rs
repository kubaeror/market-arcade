//! `GET /api/inventory` and `GET /api/inventory/groups`: server-side
//! filtering, sorting and grouping over engine inventory valuation views.

mod entries;
mod query;
mod sort;

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;

use crate::dto::inventory::InventoryResponse;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{mutation_claims, verified_read_owner};
use crate::state::AppState;

use entries::build_response;
use query::{InventoryListQuery, parse_query};

/// `GET /api/inventory` — requires active session cookie.
///
/// # Errors
///
/// Returns structured auth or query validation errors.
pub async fn inventory(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<InventoryListQuery>,
) -> Result<Json<InventoryResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let parsed = parse_query(&query)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    Ok(Json(build_response(&state, &world, &owner, &parsed)))
}

/// `GET /api/inventory/groups` — grouped view (same payload shape as
/// `/api/inventory`).
///
/// # Errors
///
/// Returns structured auth or query validation errors.
pub async fn inventory_groups(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<InventoryListQuery>,
) -> Result<Json<InventoryResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let parsed = parse_query(&query)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    Ok(Json(build_response(&state, &world, &owner, &parsed)))
}
