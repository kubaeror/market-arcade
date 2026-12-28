//! Runtime abuse protection: request timeouts, bounded in-memory rate limits,
//! operator-auth failure throttling and SSE subscriber caps.
//!
//! All limiters are deliberately small, dependency-free and bounded in memory:
//! per-key fixed windows are stored in a map capped at
//! [`MAX_LIMITER_KEYS`] entries (expired entries are pruned and the oldest
//! entry is evicted when the map is full). This is defense-in-depth for a
//! deliberately private single-instance deployment; Caddy/network controls
//! remain the primary edge protection.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, OriginalUri, Request, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tracing::warn;

use crate::error::ApiError;
use crate::state::{AppState, now_ms};

/// Default signed-session cookie lifetime in hours (7 days).
pub const DEFAULT_SESSION_MAX_AGE_HOURS: u64 = 168;
/// Default request timeout for non-SSE API requests (seconds).
pub const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 30;
/// Default mutating-request budget per client per window.
pub const DEFAULT_MUTATIONS_PER_MINUTE: u32 = 120;
/// Default read-request budget per client per window (generous; protects
/// expensive public read models from accidental/client loops).
pub const DEFAULT_READS_PER_MINUTE: u32 = 1_200;
/// Default failed operator-auth attempts allowed per client per window.
pub const DEFAULT_OPERATOR_AUTH_MAX_FAILURES: u32 = 10;
/// Default failed operator-auth attempts allowed across all clients per window.
pub const DEFAULT_OPERATOR_AUTH_GLOBAL_MAX_FAILURES: u32 = 50;
/// Default operator-auth failure window (seconds).
pub const DEFAULT_OPERATOR_AUTH_WINDOW_SECS: u64 = 300;
/// Default concurrent `/api/events` SSE subscribers.
pub const DEFAULT_SSE_MAX_SUBSCRIBERS: usize = 64;

/// Maximum keys retained by each rate-limit map.
pub const MAX_LIMITER_KEYS: usize = 4_096;

/// Runtime hardening knobs shared by the server and bootstrap.
#[derive(Debug, Clone)]
pub struct HardeningConfig {
    /// Trust `X-Forwarded-For`/`X-Forwarded-Proto` from an edge proxy.
    pub trust_proxy_headers: bool,
    /// Signed session cookie maximum age in seconds.
    pub session_max_age_secs: u64,
    /// Per-request API timeout (`None` disables it; SSE is always exempt).
    pub request_timeout: Option<Duration>,
    /// Mutating requests allowed per client per window.
    pub mutation_rate_limit_per_minute: u32,
    /// Read requests allowed per client per window.
    pub read_rate_limit_per_minute: u32,
    /// Fixed 60s window for mutation/read request limits.
    pub mutation_rate_limit_window: Duration,
    /// Failed operator-auth attempts allowed per client per window.
    pub operator_auth_max_failures: u32,
    /// Failed operator-auth attempts allowed globally per window.
    pub operator_auth_global_max_failures: u32,
    /// Operator-auth failure window.
    pub operator_auth_window: Duration,
    /// Maximum concurrent SSE subscribers.
    pub sse_max_subscribers: usize,
}

impl Default for HardeningConfig {
    fn default() -> Self {
        Self {
            trust_proxy_headers: true,
            session_max_age_secs: DEFAULT_SESSION_MAX_AGE_HOURS.saturating_mul(3_600),
            request_timeout: Some(Duration::from_secs(DEFAULT_REQUEST_TIMEOUT_SECS)),
            mutation_rate_limit_per_minute: DEFAULT_MUTATIONS_PER_MINUTE,
            read_rate_limit_per_minute: DEFAULT_READS_PER_MINUTE,
            mutation_rate_limit_window: Duration::from_secs(60),
            operator_auth_max_failures: DEFAULT_OPERATOR_AUTH_MAX_FAILURES,
            operator_auth_global_max_failures: DEFAULT_OPERATOR_AUTH_GLOBAL_MAX_FAILURES,
            operator_auth_window: Duration::from_secs(DEFAULT_OPERATOR_AUTH_WINDOW_SECS),
            sse_max_subscribers: DEFAULT_SSE_MAX_SUBSCRIBERS,
        }
    }
}

