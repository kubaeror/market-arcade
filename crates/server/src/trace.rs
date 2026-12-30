//! Request tracing, correlation and access-log helpers that keep secrets out
//! of logs.
//!
//! The access log logs the normalized route template (or a redacted
//! path for unmatched requests), never the query string, request headers,
//! cookies, bodies, operator keys or voucher codes.

use axum::http::{HeaderMap, Request};
use tracing::Span;
use tracing_subscriber::EnvFilter;

pub use crate::runtime::trace_util::{
    MAX_LOGGED_PATH_LEN, MAX_REQUEST_ID_LEN, REQUEST_ID_HEADER, access_path_template,
    generate_request_id, is_valid_request_id, redact_uri, sanitize_path_for_log,
};

/// Environment variable selecting the log output format (`human` or `json`).
pub const LOG_FORMAT_ENV: &str = "LOG_FORMAT";

/// Log output format selected by `LOG_FORMAT` (default `human`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    /// Current human-readable `tracing_subscriber::fmt` output.
    Human,
    /// Structured newline-delimited JSON logs.
    Json,
}

impl LogFormat {
    /// Parses `LOG_FORMAT` case-insensitively; unknown values fall back to
    /// [`LogFormat::Human`].
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("json") => Self::Json,
            _ => Self::Human,
        }
    }

    /// Reads the configured log format from `LOG_FORMAT`.
    #[must_use]
    pub fn from_env() -> Self {
        Self::parse(std::env::var(LOG_FORMAT_ENV).ok().as_deref())
    }
}

/// Installs the global tracing subscriber using `RUST_LOG` and `LOG_FORMAT`.
///
/// The default human-readable format is unchanged; `LOG_FORMAT=json` emits
/// structured JSON log lines (including span fields such as `request_id`).
pub fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    match LogFormat::from_env() {
        LogFormat::Json => tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .with_target(false)
            .with_current_span(true)
            .with_span_list(false)
            .init(),
        LogFormat::Human => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .init(),
    }
}

/// Returns the incoming `x-request-id` when it is syntactically safe.
#[must_use]
pub fn request_id_from_headers(headers: &HeaderMap) -> Option<String> {
    headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_request_id(value))
        .map(ToOwned::to_owned)
}

/// Builds the request span used by the server's `TraceLayer`, with sensitive
/// operator revoke paths redacted. The live server uses
/// [`crate::observability::observe_request`], which adds `request_id` and the
/// access log.
pub fn request_span<B>(request: &Request<B>) -> Span {
    let method = request.method();
    let uri = redact_uri(&request.uri().to_string());
    tracing::debug_span!("request", %method, %uri, version = ?request.version())
}

#[cfg(test)]
mod tests;
