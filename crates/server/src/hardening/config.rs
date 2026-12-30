//! Server hardening configuration (environment-driven knobs and defaults).

use std::ops::{Deref, DerefMut};
use std::time::Duration;

use crate::runtime::hardening::{
    DEFAULT_REQUEST_TIMEOUT_SECS, DEFAULT_SESSION_MAX_AGE_HOURS, HardeningLimitsConfig,
};

/// Effective hardening configuration shared by the server and bootstrap.
#[derive(Debug, Clone)]
pub struct HardeningConfig {
    /// Trust `X-Forwarded-For`/`X-Forwarded-Proto` from an edge proxy.
    pub trust_proxy_headers: bool,
    /// Signed session cookie maximum age in seconds.
    pub session_max_age_secs: u64,
    /// Per-request API timeout (`None` disables it; SSE is always exempt).
    pub request_timeout: Option<Duration>,
    /// Runtime rate-limit, operator-auth and SSE limits.
    pub limits: HardeningLimitsConfig,
}

impl Default for HardeningConfig {
    fn default() -> Self {
        Self {
            trust_proxy_headers: true,
            session_max_age_secs: DEFAULT_SESSION_MAX_AGE_HOURS.saturating_mul(3_600),
            request_timeout: Some(Duration::from_secs(DEFAULT_REQUEST_TIMEOUT_SECS)),
            limits: HardeningLimitsConfig::default(),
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
            limits: HardeningLimitsConfig::permissive_for_tests(),
            ..Self::default()
        }
    }
}

impl Deref for HardeningConfig {
    type Target = HardeningLimitsConfig;

    fn deref(&self) -> &Self::Target {
        &self.limits
    }
}

impl DerefMut for HardeningConfig {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.limits
    }
}