impl HardeningConfig {
    /// Configuration for in-memory test apps: production defaults with very
    /// high request budgets so existing API/E2E suites cannot trip abuse
    /// limits, while separate tests override individual fields.
    #[must_use]
    pub fn permissive_for_tests() -> Self {
        Self {
            mutation_rate_limit_per_minute: u32::MAX,
            read_rate_limit_per_minute: u32::MAX,
            operator_auth_max_failures: u32::MAX,
            operator_auth_global_max_failures: u32::MAX,
            sse_max_subscribers: 1_024,
            ..Self::default()
        }
    }
}

/// Result of checking a rate-limit window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitDecision {
    /// Whether the action is allowed.
    pub allowed: bool,
    /// Suggested `Retry-After` seconds when denied (`0` when allowed).
    pub retry_after_secs: u64,
}

impl LimitDecision {
    /// Allowed decision.
    #[must_use]
    pub const fn allowed() -> Self {
        Self {
            allowed: true,
            retry_after_secs: 0,
        }
    }

    /// Denied decision with a minimum one-second retry delay.
    #[must_use]
    pub const fn denied(retry_after_secs: u64) -> Self {
        let retry_after_secs = if retry_after_secs < 1 {
            1
        } else {
            retry_after_secs
        };
        Self {
            allowed: false,
            retry_after_secs,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct WindowEntry {
    window_start_ms: i64,
    count: u32,
}

/// Result of recording a failure, including whether this call first crossed
/// the throttle threshold (used to avoid repeated denial log spam).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailureDecision {
    /// Allow/deny + Retry-After decision.
    pub decision: LimitDecision,
    /// `true` only on the transition from allowed to throttled in this window.
    pub newly_throttled: bool,
}

/// Outcome of a failed operator-auth attempt for logs/response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperatorFailureOutcome {
    /// Combined per-client and global decision.
    pub decision: LimitDecision,
    /// `true` when this attempt first crossed either failure budget.
    pub newly_throttled: bool,
}

/// Bounded per-key fixed-window limiter with deterministic time input.
#[derive(Debug)]
pub struct FixedWindowLimiter {
    limit: u32,
    window_ms: i64,
    max_keys: usize,
    entries: Mutex<HashMap<String, WindowEntry>>,
}

impl FixedWindowLimiter {
    /// Creates a limiter with the given limit/window and maximum key count.
    #[must_use]
    pub fn new(limit: u32, window: Duration, max_keys: usize) -> Self {
        let window_ms = i64::try_from(window.as_millis()).unwrap_or(i64::MAX).max(1);
        Self {
            limit,
            window_ms,
            max_keys: max_keys.max(1),
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn lock_entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, WindowEntry>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn retry_after(window_start_ms: i64, window_ms: i64, now_ms: i64) -> u64 {
        let end = window_start_ms.saturating_add(window_ms);
        let remaining_ms = end.saturating_sub(now_ms).max(1);
        let seconds = remaining_ms.saturating_add(999) / 1_000;
        u64::try_from(seconds.max(1)).unwrap_or(1)
    }

    fn evict_if_needed(
        map: &mut HashMap<String, WindowEntry>,
        now_ms: i64,
        window_ms: i64,
        max_keys: usize,
    ) {
        if map.len() < max_keys {
            return;
        }
        map.retain(|_, entry| now_ms < entry.window_start_ms.saturating_add(window_ms));
        while map.len() >= max_keys {
            let Some(oldest_key) = map
                .iter()
                .min_by_key(|(key, entry)| (entry.window_start_ms, *key))
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            map.remove(&oldest_key);
        }
    }

    fn fresh_window_if_needed(entry: &mut WindowEntry, now_ms: i64, window_ms: i64) {
        let expired = now_ms < entry.window_start_ms
            || now_ms >= entry.window_start_ms.saturating_add(window_ms);
        if expired {
            entry.window_start_ms = now_ms;
            entry.count = 0;
        }
    }

    /// Counts one attempt and allows it while the window has remaining budget.
    #[must_use]
    pub fn try_acquire(&self, key: &str, now_ms: i64) -> LimitDecision {
        let mut entries = self.lock_entries();
        if !entries.contains_key(key) {
            Self::evict_if_needed(&mut entries, now_ms, self.window_ms, self.max_keys);
        }
        let entry = entries.entry(key.to_string()).or_insert(WindowEntry {
            window_start_ms: now_ms,
            count: 0,
        });
        Self::fresh_window_if_needed(entry, now_ms, self.window_ms);
        if entry.count >= self.limit {
            return LimitDecision::denied(Self::retry_after(
                entry.window_start_ms,
                self.window_ms,
                now_ms,
            ));
        }
        entry.count = entry.count.saturating_add(1);
        LimitDecision::allowed()
    }

    /// Counts one failure. The first `limit` failures are allowed (returned so
    /// callers can send their normal auth error); further failures are denied
    /// until the window expires. Marks whether this call first crossed the
    /// threshold.
    #[must_use]
    pub fn record_failure_detailed(&self, key: &str, now_ms: i64) -> FailureDecision {
        let mut entries = self.lock_entries();
        if !entries.contains_key(key) {
            Self::evict_if_needed(&mut entries, now_ms, self.window_ms, self.max_keys);
        }
        let entry = entries.entry(key.to_string()).or_insert(WindowEntry {
            window_start_ms: now_ms,
            count: 0,
        });
        Self::fresh_window_if_needed(entry, now_ms, self.window_ms);
        entry.count = entry.count.saturating_add(1);
        if entry.count > self.limit {
            return FailureDecision {
                decision: LimitDecision::denied(Self::retry_after(
                    entry.window_start_ms,
                    self.window_ms,
                    now_ms,
                )),
                newly_throttled: entry.count == self.limit.saturating_add(1),
            };
        }
        FailureDecision {
            decision: LimitDecision::allowed(),
            newly_throttled: false,
        }
    }

    /// Counts one failure and returns the combined decision (see
    /// [`Self::record_failure_detailed`] for transition info).
    #[must_use]
    pub fn record_failure(&self, key: &str, now_ms: i64) -> LimitDecision {
        self.record_failure_detailed(key, now_ms).decision
    }

    /// Clears a key's failure history (used on successful auth).
    pub fn reset(&self, key: &str) {
        self.lock_entries().remove(key);
    }
}

/// Shared hardening state stored in [`AppState`].
#[derive(Debug)]
pub struct HardeningState {
    /// Effective hardening configuration.
    pub config: HardeningConfig,
    mutation_limiter: FixedWindowLimiter,
    read_limiter: FixedWindowLimiter,
    operator_client_failures: FixedWindowLimiter,
    operator_global_failures: FixedWindowLimiter,
    sse_subscribers: AtomicUsize,
}

impl HardeningState {
    /// Builds limiter state from configuration.
    #[must_use]
    pub fn new(config: HardeningConfig) -> Self {
        let mutation_limiter = FixedWindowLimiter::new(
            config.mutation_rate_limit_per_minute.max(1),
            config.mutation_rate_limit_window,
            MAX_LIMITER_KEYS,
        );
        let read_limiter = FixedWindowLimiter::new(
            config.read_rate_limit_per_minute.max(1),
            config.mutation_rate_limit_window,
            MAX_LIMITER_KEYS,
        );
        let operator_client_failures = FixedWindowLimiter::new(
            config.operator_auth_max_failures.max(1),
            config.operator_auth_window,
            MAX_LIMITER_KEYS,
        );
        let operator_global_failures = FixedWindowLimiter::new(
            config.operator_auth_global_max_failures.max(1),
            config.operator_auth_window,
            1,
        );
        Self {
            config,
            mutation_limiter,
            read_limiter,
            operator_client_failures,
            operator_global_failures,
            sse_subscribers: AtomicUsize::new(0),
        }
    }

    /// Checks and counts a mutating request for `client`.
    #[must_use]
    pub fn check_mutation(&self, client: &str, now_ms: i64) -> LimitDecision {
        self.mutation_limiter.try_acquire(client, now_ms)
    }

    /// Checks and counts a read request for `client`.
    #[must_use]
    pub fn check_read(&self, client: &str, now_ms: i64) -> LimitDecision {
        self.read_limiter.try_acquire(client, now_ms)
    }

    /// Records a failed operator-auth attempt for `client` and globally,
    /// returning transition info so repeated throttled attempts do not emit a
    /// warning on every request.
    #[must_use]
    pub fn record_operator_failure_outcome(
        &self,
        client: &str,
        now_ms: i64,
    ) -> OperatorFailureOutcome {
        let client_outcome = self
            .operator_client_failures
            .record_failure_detailed(client, now_ms);
        let global_outcome = self
            .operator_global_failures
            .record_failure_detailed("global", now_ms);
        let client_decision = client_outcome.decision;
        let global_decision = global_outcome.decision;
        if client_decision.allowed && global_decision.allowed {
            return OperatorFailureOutcome {
                decision: LimitDecision::allowed(),
                newly_throttled: false,
            };
        }
        let retry_after_secs = if client_decision.allowed {
            global_decision.retry_after_secs
        } else if global_decision.allowed {
            client_decision.retry_after_secs
        } else {
            client_decision
                .retry_after_secs
                .max(global_decision.retry_after_secs)
        };
        let newly_throttled = (!client_decision.allowed && client_outcome.newly_throttled)
            || (!global_decision.allowed && global_outcome.newly_throttled);
        OperatorFailureOutcome {
            decision: LimitDecision::denied(retry_after_secs),
            newly_throttled,
        }
    }

    /// Records a failed operator-auth attempt for `client` and globally.
    #[must_use]
    pub fn record_operator_failure(&self, client: &str, now_ms: i64) -> LimitDecision {
        self.record_operator_failure_outcome(client, now_ms)
            .decision
    }

    /// Clears per-client operator-auth failures after a valid key.
    pub fn reset_operator_failures(&self, client: &str) {
        self.operator_client_failures.reset(client);
    }

    /// Attempts to reserve an SSE subscriber slot.
    pub fn try_acquire_sse(self: &Arc<Self>) -> Option<SsePermit> {
        let max = self.config.sse_max_subscribers.max(1);
        let mut current = self.sse_subscribers.load(Ordering::SeqCst);
        loop {
            if current >= max {
                return None;
            }
            match self.sse_subscribers.compare_exchange(
                current,
                current.saturating_add(1),
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => {
                    return Some(SsePermit {
                        state: Arc::clone(self),
                    });
                }
                Err(actual) => current = actual,
            }
        }
    }

    /// Number of currently active SSE subscribers.
    #[must_use]
    pub fn active_sse_subscribers(&self) -> usize {
        self.sse_subscribers.load(Ordering::SeqCst)
    }
}

/// RAII permit for one active SSE subscriber; decrements on drop/disconnect.
#[derive(Debug)]
pub struct SsePermit {
    state: Arc<HardeningState>,
}

impl Drop for SsePermit {
    fn drop(&mut self) {
        self.state.sse_subscribers.fetch_sub(1, Ordering::SeqCst);
    }
}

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
            state.hardening.config.trust_proxy_headers,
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
fn is_sse_stream_path(path: &str) -> bool {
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
fn is_lazy_mutating_get_path(path: &str) -> bool {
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
    let Some(timeout) = state.hardening.config.request_timeout else {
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::extract::ConnectInfo;
    use axum::http::{Extensions, HeaderMap, HeaderValue, header};

    use super::{
        FixedWindowLimiter, HardeningConfig, HardeningState, LimitDecision, client_key,
        is_lazy_mutating_get_path, is_sse_stream_path,
    };

    #[test]
    fn mutation_limiter_allows_budget_denies_next_and_resets_window() {
        let limiter = FixedWindowLimiter::new(2, Duration::from_secs(60), 16);
        assert_eq!(limiter.try_acquire("a", 1_000), LimitDecision::allowed());
        assert_eq!(limiter.try_acquire("a", 2_000), LimitDecision::allowed());
        let denied = limiter.try_acquire("a", 3_000);
        assert!(!denied.allowed);
        assert_eq!(denied.retry_after_secs, 58);
        assert_eq!(limiter.try_acquire("b", 3_000), LimitDecision::allowed());
        // Window started at 1_000ms and expires at 61_000ms.
        assert_eq!(limiter.try_acquire("a", 61_000), LimitDecision::allowed());
    }

    #[test]
    fn failure_limiter_allows_initial_failures_then_throttles_until_expiry() {
        let limiter = FixedWindowLimiter::new(2, Duration::from_secs(60), 16);
        assert_eq!(limiter.record_failure("a", 1_000), LimitDecision::allowed());
        assert_eq!(limiter.record_failure("a", 2_000), LimitDecision::allowed());
        let denied = limiter.record_failure("a", 3_000);
        assert!(!denied.allowed);
        assert_eq!(denied.retry_after_secs, 58);
        let still_denied = limiter.record_failure("a", 10_000);
        assert!(!still_denied.allowed);
        assert_eq!(still_denied.retry_after_secs, 51);
        assert_eq!(
            limiter.record_failure("a", 61_000),
            LimitDecision::allowed()
        );
    }

    #[test]
    fn failure_reset_clears_client_history() {
        let limiter = FixedWindowLimiter::new(1, Duration::from_secs(60), 16);
        assert_eq!(limiter.record_failure("a", 1_000), LimitDecision::allowed());
        assert!(!limiter.record_failure("a", 2_000).allowed);
        limiter.reset("a");
        assert_eq!(limiter.record_failure("a", 3_000), LimitDecision::allowed());
    }

    #[test]
    fn limiter_evicts_oldest_key_when_bounded_capacity_is_full() {
        let limiter = FixedWindowLimiter::new(1, Duration::from_secs(60), 2);
        assert_eq!(limiter.try_acquire("a", 1_000), LimitDecision::allowed());
        assert_eq!(limiter.try_acquire("b", 2_000), LimitDecision::allowed());
        assert_eq!(limiter.try_acquire("c", 3_000), LimitDecision::allowed());
        // "a" was the oldest entry and got evicted, so it has a fresh budget.
        assert_eq!(limiter.try_acquire("a", 4_000), LimitDecision::allowed());
    }

    #[test]
    fn operator_failures_combine_client_and_global_throttles() {
        let mut config = HardeningConfig::permissive_for_tests();
        config.operator_auth_max_failures = 1;
        config.operator_auth_global_max_failures = 2;
        config.operator_auth_window = Duration::from_secs(60);
        let state = HardeningState::new(config);
        assert_eq!(
            state.record_operator_failure("a", 1_000),
            LimitDecision::allowed()
        );
        let second = state.record_operator_failure("b", 2_000);
        assert_eq!(second, LimitDecision::allowed());
        // Client "b" exhausts its own budget; client "c" hits the global cap.
        let client_denied = state.record_operator_failure("b", 3_000);
        assert!(!client_denied.allowed);
        let global_denied = state.record_operator_failure("c", 3_000);
        assert!(!global_denied.allowed);
        // Resetting client "a" does not reset the global failure window.
        state.reset_operator_failures("a");
        assert!(!state.record_operator_failure("a", 4_000).allowed);
    }

    #[test]
    fn client_key_uses_rightmost_forwarded_ip_only_when_trusted() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HeaderName::from_static("x-forwarded-for"),
            HeaderValue::from_static("198.51.100.7, 203.0.113.9"),
        );
        let mut extensions = Extensions::new();
        extensions.insert(ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            8080,
        ))));
        // Rightmost entry is the address appended by the nearest edge proxy;
        // a client-supplied leftmost value cannot override it.
        assert_eq!(client_key(true, &headers, &extensions), "203.0.113.9");
        assert_eq!(client_key(false, &headers, &extensions), "127.0.0.1");

