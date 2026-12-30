//! Shared read-endpoint pagination/filter contract (T49).
//!
//! Every list read route validates `limit` (default/cap), opaque `cursor`
//! (bounded ASCII graphic characters, structured `400 invalid_request` when
//! invalid/oversized), `query` filters (bounded UTF-8 length) and returns an
//! additive `{ items, total, limit, next_cursor }` envelope alongside any
//! legacy `page`/`per_page`/`total_pages`/`before_id` fields.
//!
//! Offset cursors use the opaque `p:<offset>` form (deterministic given the
//! route's stable sort tie-breakers); key cursors use the route's stable key
//! (`id`, composite value tuple) validated through the same helpers.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::error::ApiError;

/// Default page size for list reads that do not define their own default.
pub const DEFAULT_PAGE_LIMIT: usize = 50;
/// Hard cap for cursor/page list reads (routes with a smaller legacy cap keep
/// their documented cap but parse through this helper).
pub const MAX_PAGE_LIMIT: usize = 200;
/// Maximum UTF-8 byte length for free-text `query`/`search` filters.
pub const MAX_FILTER_QUERY_BYTES: usize = 100;
/// Maximum byte length for opaque list cursors (id / offset / compact tuples).
pub const MAX_CURSOR_BYTES: usize = 160;
/// Maximum byte length for rich composite value cursors (leaderboard tuple).
pub const MAX_LONG_CURSOR_BYTES: usize = 200;

/// Read-only query parameter source shared by raw map queries and typed
/// query structs. Implementations map each accepted query key to its raw
/// value, returning `None` only when the key was absent (`Some("")` preserves
/// the difference between a blank value and an absent parameter).
pub trait QueryParamSource {
    /// Raw value for `key` when the parameter was supplied.
    fn query_param(&self, key: &str) -> Option<&str>;
}

impl QueryParamSource for BTreeMap<String, String> {
    fn query_param(&self, key: &str) -> Option<&str> {
        self.get(key).map(String::as_str)
    }
}

/// Shared raw pagination query parameters (`limit`/`per_page`, `cursor`,
/// `page`) for handlers that only paginate a collection.
#[derive(Debug, Deserialize)]
pub struct PaginationQuery {
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub per_page: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
}

impl QueryParamSource for PaginationQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

/// Parsed offset/cursor page request shared by list handlers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRequest {
    /// Effective page size after defaulting/capping.
    pub limit: usize,
    /// Validated raw cursor when supplied.
    pub cursor: Option<String>,
    /// Zero-based item offset derived from `cursor` or legacy `page`.
    pub offset: usize,
    /// One-based page number (`offset / limit + 1`).
    pub page: usize,
}

fn invalid_cursor() -> ApiError {
    ApiError::bad_request("invalid_request", "invalid cursor")
}

/// Parses and bounds a numeric list limit. Empty values use `default`, `0` is
/// rejected with `400 invalid_request`, values above `max` are capped.
///
/// # Errors
///
/// Returns `400 invalid_request` for non-integer, zero or negative values.
pub fn parse_limit<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
    default: usize,
    max: usize,
) -> Result<usize, ApiError> {
    let max = max.max(1);
    let default = default.clamp(1, max);
    let Some(raw) = query.query_param(key).map(str::trim) else {
        return Ok(default);
    };
    if raw.is_empty() {
        return Ok(default);
    }
    let value = raw
        .parse::<u64>()
        .map_err(|_| ApiError::bad_request("invalid_request", format!("invalid `{key}`")))?;
    if value == 0 {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("`{key}` must be at least 1"),
        ));
    }
    Ok(usize::try_from(value).unwrap_or(max).min(max))
}

/// Parses a limit from the first present alias (`limit`, then `per_page`).
///
/// # Errors
///
/// Returns `400 invalid_request` for non-integer or zero values.
pub fn parse_limit_aliases<Q: QueryParamSource + ?Sized>(
    query: &Q,
    keys: &[&str],
    default: usize,
    max: usize,
) -> Result<usize, ApiError> {
    for key in keys {
        if query
            .query_param(key)
            .is_some_and(|value| !value.trim().is_empty())
        {
            return parse_limit(query, key, default, max);
        }
    }
    Ok(default.clamp(1, max.max(1)))
}

