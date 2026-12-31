//! Axum hardening middleware: request rate limits and read timeouts.

use std::net::{IpAddr, SocketAddr};

use axum::Router;
use axum::extract::{ConnectInfo, OriginalUri, Request, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tracing::warn;

use crate::error::ApiError;
use crate::state::{AppState, now_ms};

/// Resolves a bounded client key from trusted proxy headers or the actual
/// connection address. Invalid/oversized forwarded values fall back safely.
#[must_use]
pub fn client_key(
    trust_proxy_headers: bool,
    headers: &HeaderMap,
    extensions: &Extensions,
) -> String {
    if trust_proxy_headers
        && let Some(value) = headers
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
        && let Some(last) = value.rsplit(',').next().map(str::trim)
        && let Ok(ip) = last.parse::<IpAddr>()
    {
        return ip.to_string();
    }
    if let Some(ConnectInfo(address)) = extensions.get::<ConnectInfo<SocketAddr>>() {
        return address.ip().to_string();
    }
    "unknown".to_string()
}

fn too_many_requests(retry_after_secs: u64, message: &'static str) -> Response {
    let mut response =
        ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message).into_response();
    if let Ok(value) = HeaderValue::from_str(&retry_after_secs.max(1).to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// Rejects mutating requests (`POST`/`PUT`/`PATCH`/`DELETE`) over the
/// per-client mutation budget and reads (`GET`/`HEAD`) over the generous
/// per-client read budget with `429 rate_limited` and `Retry-After`.
pub async fn rate_limit_requests(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    let is_mutation = matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    let is_read = matches!(method, Method::GET | Method::HEAD);
    if is_mutation || is_read {
        let client = client_key(
            state.hardening_config.trust_proxy_headers,
            request.headers(),
            request.extensions(),
        );
        let now = now_ms();
        let (decision, category) = if is_mutation {
            (state.hardening.check_mutation(&client, now), "mutation")
        } else {
            (state.hardening.check_read(&client, now), "read")
        };
        if !decision.allowed {
            warn!(
                client = %client,
                category,
                retry_after_secs = decision.retry_after_secs,
                "request rate limit exceeded"
            );
            return too_many_requests(decision.retry_after_secs, "Too many requests; retry later");
        }
    }
    next.run(request).await
}

/// Applies the timeout and request-rate-limit middleware to an API router.
/// `/api/events` is explicitly exempt from the timeout so SSE streams stay
/// open, and mutating requests are excluded from timeout cancellation to keep
/// atomic commit/persist semantics intact.
pub fn apply_hardening_layers(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    router
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            request_timeout,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit_requests,
        ))
}

/// Returns the original full request path even when the API router is nested
/// under `/api` (where `request.uri().path()` is stripped to `/events` etc.).
fn original_path(request: &Request) -> String {
    request.extensions().get::<OriginalUri>().map_or_else(
        || request.uri().path().to_string(),
        |uri| uri.0.path().to_string(),
    )
}

/// Matches long-lived SSE routes: the global event stream and the bounded
/// per-SKU order-book stream. These must never be cut by the read timeout.
pub(crate) fn is_sse_stream_path(path: &str) -> bool {
    let path = path.strip_prefix("/api").unwrap_or(path);
    let path = path.trim_start_matches('/');
    if path == "events" {
        return true;
    }
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() == 5
        && parts[0] == "market"
        && parts[1] == "items"
        && !parts[2].is_empty()
        && parts[3] == "book"
        && parts[4] == "stream"
}

/// Matches the public lazy-activation read `GET /api/items/{instance_id}/pedigree`,
/// which commits and persists provenance on first eligible read. Timeout
/// cancellation must not drop that commit mid-save; all other GET/HEAD
/// handlers in `routes/*.rs` are read-only (verified by route audit).
pub(crate) fn is_lazy_mutating_get_path(path: &str) -> bool {
    let path = path.strip_prefix("/api").unwrap_or(path);
    let path = path.trim_start_matches('/');
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() == 3 && parts[0] == "items" && !parts[1].is_empty() && parts[2] == "pedigree"
}

/// Enforces the configured read timeout with a structured `504
/// request_timeout` envelope.
///
/// Only read-only `GET`/`HEAD` requests are timed out. Mutating methods are
/// deliberately excluded because dropping a handler future during atomic
/// snapshot commit/save could leave the store and live world inconsistent;
/// database/store timeouts bound those commands instead. The
/// lazy-activating `GET /api/items/{instance_id}/pedigree` read is also
/// exempt for the same reason. SSE routes (`/api/events` and
/// `/api/market/items/{sku}/book/stream`) are explicitly exempt because they
/// are long-lived.
pub async fn request_timeout(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(timeout) = state.hardening_config.request_timeout else {
        return next.run(request).await;
    };
    let method = request.method().clone();
    if !matches!(method, Method::GET | Method::HEAD) {
        return next.run(request).await;
    }
    let full_path = original_path(&request);
    let stripped_path = request.uri().path();
    if is_sse_stream_path(&full_path)
        || is_sse_stream_path(stripped_path)
        || is_lazy_mutating_get_path(&full_path)
        || is_lazy_mutating_get_path(stripped_path)
    {
        return next.run(request).await;
    }
    if let Ok(response) = tokio::time::timeout(timeout, next.run(request)).await {
        response
    } else {
        let timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
        warn!(%method, path = %full_path, timeout_ms, "request timed out");
        ApiError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "request_timeout",
            "Request timed out",
        )
        .into_response()
    }
}
