//! Runtime abuse-protection limits: bounded rate limiters, operator-auth
//! failure throttling and SSE subscriber caps.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

/// Runtime hardening limits shared by the runtime state and server config.
#[derive(Debug, Clone)]
pub struct HardeningLimitsConfig {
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

impl Default for HardeningLimitsConfig {
    fn default() -> Self {
        Self {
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

impl HardeningLimitsConfig {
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

/// Shared hardening state stored in the runtime state.
#[derive(Debug)]
pub struct HardeningState {
    /// Effective hardening limits configuration.
    pub config: HardeningLimitsConfig,
    mutation_limiter: FixedWindowLimiter,
    read_limiter: FixedWindowLimiter,
    operator_client_failures: FixedWindowLimiter,
    operator_global_failures: FixedWindowLimiter,
    sse_subscribers: AtomicUsize,
}

impl HardeningState {
    /// Builds limiter state from configuration.
    #[must_use]
    pub fn new(config: HardeningLimitsConfig) -> Self {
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
