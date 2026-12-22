//! Request tracing, correlation and access-log helpers that keep secrets out
//! of logs.
//!
//! The access log logs the normalized Axum route template (or a redacted
//! path for unmatched requests), never the query string, request headers,
//! cookies, bodies, operator keys or voucher codes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{HeaderMap, Request};
use tracing::Span;
use tracing_subscriber::EnvFilter;

/// Request/response header carrying the correlation id.
pub const REQUEST_ID_HEADER: &str = "x-request-id";
/// Maximum accepted request id length in bytes.
pub const MAX_REQUEST_ID_LEN: usize = 64;
/// Maximum logged path length in bytes (sanitized paths are ASCII).
pub const MAX_LOGGED_PATH_LEN: usize = 160;
/// Environment variable selecting the log output format (`human` or `json`).
pub const LOG_FORMAT_ENV: &str = "LOG_FORMAT";

static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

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

/// Validates a client-supplied request id: 1..=64 ASCII bytes from
/// `[A-Za-z0-9._-]`. Anything else is rejected and replaced.
#[must_use]
pub fn is_valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REQUEST_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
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

/// Generates a process-unique request id (timestamp-derived prefix plus
/// monotonic counter), always valid for [`is_valid_request_id`].
#[must_use]
pub fn generate_request_id() -> String {
    let now_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_nanos() & u128::from(u64::MAX)).ok())
        .unwrap_or(0);
    let counter = NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
    format!("{now_nanos:016x}-{counter:016x}")
}

fn sanitize_segment(segment: &str) -> String {
    segment
        .chars()
        .map(|ch| if ch.is_ascii_graphic() { ch } else { '?' })
        .take(MAX_LOGGED_PATH_LEN)
        .collect()
}

fn truncate_path(mut path: String) -> String {
    if path.len() > MAX_LOGGED_PATH_LEN {
        path.truncate(MAX_LOGGED_PATH_LEN);
        path.push_str("...");
    }
    path
}

/// Sanitizes an unmatched path for logging: strips query/fragment,
/// replaces control/non-ASCII bytes, redacts path segments following any
/// `codes` segment (voucher/operator code paths) and bounds the length.
#[must_use]
pub fn sanitize_path_for_log(raw_path: &str) -> String {
    let path = raw_path.split(['?', '#']).next().unwrap_or_default().trim();
    if path.is_empty() {
        return "/".to_string();
    }
    let mut out = String::new();
    let mut previous_was_codes = false;
    let mut first = true;
    for segment in path.split('/') {
        if first && path.starts_with('/') {
            out.push('/');
            first = false;
            previous_was_codes = false;
            continue;
        }
        first = false;
        if !out.ends_with('/') {
            out.push('/');
        }
        if previous_was_codes {
            out.push_str("<redacted>");
        } else {
            out.push_str(&sanitize_segment(segment));
        }
        previous_was_codes = segment == "codes";
    }
    if out.is_empty() {
        out.push('/');
    }
    truncate_path(out)
}

/// Returns the normalized path template used in access logs. Matched routes
/// use the Axum route template (for example
/// `/api/operator/codes/{code}/revoke` or `/api/items/{instance_id}/pedigree`,
/// which never contain concrete ids or voucher codes); unmatched paths are
/// sanitized with [`sanitize_path_for_log`]. Query strings are never included.
#[must_use]
pub fn access_path_template(raw_path: &str, matched_path: Option<&str>) -> String {
    match matched_path.map(str::trim).filter(|path| !path.is_empty()) {
        Some(template) => sanitize_template(template),
        None => sanitize_path_for_log(raw_path),
    }
}

fn sanitize_template(template: &str) -> String {
    let path = template.split(['?', '#']).next().unwrap_or(template).trim();
    let sanitized: String = path
        .chars()
        .map(|ch| if ch.is_ascii_graphic() { ch } else { '?' })
        .collect();
    truncate_path(sanitized)
}

