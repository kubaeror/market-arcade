//! Router construction and state wiring.

use std::future::Future;
use std::net::SocketAddr;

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
#[allow(clippy::too_many_lines)]
pub fn build_router(state: AppState) -> Router {
    let scenario_enabled = state.config.simulation.scenario.enabled;
    let telemetry_enabled = state.config.simulation.telemetry.enabled;
    let mut operator = routes::operator::router().merge(routes::economy::operator_router());
    if scenario_enabled {
        operator = operator.merge(routes::scenario::scenario_router());
        if telemetry_enabled {
            operator = operator.merge(routes::scenario::telemetry_router());
        }
    }
    let operator = operator.route_layer(middleware::from_fn_with_state(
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
    let api = Router::new()
        .route("/health", get(routes::health::health))
        .route("/ready", get(routes::health::ready))
        .route("/metrics", get(routes::metrics::metrics))
        .route("/bootstrap", get(routes::world::bootstrap))
        .route(
            "/profiles",
            get(routes::profiles::list_profiles).post(routes::profiles::create_profile),
        )
        .route(
            "/profiles/{id}/public",
            get(routes::profiles::public_profile),
        )
        .route("/session/select", post(routes::session::select_session))
        .route("/session/leave", post(routes::session::leave_session))
        .route("/session/heartbeat", post(routes::session::heartbeat))
        .route("/world/status", get(routes::world::world_status))
        .route("/world/speed", post(routes::world::set_speed))
        .route("/me", get(routes::world::me))
        .route("/me/notifications", get(routes::world::notifications))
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
        .merge(routes::catalog::router())
        .merge(routes::profile_preferences::router())
        .merge(routes::games::router())
        .merge(routes::actors::router())
        .merge(routes::directory::router())
        .merge(routes::narratives::router())
        .merge(routes::collections::router())
        .merge(routes::market::router())
        .merge(routes::market_data::router())
        .merge(routes::vault::router())
        .merge(routes::inventory::router())
        .merge(routes::items::router())
        .merge(routes::exchange::router())
        .merge(routes::hall_of_fame::router())
        .merge(routes::screener::router())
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
        .merge(routes::realism::router())
        .merge(routes::league::router())
        .merge(routes::predictions::router())
        .merge(routes::credit::router())
        .merge(routes::economy::router())
        .merge(routes::office::router())
        .merge(routes::sim::router())
        .merge(routes::trade_journal::router())
        .merge(routes::auto_buy::router())
        .merge(routes::portfolio::router());
    #[cfg(feature = "test-helpers")]
    let api = if state.test_helpers {
        api.merge(routes::test_helpers::router())
    } else {
        api
    };
    let api = api
        .merge(client_errors)
        .merge(operator)
        .fallback(api_not_found)
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY_BYTES));
    let api = crate::hardening::apply_hardening_layers(api, &state);

    Router::new()
        .nest("/api", api)
        .route("/images/{file}", get(crate::media::serve_image))
        .with_state(state)
        .layer(middleware::from_fn_with_state(
            observability_state,
            crate::observability::observe_request,
        ))
}

/// Serves `app` with `ConnectInfo<SocketAddr>` installed for every request.
///
/// This is required so the API can fall back to the real TCP peer address for
/// rate limiting/audit when proxy headers are untrusted, absent or invalid.
/// Production graceful-shutdown serving and integration tests use this same
/// helper.
///
/// # Errors
///
/// Returns an I/O error when the HTTP server fails or shutdown wiring fails.
pub async fn serve_with_connect_info<F>(
    listener: tokio::net::TcpListener,
    app: Router,
    shutdown: F,
) -> std::io::Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
}

/// Structured 404 for unknown routes under `/api/*`.
async fn api_not_found() -> ApiError {
    ApiError::not_found()
}