/// Validates an optional opaque cursor parameter. Empty values are ignored;
/// cursors longer than `max_bytes` or containing non-graphic characters return
/// structured `400 invalid_request`.
///
/// # Errors
///
/// Returns `400 invalid_request` for oversized or malformed cursors.
pub fn parse_cursor<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
    max_bytes: usize,
) -> Result<Option<String>, ApiError> {
    let Some(raw) = query.query_param(key).map(str::trim) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    if raw.len() > max_bytes {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("cursor must be at most {max_bytes} bytes"),
        ));
    }
    if !raw.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(invalid_cursor());
    }
    Ok(Some(raw.to_string()))
}

/// Parses a bounded, trimmed free-text filter (default max
/// [`MAX_FILTER_QUERY_BYTES`]). Case normalization is left to the caller.
///
/// # Errors
///
/// Returns `400 invalid_request` when the filter exceeds `max_bytes`.
pub fn parse_filter_query<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
    max_bytes: usize,
) -> Result<Option<String>, ApiError> {
    let Some(raw) = query.query_param(key).map(str::trim) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    if raw.len() > max_bytes {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("{key} must be at most {max_bytes} bytes"),
        ));
    }
    Ok(Some(raw.to_string()))
}

/// Encodes an opaque offset cursor (`p:<offset>`).
#[must_use]
pub fn encode_offset_cursor(offset: usize) -> String {
    format!("p:{offset}")
}

/// Decodes an opaque offset cursor (`p:<offset>`), rejecting malformed values
/// with structured `400 invalid_request`.
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed/oversized offset cursors.
pub fn decode_offset_cursor(raw: &str) -> Result<usize, ApiError> {
    let Some(digits) = raw.strip_prefix("p:") else {
        return Err(invalid_cursor());
    };
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid_cursor());
    }
    digits.parse::<usize>().map_err(|_| invalid_cursor())
}

/// Parses the shared page/cursor request from `limit`/`per_page`, `cursor`
/// (`p:<offset>`) and legacy `page` query parameters. When `cursor` is present
/// it takes precedence over `page`.
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed limits, cursors or page values.
pub fn parse_page_request<Q: QueryParamSource + ?Sized>(
    query: &Q,
    default_limit: usize,
    max_limit: usize,
) -> Result<PageRequest, ApiError> {
    let limit = parse_limit_aliases(query, &["limit", "per_page"], default_limit, max_limit)?;
    let cursor = parse_cursor(query, "cursor", MAX_CURSOR_BYTES)?;
    let (offset, page) = if let Some(raw) = cursor.as_deref() {
        let offset = decode_offset_cursor(raw)?;
        (offset, offset / limit + 1)
    } else {
        let page = match query.query_param("page").map(str::trim) {
            None | Some("") => 1_usize,
            Some(raw) => usize::try_from(
                raw.parse::<u64>()
                    .map_err(|_| ApiError::bad_request("invalid_request", "invalid `page`"))?
                    .max(1),
            )
            .unwrap_or(usize::MAX),
        };
        (page.saturating_sub(1).saturating_mul(limit), page)
    };
    Ok(PageRequest {
        limit,
        cursor,
        offset,
        page,
    })
}

/// Clamps a page request against `total` and returns `(start, end,
/// next_cursor)` with an exclusive offset cursor when more items remain.
#[must_use]
pub fn page_window(total: usize, request: &PageRequest) -> (usize, usize, Option<String>) {
    let start = request.offset.min(total);
    let end = start.saturating_add(request.limit).min(total);
    let next_cursor = if end < total {
        Some(encode_offset_cursor(end))
    } else {
        None
    };
    (start, end, next_cursor)
}

/// Paginated slice produced by [`paginate_query`].
#[derive(Debug, Clone)]
pub struct PageResult<T> {
    /// Items on this page.
    pub items: Vec<T>,
    /// Total matching items before pagination.
    pub total: usize,
    /// Effective page size.
    pub limit: usize,
    /// Opaque offset cursor for the next page when more remain.
    pub next_cursor: Option<String>,
    /// Effective one-based page number.
    pub page: usize,
    /// Total pages for the effective limit.
    pub total_pages: usize,
}

/// Applies the shared cursor/page contract to an already ordered collection.
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed limit/cursor/page parameters.
pub fn paginate_query<T, Q: QueryParamSource + ?Sized>(
    items: Vec<T>,
    query: &Q,
    default_limit: usize,
    max_limit: usize,
) -> Result<PageResult<T>, ApiError> {
    let request = parse_page_request(query, default_limit, max_limit)?;
    let total = items.len();
    let (start, end, next_cursor) = page_window(total, &request);
    let total_pages = total.div_ceil(request.limit).max(1);
    let page_items = items.into_iter().skip(start).take(end - start).collect();
    Ok(PageResult {
        items: page_items,
        total,
        limit: request.limit,
        next_cursor,
        page: request.page,
        total_pages,
    })
}