/// Replaces the voucher code segment in operator revoke URIs with `<redacted>`.
///
/// The revoke route embeds the code in its path
/// (`/api/operator/codes/{code}/revoke`), so the default `TraceLayer` span
/// would print it whenever debug logging is enabled.
#[must_use]
pub fn redact_uri(uri: &str) -> String {
    let (path, query) = uri
        .split_once('?')
        .map_or((uri, None), |(path, query)| (path, Some(query)));
    if let Some(rest) = path.strip_prefix("/api/operator/codes/")
        && rest.ends_with("/revoke")
    {
        let mut redacted = String::from("/api/operator/codes/<redacted>/revoke");
        if let Some(query) = query {
            redacted.push('?');
            redacted.push_str(query);
        }
        return redacted;
    }
    uri.to_string()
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
mod tests {
    use super::{
        LogFormat, access_path_template, generate_request_id, is_valid_request_id, redact_uri,
        sanitize_path_for_log,
    };

    #[test]
    fn redacts_operator_revoke_voucher_code_and_leaves_other_uris() {
        assert_eq!(
            redact_uri("/api/operator/codes/SECRET-VAULT-1234/revoke"),
            "/api/operator/codes/<redacted>/revoke"
        );
        assert_eq!(
            redact_uri("/api/operator/codes/secret-vault/revoke?retry=1"),
            "/api/operator/codes/<redacted>/revoke?retry=1"
        );
        assert_eq!(redact_uri("/api/operator/codes"), "/api/operator/codes");
        assert_eq!(
            redact_uri("/api/operator/codes/SECRET-VAULT"),
            "/api/operator/codes/SECRET-VAULT"
        );
        assert_eq!(redact_uri("/api/codes/redeem"), "/api/codes/redeem");
    }

    #[test]
    fn request_ids_validate_length_and_charset() {
        assert!(is_valid_request_id("req-123_abc.def"));
        assert!(is_valid_request_id(&"a".repeat(64)));
        assert!(!is_valid_request_id(""));
        assert!(!is_valid_request_id(&"a".repeat(65)));
        assert!(!is_valid_request_id("bad id"));
        assert!(!is_valid_request_id("bad/id"));
        assert!(!is_valid_request_id("bad\u{7f}id"));
        let generated = generate_request_id();
        assert!(is_valid_request_id(&generated));
        assert_ne!(generated, generate_request_id());
    }

    #[test]
    fn parses_log_format_with_human_default() {
        assert_eq!(LogFormat::parse(None), LogFormat::Human);
        assert_eq!(LogFormat::parse(Some("")), LogFormat::Human);
        assert_eq!(LogFormat::parse(Some("human")), LogFormat::Human);
        assert_eq!(LogFormat::parse(Some("json")), LogFormat::Json);
        assert_eq!(LogFormat::parse(Some(" JSON ")), LogFormat::Json);
        assert_eq!(LogFormat::parse(Some("yaml")), LogFormat::Human);
    }

    #[test]
    fn access_log_uses_route_templates_and_never_query_strings() {
        assert_eq!(
            access_path_template(
                "/api/operator/codes/SECRET-VAULT-1234/revoke?token=hidden",
                Some("/api/operator/codes/{code}/revoke"),
            ),
            "/api/operator/codes/{code}/revoke"
        );
        assert_eq!(
            access_path_template(
                "/api/items/inst-1/pedigree?cookie=SECRET",
                Some("/api/items/{instance_id}/pedigree"),
            ),
            "/api/items/{instance_id}/pedigree"
        );
        assert_eq!(
            access_path_template("/api/health?token=SECRET-TOKEN", None),
            "/api/health"
        );
    }

    #[test]
    fn unmatched_paths_redact_code_segments_and_bound_length() {
        assert_eq!(
            sanitize_path_for_log("/api/operator/codes/SECRET-CODE/revoke?x=1"),
            "/api/operator/codes/<redacted>/revoke"
        );
        assert_eq!(
            sanitize_path_for_log("/api/codes/SECRET-CODE?token=SECRET"),
            "/api/codes/<redacted>"
        );
        let long = format!("/api/{}?secret=SECRET", "x".repeat(400));
        let sanitized = sanitize_path_for_log(&long);
        assert!(!sanitized.contains("SECRET"));
        assert!(sanitized.len() <= super::MAX_LOGGED_PATH_LEN + 3);
        assert!(!sanitize_path_for_log("/api/\u{1}bad").contains('\u{1}'));
    }
}
