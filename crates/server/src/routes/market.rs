//! Task 5 Market routes: catalog/items reads, order-book/candles/trades,
//! orders, ladders, baskets and the public Global Tape.

mod advanced;
mod orders;
mod read;
pub(crate) mod read_list;
mod rfq;
mod stream;
mod tape;

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use engine::world::World;
use serde::Deserialize;
use serde_json::json;

use crate::error::ApiError;
use crate::routes::pagination::QueryParamSource;
use crate::session::{decode_cookie, read_cookie, require_claims, verify_session};
use crate::state::AppState;

/// Public Market sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/market/items", get(read::list_items))
        .route("/market/facets", get(read::facets))
        .route("/market/movers", get(read::movers))
        .route("/market/order-profile", get(read::order_profile))
        .route("/market/items/{sku}", get(read::item_detail))
        .route("/market/items/{sku}/book", get(read::item_book))
        .route("/market/items/{sku}/book/stream", get(stream::book_stream))
        .route("/market/items/{sku}/trades", get(read::item_trades))
        .route("/market/items/{sku}/candles", get(read::item_candles))
        .route("/market/sor/preview", post(rfq::sor_preview))
        .route("/market/rfq", get(rfq::rfq_view))
        .route("/market/rfq/requests", post(rfq::create_rfq_request))
        .route(
            "/market/rfq/requests/{id}/cancel",
            post(rfq::cancel_rfq_request),
        )
        .route(
            "/market/rfq/requests/{id}/quotes",
            post(rfq::submit_rfq_quote),
        )
        .route(
            "/market/rfq/quotes/{id}/cancel",
            post(rfq::cancel_rfq_quote),
        )
        .route(
            "/market/rfq/quotes/{id}/accept",
            post(rfq::accept_rfq_quote),
        )
        .route("/market/orders/preview", post(orders::preview_order))
        .route(
            "/market/orders",
            get(orders::my_orders).post(orders::place_order),
        )
        .route("/market/orders/{id}", delete(orders::cancel_order))
        .route("/market/ladders/preview", post(advanced::preview_ladder))
        .route("/market/ladders", post(advanced::create_ladder))
        .route("/market/ladders/{id}", delete(advanced::cancel_ladder))
        .route("/market/baskets/preview", post(advanced::preview_basket))
        .route("/market/baskets/execute", post(advanced::execute_basket))
        .route("/tape", get(tape::tape))
}

/// Resolves an optional active-session profile id from the cookie for public
/// reads (own-order markers / own-quote-excluded FVM). Invalid, stale or
/// missing cookies are treated as anonymous.
pub(crate) fn optional_viewer(
    state: &AppState,
    headers: &HeaderMap,
    world: &World,
) -> Option<String> {
    let raw = read_cookie(headers, crate::session::COOKIE_NAME)?;
    let claims = decode_cookie(&state.session_secret, &raw)?;
    let max_age_ms = i64::try_from(state.hardening_config.session_max_age_secs)
        .unwrap_or(i64::MAX)
        .saturating_mul(1_000);
    if crate::session::claims_outside_lifetime(&claims, crate::state::now_ms(), max_age_ms) {
        return None;
    }
    let active = world.active_session.as_ref()?;
    if active.id != claims.session_id || active.profile_id != claims.profile_id {
        return None;
    }
    let profile = world.profile(&claims.profile_id)?;
    if profile.retired {
        return None;
    }
    Some(claims.profile_id)
}

/// Parses and verifies the active-session claims for a mutation handler.
///
/// # Errors
///
/// Returns the standard `401 unauthorized` when the cookie is missing or
/// tampered; the caller verifies the claims against the locked world.
pub(crate) fn mutation_claims(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<crate::session::SessionClaims, ApiError> {
    require_claims(state, headers)
}

/// Verifies claims against the world and returns the acting profile id.
///
/// # Errors
///
/// Returns structured `no_active_session`, `session_mismatch`,
/// `profile_retired`, `catching_up` or `unauthorized` errors.
pub(crate) fn verified_owner(
    world: &World,
    claims: &crate::session::SessionClaims,
) -> Result<String, ApiError> {
    if world.restart_catchup_pending() {
        return Err(crate::error::catching_up_error());
    }
    let profile = verify_session(world, claims)?;
    if world
        .active_session
        .as_ref()
        .is_some_and(|session| session.catching_up)
    {
        return Err(crate::error::catching_up_error());
    }
    Ok(profile.id.clone())
}

/// Verifies session ownership for read-only endpoints. Unlike mutations,
/// reads remain available while deferred offline catch-up is running.
///
/// # Errors
///
/// Returns structured `no_active_session`, `session_mismatch`,
/// `profile_retired` or `unauthorized` errors.
pub(crate) fn verified_read_owner(
    world: &World,
    claims: &crate::session::SessionClaims,
) -> Result<String, ApiError> {
    let profile = verify_session(world, claims)?;
    Ok(profile.id.clone())
}

/// Shared `depth` query parameter for order-book and stream reads.
#[derive(Debug, Deserialize)]
pub(crate) struct DepthQuery {
    #[serde(default)]
    pub depth: Option<String>,
}

impl QueryParamSource for DepthQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "depth" => self.depth.as_deref(),
            _ => None,
        }
    }
}

/// Parses an optional integer query parameter.
pub(crate) fn query_i64<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
) -> Result<Option<i64>, ApiError> {
    match query.query_param(key).map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => raw
            .parse::<i64>()
            .map(Some)
            .map_err(|_| ApiError::bad_request("invalid_request", format!("invalid `{key}`"))),
    }
}

/// Parses an optional unsigned integer query parameter.
pub(crate) fn query_u64<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
) -> Result<Option<u64>, ApiError> {
    match query.query_param(key).map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => raw
            .parse::<u64>()
            .map(Some)
            .map_err(|_| ApiError::bad_request("invalid_request", format!("invalid `{key}`"))),
    }
}

/// Parses an optional boolean query parameter (`true/false/1/0`).
pub(crate) fn query_bool<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
) -> Result<bool, ApiError> {
    match query
        .query_param(key)
        .map(|value| value.trim().to_ascii_lowercase())
    {
        None => Ok(false),
        Some(value) if value.is_empty() => Ok(false),
        Some(value) if value == "true" || value == "1" => Ok(true),
        Some(value) if value == "false" || value == "0" => Ok(false),
        Some(_) => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid boolean `{key}`"),
        )),
    }
}

/// Broadcasts a public revision event after a committed market mutation.
pub(crate) fn broadcast_market_revision(state: &AppState, world: &World, reason: &str) {
    state.broadcast(json!({
        "type": "revision",
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "reason": reason,
        "coalesce": true,
    }));
}

/// Standard 404 for unknown SKUs on read routes.
pub(crate) fn sku_not_found(sku: &str) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "sku_not_found",
        format!("Unknown SKU `{sku}`"),
    )
}