/// Checks a cursor value against a route-specific grammar and returns the
/// structured invalid-cursor error.
///
/// # Errors
///
/// Returns `400 invalid_request` with `invalid cursor`.
pub fn validate_cursor_value(valid: bool) -> Result<(), ApiError> {
    if valid { Ok(()) } else { Err(invalid_cursor()) }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_CURSOR_BYTES, decode_offset_cursor, encode_offset_cursor, page_window, parse_cursor,
        parse_filter_query, parse_limit, parse_limit_aliases, parse_page_request,
    };
    use crate::error::ApiError;
    use axum::http::StatusCode;
    use std::collections::BTreeMap;

    fn query(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    fn assert_bad_request(result: Result<impl Sized, ApiError>) {
        let err = result.err().expect("expected error");
        assert_eq!(err.status(), StatusCode::BAD_REQUEST);
        assert_eq!(err.code(), "invalid_request");
    }

    #[test]
    fn limits_default_cap_and_reject_zero_or_malformed() {
        let empty = query(&[]);
        assert_eq!(parse_limit(&empty, "limit", 50, 200).expect("default"), 50);
        assert_eq!(
            parse_limit(&query(&[("limit", "9999")]), "limit", 50, 200).expect("cap"),
            200
        );
        assert_eq!(
            parse_limit_aliases(
                &query(&[("per_page", "25")]),
                &["limit", "per_page"],
                50,
                200
            )
            .expect("alias"),
            25
        );
        assert_eq!(
            parse_limit(&query(&[("limit", "")]), "limit", 20, 100).expect("empty default"),
            20
        );
        assert_bad_request(parse_limit(&query(&[("limit", "0")]), "limit", 50, 200));
        assert_bad_request(parse_limit(&query(&[("limit", "-1")]), "limit", 50, 200));
        assert_bad_request(parse_limit(&query(&[("limit", "abc")]), "limit", 50, 200));
    }

    #[test]
    fn cursors_are_bounded_ascii_and_offset_roundtrip_with_structured_errors() {
        assert_eq!(
            parse_cursor(&query(&[]), "cursor", MAX_CURSOR_BYTES).expect("none"),
            None
        );
        assert_eq!(
            parse_cursor(&query(&[("cursor", " p:25 ")]), "cursor", MAX_CURSOR_BYTES)
                .expect("trim"),
            Some("p:25".to_string())
        );
        assert_bad_request(parse_cursor(
            &query(&[("cursor", &"x".repeat(MAX_CURSOR_BYTES + 1))]),
            "cursor",
            MAX_CURSOR_BYTES,
        ));
        assert_bad_request(parse_cursor(
            &query(&[("cursor", "bad cursor")]),
            "cursor",
            MAX_CURSOR_BYTES,
        ));
        assert_eq!(
            decode_offset_cursor(&encode_offset_cursor(42)).expect("decoded"),
            42
        );
        for bad in [
            "",
            "p:",
            "p:-1",
            "p: 1",
            "p:x",
            "42",
            "p:999999999999999999999999",
        ] {
            assert_bad_request(decode_offset_cursor(bad));
        }
    }

    #[test]
    fn page_request_supports_legacy_page_and_cursor_precedence() {
        let request = parse_page_request(&query(&[("page", "3"), ("per_page", "10")]), 24, 100)
            .expect("page request");
        assert_eq!(request.limit, 10);
        assert_eq!(request.page, 3);
        assert_eq!(request.offset, 20);
        let (start, end, next) = page_window(45, &request);
        assert_eq!((start, end), (20, 30));
        assert_eq!(next.as_deref(), Some("p:30"));

        let cursor_request = parse_page_request(
            &query(&[("page", "9"), ("limit", "10"), ("cursor", "p:30")]),
            24,
            100,
        )
        .expect("cursor request");
        assert_eq!(cursor_request.offset, 30);
        assert_eq!(cursor_request.page, 4);
        assert_eq!(page_window(30, &cursor_request), (30, 30, None));
        assert_bad_request(parse_page_request(&query(&[("cursor", "nope")]), 24, 100));
        assert_bad_request(parse_page_request(&query(&[("page", "abc")]), 24, 100));

        assert_eq!(
            parse_filter_query(&query(&[("q", "  needle ")]), "q", 100).expect("query"),
            Some("needle".to_string())
        );
        assert_bad_request(parse_filter_query(
            &query(&[("q", &"x".repeat(101))]),
            "q",
            100,
        ));
    }
}
