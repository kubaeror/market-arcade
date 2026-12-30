//! Access-log + request-id + metrics middleware.

use std::time::{Duration, Instant};

use axum::extract::{MatchedPath, Request, State};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use tracing::Instrument;

use crate::state::AppState;
use crate::trace::{
    REQUEST_ID_HEADER, access_path_template, generate_request_id, request_id_from_headers,
};

/// Access-log + request-id + metrics middleware.
///
/// Generates or accepts a safe `x-request-id`, echoes it on the response,
/// creates an info span with the request id and normalized route template,
/// records HTTP counters/latency and emits one info-level access log line.
/// Query strings, cookies, authorization headers and bodies are never logged.
pub async fn observe_request(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    let matched_path = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned());
    let raw_path = request.uri().path().to_owned();
    let path = access_path_template(&raw_path, matched_path.as_deref());
    let request_id = request_id_from_headers(request.headers()).unwrap_or_else(generate_request_id);
    let metrics = state.observability.metrics();
    metrics.request_started();
    let started = Instant::now();
    let span = tracing::info_span!(
        "request",
        request_id = %request_id,
        method = %method,
        path = %path
    );
    let mut response = next.run(request).instrument(span).await;
    let status = response.status();
    let elapsed = started.elapsed();
    metrics.request_finished(status.as_u16(), elapsed);
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    tracing::info!(
        request_id = %request_id,
        method = %method,
        path = %path,
        status = status.as_u16(),
        latency_ms = duration_ms(elapsed),
        "http request"
    );
    response
}

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
