//! Pure request-id, path sanitization and log-redaction helpers.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Request/response header carrying the correlation id.
pub const REQUEST_ID_HEADER: &str = "x-request-id";
/// Maximum accepted request id length in bytes.
pub const MAX_REQUEST_ID_LEN: usize = 64;
/// Maximum logged path length in bytes (sanitized paths are ASCII).
pub const MAX_LOGGED_PATH_LEN: usize = 160;

static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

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
/// use the router route template (for example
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
/// (`/api/operator/codes/{code}/revoke`), so the default trace span would print
/// it whenever debug logging is enabled.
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
