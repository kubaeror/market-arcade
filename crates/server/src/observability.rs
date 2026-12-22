//! Structured request observability: access logging with request IDs,
//! bounded in-process metrics, persistence timing hooks and client error
//! report rate limiting/sanitization.

use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use tracing::Instrument;

use crate::dto::{
    ClientErrorMetrics, ClientErrorReport, HttpMetrics, PersistenceMetrics, SseMetrics,
};
use crate::state::AppState;
use crate::trace::{
    REQUEST_ID_HEADER, access_path_template, generate_request_id, request_id_from_headers,
    sanitize_path_for_log,
};

/// Maximum accepted client error message length in characters.
pub const CLIENT_ERROR_MESSAGE_CHARS: usize = 500;
/// Maximum accepted client error stack/component stack length in characters.
pub const CLIENT_ERROR_STACK_CHARS: usize = 2_000;

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Lock-free in-process counters exposed by `GET /api/metrics`.
#[derive(Debug, Default)]
pub struct Metrics {
    http_requests_total: AtomicU64,
    http_responses_4xx_total: AtomicU64,
    http_responses_5xx_total: AtomicU64,
    http_in_flight: AtomicU64,
    http_latency_ms_sum: AtomicU64,
    http_latency_ms_max: AtomicU64,
    persist_success_total: AtomicU64,
    persist_failure_total: AtomicU64,
    last_persist_duration_ms: AtomicU64,
    last_persist_success_ms: AtomicI64,
    last_persist_failure_ms: AtomicI64,
    world_lock_wait_ms_last: AtomicU64,
    world_lock_wait_ms_max: AtomicU64,
    sse_connections_total: AtomicU64,
    sse_events_broadcast_total: AtomicU64,
    client_error_accepted_total: AtomicU64,
    client_error_rate_limited_total: AtomicU64,
}

