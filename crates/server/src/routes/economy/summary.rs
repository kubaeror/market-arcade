//! `GET /api/operator/economy/summary`.

use axum::Json;
use axum::extract::State;

use crate::dto::OperatorEconomySummaryResponse;
use crate::state::{AppState, now_ms};

/// `GET /api/operator/economy/summary`
pub async fn summary(State(state): State<AppState>) -> Json<OperatorEconomySummaryResponse> {
    let world = state.world.lock().await;
    let supply = world.money_supply_snapshot();
    let macro_accounts = world
        .economy
        .macro_accounts(world.vault.house.treasury.reserve_cents);
    let conservation_ok = supply.conservation_residual_cents == 0;
    Json(OperatorEconomySummaryResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        server_time_ms: now_ms(),
        conservation_ok,
        macro_accounts,
        supply,
    })
}
