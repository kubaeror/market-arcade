//! Runtime hardening core: bounded rate limiters, operator-auth failure
//! throttling and SSE subscriber permits.

pub mod limits;

pub use limits::{
    DEFAULT_MUTATIONS_PER_MINUTE, DEFAULT_OPERATOR_AUTH_GLOBAL_MAX_FAILURES,
    DEFAULT_OPERATOR_AUTH_MAX_FAILURES, DEFAULT_OPERATOR_AUTH_WINDOW_SECS,
    DEFAULT_READS_PER_MINUTE, DEFAULT_REQUEST_TIMEOUT_SECS, DEFAULT_SESSION_MAX_AGE_HOURS,
    DEFAULT_SSE_MAX_SUBSCRIBERS, FailureDecision, FixedWindowLimiter, HardeningLimitsConfig,
    HardeningState, LimitDecision, MAX_LIMITER_KEYS, OperatorFailureOutcome, SsePermit,
};
