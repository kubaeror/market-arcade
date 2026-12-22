//! Router construction and state wiring.

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{get, post};

use crate::error::ApiError;
use crate::operator_auth::require_operator;
use crate::routes;
use crate::state::AppState;

/// Maximum JSON request body accepted by any API route (64 KiB).
pub const MAX_JSON_BODY_BYTES: usize = 64 * 1024;

/// Builds the full router for the API: `/api/*` REST + SSE, operator routes
/// protected by constant-time bearer auth, and safe static `/images/{file}`.
pub fn build_router(state: AppState) -> Router {
    let operator = routes::operator::router().route_layer(middleware::from_fn_with_state(
        state.clone(),
        require_operator,
    ));
    let client_errors = Router::new()
        .route(
            "/client-errors",
            post(routes::client_errors::report_client_error),
        )
        .layer(DefaultBodyLimit::max(
            routes::client_errors::CLIENT_ERROR_MAX_BODY_BYTES,
        ));
    let observability_state = state.clone();
    let mut api = Router::new()
        .route("/health", get(routes::health::health))
        .route("/metrics", get(routes::metrics::metrics))
        .route("/bootstrap", get(routes::world::bootstrap))
        .route(
            "/profiles",
            get(routes::profiles::list_profiles).post(routes::profiles::create_profile),
        )
        .route("/session/select", post(routes::session::select_session))
        .route("/session/leave", post(routes::session::leave_session))
        .route("/session/heartbeat", post(routes::session::heartbeat))
        .route("/world/status", get(routes::world::world_status))
        .route("/world/speed", post(routes::world::set_speed))
        .route("/me", get(routes::world::me))
        .route(
            "/me/notifications/read",
            post(routes::world::mark_notifications_read),
        )
        .route(
            "/me/notifications/{id}/read",
            post(routes::world::mark_notification_read),
        )
        .route("/codes/redeem", post(routes::codes::redeem_code))
        .route("/events", get(crate::sse::events))
        .merge(routes::market::router())
        .merge(routes::vault::router())
        .merge(routes::inventory::router())
        .merge(routes::items::router())
        .merge(routes::exchange::router())
        .merge(routes::booms::router())
        .merge(routes::wanted::router())
        .merge(routes::quiet::router())
        .merge(routes::lots::router())
        .merge(routes::contacts::router())
        .merge(routes::quests::router())
        .merge(routes::armory::router())
        .merge(routes::calendar::router())
        .merge(routes::news::router())
        .merge(routes::rivals::router())
        .merge(routes::analyst::router())
        .merge(routes::league::router())
        .merge(routes::predictions::router())
        .merge(routes::credit::router())
        .merge(routes::office::router())
        .merge(routes::sim::router())
        .merge(routes::trade_journal::router())
        .merge(routes::portfolio::router());
    if state.test_helpers {
        api = api.merge(routes::test_helpers::router());
    }
    let api = api
        .merge(client_errors)
        .merge(operator)
        .fallback(api_not_found)
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY_BYTES));

    Router::new()
        .nest("/api", api)
        .route("/images/{file}", get(crate::media::serve_image))
        .with_state(state)
        .layer(middleware::from_fn_with_state(
            observability_state,
            crate::observability::observe_request,
        ))
}

/// Structured 404 for unknown routes under `/api/*`.
async fn api_not_found() -> ApiError {
    ApiError::not_found()
}