impl Metrics {
    /// Records the start of an HTTP request (total and in-flight gauges).
    pub fn request_started(&self) {
        self.http_requests_total.fetch_add(1, Ordering::Relaxed);
        self.http_in_flight.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a completed HTTP response and its latency.
    pub fn request_finished(&self, status: StatusCode, elapsed: Duration) {
        let _ = self
            .http_in_flight
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                Some(value.saturating_sub(1))
            });
        let latency_ms = duration_ms(elapsed);
        self.http_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
        self.http_latency_ms_max
            .fetch_max(latency_ms, Ordering::Relaxed);
        if status.is_client_error() {
            self.http_responses_4xx_total
                .fetch_add(1, Ordering::Relaxed);
        }
        if status.is_server_error() {
            self.http_responses_5xx_total
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Records a successful world snapshot save.
    pub fn record_persist_success(&self, elapsed: Duration, now_ms: i64) {
        self.persist_success_total.fetch_add(1, Ordering::Relaxed);
        self.last_persist_duration_ms
            .store(duration_ms(elapsed), Ordering::Relaxed);
        self.last_persist_success_ms
            .store(now_ms.max(1), Ordering::Relaxed);
    }

    /// Records a failed world snapshot save.
    pub fn record_persist_failure(&self, elapsed: Duration, now_ms: i64) {
        self.persist_failure_total.fetch_add(1, Ordering::Relaxed);
        self.last_persist_duration_ms
            .store(duration_ms(elapsed), Ordering::Relaxed);
        self.last_persist_failure_ms
            .store(now_ms.max(1), Ordering::Relaxed);
    }

    /// Records how long snapshot persistence waited for the world lock.
    pub fn record_world_lock_wait(&self, elapsed: Duration) {
        let wait_ms = duration_ms(elapsed);
        self.world_lock_wait_ms_last
            .store(wait_ms, Ordering::Relaxed);
        self.world_lock_wait_ms_max
            .fetch_max(wait_ms, Ordering::Relaxed);
    }

    /// Records one accepted SSE connection.
    pub fn record_sse_connection(&self) {
        self.sse_connections_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records one broadcast event emitted to SSE subscribers.
    pub fn record_broadcast(&self) {
        self.sse_events_broadcast_total
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Records one accepted client error report.
    pub fn record_client_error(&self) {
        self.client_error_accepted_total
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Records one client error report rejected by the rate limiter.
    pub fn record_client_error_rate_limited(&self) {
        self.client_error_rate_limited_total
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Snapshot of HTTP request counters/latency.
    #[must_use]
    pub fn http_metrics(&self) -> HttpMetrics {
        HttpMetrics {
            requests_total: self.http_requests_total.load(Ordering::Relaxed),
            responses_4xx_total: self.http_responses_4xx_total.load(Ordering::Relaxed),
            responses_5xx_total: self.http_responses_5xx_total.load(Ordering::Relaxed),
            in_flight: self.http_in_flight.load(Ordering::Relaxed),
            latency_ms_sum: self.http_latency_ms_sum.load(Ordering::Relaxed),
            latency_ms_max: self.http_latency_ms_max.load(Ordering::Relaxed),
        }
    }

    /// Snapshot of snapshot-persistence counters.
    #[must_use]
    pub fn persistence_metrics(
        &self,
        last_saved_revision: u64,
        store: &'static str,
    ) -> PersistenceMetrics {
        let success_ms = self.last_persist_success_ms.load(Ordering::Relaxed);
        let failure_ms = self.last_persist_failure_ms.load(Ordering::Relaxed);
        PersistenceMetrics {
            store,
            last_saved_revision,
            save_success_total: self.persist_success_total.load(Ordering::Relaxed),
            save_failure_total: self.persist_failure_total.load(Ordering::Relaxed),
            last_save_duration_ms: self.last_persist_duration_ms.load(Ordering::Relaxed),
            last_save_success_ms: (success_ms > 0).then_some(success_ms),
            last_save_failure_ms: (failure_ms > 0).then_some(failure_ms),
            world_lock_wait_ms_last: self.world_lock_wait_ms_last.load(Ordering::Relaxed),
            world_lock_wait_ms_max: self.world_lock_wait_ms_max.load(Ordering::Relaxed),
        }
    }

    /// Snapshot of SSE connection/broadcast counters.
    #[must_use]
    pub fn sse_metrics(&self, subscribers: usize) -> SseMetrics {
        SseMetrics {
            subscribers,
            connections_total: self.sse_connections_total.load(Ordering::Relaxed),
            events_broadcast_total: self.sse_events_broadcast_total.load(Ordering::Relaxed),
        }
    }

    /// Snapshot of client error report counters.
    #[must_use]
    pub fn client_error_metrics(&self) -> ClientErrorMetrics {
        ClientErrorMetrics {
            accepted_total: self.client_error_accepted_total.load(Ordering::Relaxed),
            rate_limited_total: self.client_error_rate_limited_total.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Default)]
struct ClientErrorWindow {
    window_start_ms: i64,
    count: u32,
}

/// Process-wide observability state shared by `AppState`.
#[derive(Debug)]
pub struct Observability {
    started_at_ms: i64,
    metrics: Metrics,
    client_error_window: Mutex<ClientErrorWindow>,
}

impl Observability {
    /// Creates observability state with the given process start timestamp.
    #[must_use]
    pub fn new(started_at_ms: i64) -> Self {
        Self {
            started_at_ms,
            metrics: Metrics::default(),
            client_error_window: Mutex::new(ClientErrorWindow::default()),
        }
    }

    /// Process start timestamp (UTC milliseconds) used for uptime.
    #[must_use]
    pub fn started_at_ms(&self) -> i64 {
        self.started_at_ms
    }

    /// Shared metrics counters.
    #[must_use]
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    /// Bounded fixed-window rate limiter for `POST /api/client-errors`.
    /// Returns `true` when the report is allowed.
    #[must_use]
    pub fn allow_client_error(&self, now_ms: i64, limit: u32, window_ms: i64) -> bool {
        let mut window = self
            .client_error_window
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let elapsed = now_ms.saturating_sub(window.window_start_ms);
        if window.window_start_ms == 0 || elapsed < 0 || elapsed >= window_ms {
            window.window_start_ms = now_ms;
            window.count = 0;
        }
        if window.count >= limit {
            return false;
        }
        window.count = window.count.saturating_add(1);
        true
    }
}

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
    metrics.request_finished(status, elapsed);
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

/// Sanitized client error report ready for warn-level logging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedClientError {
    /// Truncated, control-character-free error message.
    pub message: String,
    /// Optional truncated stack trace.
    pub stack: Option<String>,
    /// Optional truncated React component stack.
    pub component_stack: Option<String>,
    /// Optional sanitized page path (no query/fragment, no code segments).
    pub path: Option<String>,
}

fn clean_text(raw: &str) -> String {
    raw.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Validates and sanitizes a client error report without storing it.
///
/// # Errors
///
/// Returns an error message when the required `message` is empty after
/// trimming/sanitizing.
pub fn sanitize_client_error(
    report: &ClientErrorReport,
) -> Result<SanitizedClientError, &'static str> {
    let message = truncate_chars(
        clean_text(&report.message).trim(),
        CLIENT_ERROR_MESSAGE_CHARS,
    );
    if message.is_empty() {
        return Err("message must not be empty");
    }
    let stack = report
        .stack
        .as_deref()
        .map(|raw| truncate_chars(&clean_text(raw), CLIENT_ERROR_STACK_CHARS))
        .filter(|value| !value.trim().is_empty());
    let component_stack = report
        .component_stack
        .as_deref()
        .map(|raw| truncate_chars(&clean_text(raw), CLIENT_ERROR_STACK_CHARS))
        .filter(|value| !value.trim().is_empty());
    let path = report
        .path
        .as_deref()
        .filter(|raw| !raw.trim().is_empty())
        .map(sanitize_path_for_log);
    Ok(SanitizedClientError {
        message,
        stack,
        component_stack,
        path,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::http::StatusCode;

    use super::{
        CLIENT_ERROR_MESSAGE_CHARS, CLIENT_ERROR_STACK_CHARS, Metrics, Observability,
        sanitize_client_error,
    };
    use crate::dto::ClientErrorReport;

    #[test]
    fn metrics_count_requests_statuses_and_latency() {
        let metrics = Metrics::default();
        metrics.request_started();
        metrics.request_finished(StatusCode::OK, Duration::from_millis(10));
        metrics.request_started();
        metrics.request_finished(StatusCode::NOT_FOUND, Duration::from_millis(3));
        metrics.request_started();
        metrics.request_finished(StatusCode::INTERNAL_SERVER_ERROR, Duration::from_millis(25));
        let http = metrics.http_metrics();
        assert_eq!(http.requests_total, 3);
        assert_eq!(http.responses_4xx_total, 1);
        assert_eq!(http.responses_5xx_total, 1);
        assert_eq!(http.in_flight, 0);
        assert_eq!(http.latency_ms_sum, 38);
        assert_eq!(http.latency_ms_max, 25);
    }

    #[test]
    fn metrics_track_persistence_lock_and_sse_counters() {
        let metrics = Metrics::default();
        metrics.record_persist_success(Duration::from_millis(12), 1_700_000_000_000);
        metrics.record_persist_failure(Duration::from_millis(7), 1_700_000_001_000);
        metrics.record_world_lock_wait(Duration::from_millis(4));
        metrics.record_world_lock_wait(Duration::from_millis(9));
        metrics.record_sse_connection();
        metrics.record_broadcast();
        metrics.record_client_error();
        metrics.record_client_error_rate_limited();
        let persist = metrics.persistence_metrics(42, "postgres");
        assert_eq!(persist.store, "postgres");
        assert_eq!(persist.last_saved_revision, 42);
        assert_eq!(persist.save_success_total, 1);
        assert_eq!(persist.save_failure_total, 1);
        assert_eq!(persist.last_save_duration_ms, 7);
        assert_eq!(persist.last_save_success_ms, Some(1_700_000_000_000));
        assert_eq!(persist.last_save_failure_ms, Some(1_700_000_001_000));
        assert_eq!(persist.world_lock_wait_ms_last, 9);
        assert_eq!(persist.world_lock_wait_ms_max, 9);
        let sse = metrics.sse_metrics(2);
        assert_eq!(sse.subscribers, 2);
        assert_eq!(sse.connections_total, 1);
        assert_eq!(sse.events_broadcast_total, 1);
        let client_errors = metrics.client_error_metrics();
        assert_eq!(client_errors.accepted_total, 1);
        assert_eq!(client_errors.rate_limited_total, 1);
    }

    #[test]
    fn client_error_rate_limit_resets_per_window() {
        let observability = Observability::new(1);
        assert!(observability.allow_client_error(1_000, 2, 100));
        assert!(observability.allow_client_error(1_050, 2, 100));
        assert!(!observability.allow_client_error(1_099, 2, 100));
        assert!(observability.allow_client_error(1_100, 2, 100));
        assert!(observability.allow_client_error(1_150, 2, 100));
        assert!(!observability.allow_client_error(1_199, 2, 100));
        assert!(!observability.allow_client_error(1_200, 0, 100));
    }

    #[test]
    fn sanitize_client_error_truncates_strips_controls_and_query() {
        let long_message = format!(
            "\u{1}hello\n{}",
            "x".repeat(CLIENT_ERROR_MESSAGE_CHARS + 50)
        );
        let long_stack = format!("stack\n{}", "y".repeat(CLIENT_ERROR_STACK_CHARS + 50));
        let report = ClientErrorReport {
            message: long_message,
            stack: Some(long_stack),
            component_stack: Some("  at Component  ".to_string()),
            path: Some("/market?code=SECRET#fragment".to_string()),
        };
        let sanitized = sanitize_client_error(&report).expect("valid report");
        assert_eq!(
            sanitized.message.chars().count(),
            CLIENT_ERROR_MESSAGE_CHARS
        );
        assert!(!sanitized.message.contains('\n'));
        assert_eq!(
            sanitized.stack.unwrap().chars().count(),
            CLIENT_ERROR_STACK_CHARS
        );
        assert_eq!(
            sanitized.component_stack.as_deref(),
            Some("  at Component  ")
        );
        assert_eq!(sanitized.path.as_deref(), Some("/market"));
    }

    #[test]
    fn sanitize_client_error_rejects_empty_message_and_redacts_code_paths() {
        let empty = ClientErrorReport {
            message: " \n\t ".to_string(),
            stack: None,
            component_stack: None,
            path: None,
        };
        assert!(sanitize_client_error(&empty).is_err());
        let report = ClientErrorReport {
            message: "boom".to_string(),
            stack: None,
            component_stack: None,
            path: Some("/api/codes/SECRET-VOUCHER?token=SECRET".to_string()),
        };
        let sanitized = sanitize_client_error(&report).expect("valid report");
        assert_eq!(sanitized.path.as_deref(), Some("/api/codes/<redacted>"));
    }
}
