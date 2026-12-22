//! Conditional GET helpers: strong deterministic `ETag`s, weak
//! `If-None-Match` comparison and cache headers for read endpoints.

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};

/// Public revalidation policy for anonymous read representations.
pub const PUBLIC_CACHE_CONTROL: &str = "public, no-cache, must-revalidate";
/// Private revalidation policy for viewer/session-specific representations.
pub const PRIVATE_CACHE_CONTROL: &str = "private, no-cache";

/// Small deterministic `ETag` input builder.
///
/// Each field is length-prefixed into a SHA-256 digest so adjacent values can
/// never alias across boundaries. Callers include every input that affects the
/// response body (world revision/time, immutable catalog/content versions,
/// normalized request parameters and viewer identity when applicable).
#[derive(Debug, Clone)]
pub struct EtagBuilder {
    parts: Vec<String>,
}

impl EtagBuilder {
    /// Starts a builder namespaced by a route identifier.
    #[must_use]
    pub fn new(namespace: &str) -> Self {
        Self {
            parts: vec![namespace.to_string()],
        }
    }

    /// Appends a named field and its value.
    #[must_use]
    pub fn field(mut self, name: &str, value: impl Into<String>) -> Self {
        self.parts.push(name.to_string());
        self.parts.push(value.into());
        self
    }

    /// Appends an optional named field with an explicit presence marker.
    #[must_use]
    pub fn opt_field(mut self, name: &str, value: Option<impl Into<String>>) -> Self {
        self.parts.push(name.to_string());
        match value {
            Some(value) => {
                self.parts.push("1".to_string());
                self.parts.push(value.into());
            }
            None => self.parts.push("0".to_string()),
        }
        self
    }

    /// Appends a named boolean field.
    #[must_use]
    pub fn bool_field(self, name: &str, value: bool) -> Self {
        self.field(name, if value { "1" } else { "0" })
    }

    /// Renders the strong quoted `ETag` (`"<64 hex>"`).
    #[must_use]
    pub fn finish(self) -> String {
        let mut hasher = Sha256::new();
        for part in &self.parts {
            let length = u64::try_from(part.len()).unwrap_or(u64::MAX);
            hasher.update(length.to_be_bytes());
            hasher.update(part.as_bytes());
        }
        let digest = hasher.finalize();
        let mut etag = String::with_capacity(66);
        etag.push('"');
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut etag, "{byte:02x}");
        }
        etag.push('"');
        etag
    }
}

/// Strong `ETag` derived from an already-serialized response body.
#[must_use]
pub fn body_etag(body: &[u8]) -> String {
    let digest = Sha256::digest(body);
    let mut etag = String::with_capacity(66);
    etag.push('"');
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut etag, "{byte:02x}");
    }
    etag.push('"');
    etag
}

/// Returns the opaque-tag portion (including quotes) of an entity-tag,
/// stripping an optional weak `W/` prefix.
fn entity_tag_opaque(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    let tag = trimmed.strip_prefix("W/").unwrap_or(trimmed);
    if tag.len() >= 2 && tag.starts_with('"') && tag.ends_with('"') {
        Some(tag)
    } else {
        None
    }
}

fn skip_to_next_comma(bytes: &[u8], mut pos: usize) -> usize {
    let mut in_quotes = false;
    while pos < bytes.len() {
        match bytes[pos] {
            b'"' => in_quotes = !in_quotes,
            b',' if !in_quotes => return pos + 1,
            _ => {}
        }
        pos += 1;
    }
    pos
}

/// Checks one `If-None-Match` header value using weak comparison per RFC 9110.
fn header_value_matches(value: &str, current_opaque: &str) -> bool {
    let bytes = value.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        while pos < bytes.len() && (bytes[pos] == b',' || bytes[pos].is_ascii_whitespace()) {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        if bytes[pos] == b'*' {
            let mut after = pos + 1;
            while after < bytes.len() && bytes[after].is_ascii_whitespace() {
                after += 1;
            }
            if after == bytes.len() || bytes[after] == b',' {
                return true;
            }
            pos = skip_to_next_comma(bytes, after);
            continue;
        }
        if bytes[pos..].starts_with(b"W/") {
            pos += 2;
        }
        if pos >= bytes.len() || bytes[pos] != b'"' {
            pos = skip_to_next_comma(bytes, pos);
            continue;
        }
        let quote_start = pos;
        pos += 1;
        while pos < bytes.len() && bytes[pos] != b'"' {
            pos += 1;
        }
        if pos >= bytes.len() {
            return false;
        }
        let quote_end = pos;
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos < bytes.len() && bytes[pos] != b',' {
            pos = skip_to_next_comma(bytes, pos);
            continue;
        }
        if &bytes[quote_start..=quote_end] == current_opaque.as_bytes() {
            return true;
        }
        if pos < bytes.len() && bytes[pos] == b',' {
            pos += 1;
        }
    }
    false
}

/// Weak `If-None-Match` comparison across all duplicate request headers.
///
/// Supports `*`, weak `W/` tags, comma-separated lists and surrounding
/// whitespace. Malformed tokens are ignored (they never match).
#[must_use]
pub fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    let Some(current_opaque) = entity_tag_opaque(etag) else {
        return false;
    };
    if current_opaque.len() < 2 {
        return false;
    }
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| header_value_matches(value, current_opaque))
}

/// Cache metadata attached to a conditional read representation.
#[derive(Debug, Clone)]
pub struct CacheMeta {
    /// Strong `ETag` for the current representation.
    pub etag: String,
    /// `Cache-Control` value.
    pub cache_control: &'static str,
    /// Whether `Vary: Cookie` must be emitted.
    pub vary_cookie: bool,
}

