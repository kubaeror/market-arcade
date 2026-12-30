//! Runtime abuse protection facade: request timeouts, bounded in-memory rate
//! limits, operator-auth failure throttling and SSE subscriber caps.
//!
//! All limiters are deliberately small, dependency-free and bounded in memory:
//! per-key fixed windows are stored in a map capped at
//! [`MAX_LIMITER_KEYS`] entries (expired entries are pruned and the oldest
//! entry is evicted when the map is full). This is defense-in-depth for a
//! deliberately private single-instance deployment; Caddy/network controls
//! remain the primary edge protection.

mod config;
mod middleware;
#[cfg(test)]
mod tests;

pub use crate::runtime::hardening::{
    DEFAULT_MUTATIONS_PER_MINUTE, DEFAULT_OPERATOR_AUTH_GLOBAL_MAX_FAILURES,
    DEFAULT_OPERATOR_AUTH_MAX_FAILURES, DEFAULT_OPERATOR_AUTH_WINDOW_SECS,
    DEFAULT_READS_PER_MINUTE, DEFAULT_REQUEST_TIMEOUT_SECS, DEFAULT_SESSION_MAX_AGE_HOURS,
    DEFAULT_SSE_MAX_SUBSCRIBERS, FailureDecision, FixedWindowLimiter, HardeningLimitsConfig,
    HardeningState, LimitDecision, MAX_LIMITER_KEYS, OperatorFailureOutcome, SsePermit,
};
pub use config::HardeningConfig;
pub use middleware::{apply_hardening_layers, client_key, rate_limit_requests, request_timeout};
#[cfg(test)]
pub(crate) use middleware::{is_lazy_mutating_get_path, is_sse_stream_path};
