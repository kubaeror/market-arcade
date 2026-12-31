//! Runtime observability core: metrics counters, client-error sanitization and
//! transport-neutral metrics DTOs.

pub mod client_errors;
pub mod counters;
pub mod types;

pub use client_errors::{
    CLIENT_ERROR_MESSAGE_CHARS, CLIENT_ERROR_STACK_CHARS, SanitizedClientError,
    sanitize_client_error,
};
pub use counters::{Metrics, Observability, TickPerfMetrics, TickPerfMetricsSnapshot};
pub use types::{
    ClientErrorMetrics, ClientErrorReport, EconomyTickLatencyMetrics, HttpMetrics, SseMetrics,
};