        headers.insert(
            header::HeaderName::from_static("x-forwarded-for"),
            HeaderValue::from_static(" 2001:db8::1 "),
        );
        assert_eq!(client_key(true, &headers, &extensions), "2001:db8::1");

        headers.insert(
            header::HeaderName::from_static("x-forwarded-for"),
            HeaderValue::from_static("203.0.113.9, not-an-ip"),
        );
        assert_eq!(client_key(true, &headers, &extensions), "127.0.0.1");
        headers.insert(
            header::HeaderName::from_static("x-forwarded-for"),
            HeaderValue::from_static(""),
        );
        assert_eq!(client_key(true, &headers, &extensions), "127.0.0.1");
        assert_eq!(
            client_key(true, &HeaderMap::new(), &Extensions::new()),
            "unknown"
        );
    }

    #[test]
    fn failure_outcome_marks_only_first_throttled_attempt() {
        let mut config = HardeningConfig::permissive_for_tests();
        config.operator_auth_max_failures = 1;
        config.operator_auth_global_max_failures = 10;
        config.operator_auth_window = Duration::from_secs(60);
        let state = HardeningState::new(config);
        let first = state.record_operator_failure_outcome("a", 1_000);
        assert!(first.decision.allowed);
        assert!(!first.newly_throttled);
        let throttled = state.record_operator_failure_outcome("a", 2_000);
        assert!(!throttled.decision.allowed);
        assert!(throttled.newly_throttled);
        let repeat = state.record_operator_failure_outcome("a", 3_000);
        assert!(!repeat.decision.allowed);
        assert!(!repeat.newly_throttled);
    }

