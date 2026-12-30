//! Transport-neutral observability and metrics DTO types.

use serde::{Deserialize, Serialize};

/// Bounded HTTP request counters/latency recorded by the access middleware.
#[derive(Debug, Clone, Serialize)]
pub struct HttpMetrics {
    /// Requests started since process start (includes the current scrape).
    pub requests_total: u64,
    /// Completed responses with a 4xx status.
    pub responses_4xx_total: u64,
    /// Completed responses with a 5xx status.
    pub responses_5xx_total: u64,
    /// Requests currently in flight (includes the current scrape while it runs).
    pub in_flight: u64,
    /// Sum of completed request latencies in milliseconds.
    pub latency_ms_sum: u64,
    /// Maximum completed request latency in milliseconds.
    pub latency_ms_max: u64,
}

/// SSE connection/broadcast counters.
#[derive(Debug, Clone, Serialize)]
pub struct SseMetrics {
    /// Currently connected `/api/events` receivers (from the SSE hub).
    pub subscribers: usize,
    /// Total `/api/events` connections accepted since process start (from the SSE hub).
    pub connections_total: u64,
    /// Total `resync_required` events emitted (eviction/lag/epoch mismatch).
    pub resyncs_total: u64,
    /// Total replayed events sent to reconnecting clients.
    pub replayed_events_total: u64,
    /// Buffered coalescible events merged for live subscribers.
    pub coalesced_events_total: u64,
    /// Broadcast events emitted since process start.
    pub events_broadcast_total: u64,
}

/// Client error report endpoint counters.
#[derive(Debug, Clone, Serialize)]
pub struct ClientErrorMetrics {
    /// Accepted `POST /api/client-errors` reports.
    pub accepted_total: u64,
    /// Reports rejected by the per-process rate limit.
    pub rate_limited_total: u64,
}

/// Sanitized request body for `POST /api/client-errors`.
#[derive(Debug, Clone, Deserialize)]
pub struct ClientErrorReport {
    /// Error message (required; truncated server-side).
    pub message: String,
    /// Optional stack trace (truncated server-side).
    #[serde(default)]
    pub stack: Option<String>,
    /// Optional React component stack (truncated server-side).
    #[serde(default, alias = "componentStack")]
    pub component_stack: Option<String>,
    /// Optional page path (query/fragment stripped server-side).
    #[serde(default)]
    pub path: Option<String>,
}

/// Tick latency counters.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct EconomyTickLatencyMetrics {
    /// Tick batches processed.
    pub batches_total: u64,
    /// Ticks processed across whole ticker passes.
    pub ticks_total: u64,
    /// Last whole-pass duration in ms.
    pub last_ms: u64,
    /// Maximum whole-pass duration in ms.
    pub max_ms: u64,
    /// Sum of whole-pass durations in ms.
    pub latency_ms_sum: u64,
}
