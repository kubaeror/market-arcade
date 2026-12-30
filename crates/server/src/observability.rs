//! Structured request observability: access logging with request IDs,
//! bounded in-process HTTP/SSE/client-error metrics and client error report
//! rate limiting/sanitization.

mod middleware;
#[cfg(test)]
mod tests;

pub use crate::runtime::observability::{
    CLIENT_ERROR_MESSAGE_CHARS, CLIENT_ERROR_STACK_CHARS, ClientErrorMetrics, ClientErrorReport,
    EconomyTickLatencyMetrics, HttpMetrics, Metrics, Observability, SanitizedClientError,
    SseMetrics, TickPerfMetrics, TickPerfMetricsSnapshot, sanitize_client_error,
};
pub use middleware::observe_request;
