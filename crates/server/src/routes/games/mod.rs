//! VAULT730 Games Arcade phase-B HTTP routes: public case catalog/detail/feed,
//! atomic case opening, session history/stats/preferences, read-only
//! progression and idempotent cosmetic claims, public derived leaderboards,
//! Upgrader target search/preview/execute, Case Battle quote/execute and
//! result-action preview/execute endpoints.

mod battle;
mod catalog;
mod progression;
mod query;
mod result_actions;
mod upgrader;

use axum::Router;
use axum::routing::{get, post};

use crate::state::AppState;

pub use battle::{battle_execute, battle_quote};
pub use catalog::{case_detail, feed, history, open_case, overview, stats};
pub use progression::{
    leaderboards, patch_preferences, preferences, progression, progression_claim,
};
pub use result_actions::{result_action_execute, result_action_preview};
pub use upgrader::{upgrader_execute, upgrader_preview, upgrader_targets};

/// Games Arcade sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/games/overview", get(overview))
        .route("/games/cases", get(overview))
        .route("/games/cases/{case_id}", get(case_detail))
        .route("/games/cases/{case_id}/open", post(open_case))
        .route("/games/history", get(history))
        .route("/games/stats", get(stats))
        .route(
            "/games/preferences",
            get(preferences).patch(patch_preferences),
        )
        .route("/games/feed", get(feed))
        .route("/games/progression", get(progression))
        .route("/games/progression/claim", post(progression_claim))
        .route("/games/leaderboards", get(leaderboards))
        .route("/games/upgrader/targets", post(upgrader_targets))
        .route("/games/upgrader/preview", post(upgrader_preview))
        .route("/games/upgrader/execute", post(upgrader_execute))
        .route("/games/battles/quote", post(battle_quote))
        .route("/games/battles", post(battle_execute))
        .route(
            "/games/result-actions/sell-to-vault/preview",
            post(result_action_preview),
        )
        .route(
            "/games/result-actions/sell-to-vault",
            post(result_action_execute),
        )
}