    #[test]
    fn read_limiter_is_separate_from_mutation_budget() {
        let mut config = HardeningConfig::permissive_for_tests();
        config.read_rate_limit_per_minute = 1;
        config.mutation_rate_limit_per_minute = 1;
        config.mutation_rate_limit_window = Duration::from_secs(60);
        let state = HardeningState::new(config);
        assert!(state.check_read("a", 1_000).allowed);
        assert!(!state.check_read("a", 2_000).allowed);
        assert!(state.check_mutation("a", 2_000).allowed);
        assert!(!state.check_mutation("a", 3_000).allowed);
    }

    #[test]
    fn lazy_mutating_get_path_matches_only_pedigree() {
        assert!(is_lazy_mutating_get_path("/api/items/inst_1/pedigree"));
        assert!(is_lazy_mutating_get_path("/items/inst_1/pedigree"));
        assert!(!is_lazy_mutating_get_path("/api/items/inst_1/pedigree/"));
        assert!(!is_lazy_mutating_get_path("/api/items//pedigree"));
        assert!(!is_lazy_mutating_get_path(
            "/api/items/inst_1/stickers/apply"
        ));
        assert!(!is_lazy_mutating_get_path("/api/world/status"));
    }

    #[test]
    fn sse_path_matcher_covers_events_and_book_stream_only() {
        assert!(is_sse_stream_path("/api/events"));
        assert!(is_sse_stream_path("/events"));
        assert!(is_sse_stream_path(
            "/api/market/items/sticker-34_stack/book/stream"
        ));
        assert!(is_sse_stream_path("/market/items/sku/book/stream"));
        assert!(!is_sse_stream_path("/api/market/items//book/stream"));
        assert!(!is_sse_stream_path(
            "/api/market/items/sku/book/stream/extra"
        ));
        assert!(!is_sse_stream_path("/api/market/items/sku/book"));
        assert!(!is_sse_stream_path("/api/world/status"));
    }