impl CacheMeta {
    /// Metadata for a public representation that does not vary by cookie.
    #[must_use]
    pub fn public(etag: String) -> Self {
        Self {
            etag,
            cache_control: PUBLIC_CACHE_CONTROL,
            vary_cookie: false,
        }
    }

    /// Metadata for an optional-cookie read. Responses are public when no
    /// active viewer is attached and `private, no-cache` when viewer-specific.
    #[must_use]
    pub fn optional_viewer(etag: String, authenticated: bool) -> Self {
        Self {
            etag,
            cache_control: if authenticated {
                PRIVATE_CACHE_CONTROL
            } else {
                PUBLIC_CACHE_CONTROL
            },
            vary_cookie: true,
        }
    }
}

fn apply_headers(headers: &mut HeaderMap, meta: &CacheMeta) {
    if let Ok(value) = header::HeaderValue::from_str(&meta.etag) {
        headers.insert(header::ETAG, value);
    }
    if let Ok(value) = header::HeaderValue::from_str(meta.cache_control) {
        headers.insert(header::CACHE_CONTROL, value);
    }
    if meta.vary_cookie {
        headers.insert(header::VARY, header::HeaderValue::from_static("Cookie"));
    }
}

/// Returns a bodyless `304 Not Modified` response when `If-None-Match`
/// matches, otherwise `None`.
#[must_use]
pub fn not_modified(headers: &HeaderMap, meta: &CacheMeta) -> Option<Response> {
    if !if_none_match_matches(headers, &meta.etag) {
        return None;
    }
    let mut response = StatusCode::NOT_MODIFIED.into_response();
    apply_headers(response.headers_mut(), meta);
    Some(response)
}

/// Attaches `ETag` / Cache-Control / Vary headers to a `200 OK` response.
#[must_use]
pub fn with_cache_headers(mut response: Response, meta: &CacheMeta) -> Response {
    apply_headers(response.headers_mut(), meta);
    response
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{CacheMeta, EtagBuilder, body_etag, if_none_match_matches, not_modified};

    fn headers(values: &[&str]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for value in values {
            map.append(
                header::IF_NONE_MATCH,
                HeaderValue::from_str(value).expect("header value"),
            );
        }
        map
    }

    #[test]
    fn etag_builder_is_deterministic_and_boundary_safe() {
        let first = EtagBuilder::new("market.items")
            .field("world_revision", "12")
            .field("page", "1")
            .field("search", "ab")
            .field("suffix", "c")
            .finish();
        let second = EtagBuilder::new("market.items")
            .field("world_revision", "12")
            .field("page", "1")
            .field("search", "ab")
            .field("suffix", "c")
            .finish();
        assert_eq!(first, second);
        assert!(first.starts_with('"') && first.ends_with('"'));
        assert!(!first.starts_with("W/"));
        assert_eq!(first.len(), 66);
        let shifted = EtagBuilder::new("market.items")
            .field("world_revision", "12")
            .field("page", "1")
            .field("search", "a")
            .field("suffix", "bc")
            .finish();
        assert_ne!(first, shifted);
        let other_namespace = EtagBuilder::new("vault.items")
            .field("world_revision", "12")
            .field("page", "1")
            .field("search", "ab")
            .field("suffix", "c")
            .finish();
        assert_ne!(first, other_namespace);
        assert_eq!(body_etag(b"abc"), body_etag(b"abc"));
        assert_ne!(body_etag(b"abc"), body_etag(b"abd"));
    }

    #[test]
    fn if_none_match_handles_weak_lists_wildcard_whitespace_and_duplicates() {
        let etag = "\"abc123\"";
        for value in [
            etag,
            "*",
            "W/\"abc123\"",
            "\"stale\", \"abc123\"",
            "  \"stale\" ,  W/\"abc123\"  ",
            "*, \"other\"",
            ",, \"abc123\"",
        ] {
            assert!(
                if_none_match_matches(&headers(&[value]), etag),
                "should match {value:?}"
            );
        }
        assert!(if_none_match_matches(
            &headers(&["\"stale\"", "W/\"abc123\""]),
            etag
        ));
        assert!(if_none_match_matches(
            &headers(&["\"stale\"", "\"abc123\""]),
            etag
        ));
    }

    #[test]
    fn if_none_match_ignores_malformed_and_non_matching_tokens() {
        let etag = "\"abc123\"";
        for value in [
            "",
            "\"stale\"",
            "abc123",
            "\"abc123",
            "W/",
            "W/ \"abc123\"",
            "\"abc123\"x",
            "\"abc123\" \"other\"",
            "w/\"abc123\"",
            "*x",
            "a*",
        ] {
            assert!(
                !if_none_match_matches(&headers(&[value]), etag),
                "should not match {value:?}"
            );
        }
        assert!(!if_none_match_matches(&headers(&[]), etag));
        assert!(!if_none_match_matches(&headers(&[etag]), "w/\"abc123\""));
    }

    #[test]
    fn conditional_response_has_expected_headers_and_empty_body() {
        let etag = "\"abc123\"";
        let meta = CacheMeta::optional_viewer(etag.to_string(), true);
        let response = not_modified(&headers(&[etag]), &meta).expect("304");
        assert_eq!(response.status().as_u16(), 304);
        assert_eq!(
            response
                .headers()
                .get(header::ETAG)
                .and_then(|value| value.to_str().ok()),
            Some(etag)
        );
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("private, no-cache")
        );
        assert_eq!(
            response
                .headers()
                .get(header::VARY)
                .and_then(|value| value.to_str().ok()),
            Some("Cookie")
        );
        assert!(not_modified(&headers(&["\"other\""]), &meta).is_none());
    }
}
