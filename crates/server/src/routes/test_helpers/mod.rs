//! Non-production test helpers under `/api/test/*`.
//!
//! Compiled only with the `test-helpers` Cargo feature and registered only
//! when the server starts with `TEST_HELPERS=1`; in every other configuration
//! the routes do not exist (unknown-route `404`). These endpoints let the E2E
//! suite (Task 17) seed deterministic worlds quickly: grant wallet funds, mint
//! items/instances, advance ticks, force contact unlock/trust, set active event
//! kinds and backdate the clock so the next session select performs offline
//! catch-up. They never expose secrets.

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{get, post};

use crate::error::ApiError;
use crate::state::AppState;

mod funds;
mod state;
mod status;

use funds::{grant_armory_credits_route, grant_funds, grant_items};
use state::{advance_ticks, fast_forward, set_campaign, set_contact, set_events, set_quest_state};
use status::test_status;

/// Maximum ticks accepted by one `/api/test/ticks` call.
pub const MAX_TEST_TICKS: u64 = 5_000;
/// Maximum units/instances minted by one `/api/test/items` call.
pub const MAX_TEST_ITEMS: u64 = 1_000;
/// Maximum real-time offset accepted by `/api/test/fast-forward`.
pub const MAX_TEST_OFFSET_MS: i64 = 30 * 86_400_000;

/// Builds the helper sub-router (only merged when the `test-helpers` feature
/// is compiled in and `TEST_HELPERS=1`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/test/funds", post(grant_funds))
        .route("/test/items", post(grant_items))
        .route("/test/ticks", post(advance_ticks))
        .route("/test/contacts", post(set_contact))
        .route("/test/events", post(set_events))
        .route("/test/armory", post(grant_armory_credits_route))
        .route("/test/campaign", post(set_campaign))
        .route("/test/quests", post(set_quest_state))
        .route("/test/fast-forward", post(fast_forward))
        .route("/test/status", get(test_status))
}

fn disabled() -> ApiError {
    ApiError::not_found()
}

pub(super) fn ensure_enabled(state: &AppState) -> Result<(), ApiError> {
    if state.test_helpers {
        Ok(())
    } else {
        Err(disabled())
    }
}

pub(super) fn require_profile(
    world: &engine::world::World,
    profile_id: &str,
) -> Result<(), ApiError> {
    let profile = world.profile(profile_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "profile_not_found",
            "Profile not found",
        )
    })?;
    if profile.retired {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "profile_retired",
            "Profile is retired",
        ));
    }
    Ok(())
}