    #[test]
    fn sse_permits_are_capped_and_released_on_drop() {
        let mut config = HardeningConfig::permissive_for_tests();
        config.sse_max_subscribers = 2;
        let state = std::sync::Arc::new(HardeningState::new(config));
        let first = state.try_acquire_sse().expect("first subscriber");
        assert_eq!(state.active_sse_subscribers(), 1);
        let second = state.try_acquire_sse().expect("second subscriber");
        assert_eq!(state.active_sse_subscribers(), 2);
        assert!(state.try_acquire_sse().is_none());
        drop(first);
        assert_eq!(state.active_sse_subscribers(), 1);
        let replacement = state.try_acquire_sse().expect("slot after drop");
        assert_eq!(state.active_sse_subscribers(), 2);
        drop(second);
        drop(replacement);
        assert_eq!(state.active_sse_subscribers(), 0);
    }

    #[test]
    fn permissive_test_config_keeps_production_lifetimes_but_high_budgets() {
        let config = HardeningConfig::permissive_for_tests();
        assert_eq!(config.session_max_age_secs, 168 * 3_600);
        assert!(config.trust_proxy_headers);
        assert_eq!(config.mutation_rate_limit_per_minute, u32::MAX);
        assert_eq!(config.read_rate_limit_per_minute, u32::MAX);
        assert_eq!(config.operator_auth_max_failures, u32::MAX);
        assert_eq!(config.sse_max_subscribers, 1_024);
    }
}
