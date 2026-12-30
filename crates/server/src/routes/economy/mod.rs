//! Operator economy summary, metrics/alerts and controls (Tasks T11/T50).
//! All routes are protected by the operator bearer-token middleware in
//! `app::build_router`.

mod controls;
mod ledger;
mod metrics;
mod summary;
mod trace;

use axum::Router;
use axum::routing::{get, post};

use crate::state::AppState;

pub use controls::{pause, population, step};
pub use ledger::{operator_ledger, player_ledger};
pub use metrics::metrics;
pub use summary::summary;
pub use trace::event_trace;

/// Maximum ticks accepted by one operator step control request.
pub const MAX_OPERATOR_STEP_TICKS: u64 = 240;

/// Player/session economy sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/me/economy/ledger", get(player_ledger))
}

/// Operator economy sub-router (paths relative to `/api`).
pub fn operator_router() -> Router<AppState> {
    Router::new()
        .route("/operator/economy/summary", get(summary))
        .route("/operator/economy/metrics", get(metrics))
        .route("/operator/economy/trace", get(event_trace))
        .route("/operator/economy/ledger", get(operator_ledger))
        .route("/operator/economy/pause", post(pause))
        .route("/operator/economy/step", post(step))
        .route("/operator/economy/population", post(population))
}
