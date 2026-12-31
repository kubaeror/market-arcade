//! HTTP idempotency-key extraction and request hashing helpers.
//!
//! Clients may send `X-Idempotency-Key: <1..=128 visible ASCII>` (leading and
//! trailing whitespace is trimmed; internal whitespace is rejected) on
//! supported mutating endpoints. The response is cached inside the persisted
//! world snapshot keyed by profile + operation scope + key, so retries with
//! the same key/profile and identical request replay the original result
//! without applying the command twice. Reusing the same key with a different
//! request body returns `409 idempotency_key_reused`.

use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::error::ApiError;
use crate::state::IdempotentCommit;

/// Request header carrying the client idempotency key.
pub const IDEMPOTENCY_HEADER: &str = "x-idempotency-key";

/// Extracts and validates an optional `X-Idempotency-Key` header.
///
/// # Errors
///
/// Returns `400 invalid_request` when the header is present but empty after
/// trimming, longer than [`engine::idempotency::MAX_IDEMPOTENCY_KEY_LEN`]
/// bytes, or contains anything other than visible non-space ASCII characters
/// (`is_ascii_graphic`).
pub fn idempotency_key(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(raw) = headers.get(IDEMPOTENCY_HEADER) else {
        return Ok(None);
    };
    let value = raw.to_str().map_err(|_| {
        ApiError::bad_request(
            "invalid_request",
            "X-Idempotency-Key must contain visible ASCII characters",
        )
    })?;
    let value = value.trim();
    if value.is_empty()
        || value.len() > engine::idempotency::MAX_IDEMPOTENCY_KEY_LEN
        || !value.chars().all(|ch| ch.is_ascii_graphic())
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!(
                "X-Idempotency-Key must be 1..={} visible ASCII characters (no spaces)",
                engine::idempotency::MAX_IDEMPOTENCY_KEY_LEN
            ),
        ));
    }
    Ok(Some(value.to_string()))
}

/// Extracts a required `X-Idempotency-Key` header for game mutations.
///
/// # Errors
///
/// Returns `400 invalid_request` when the header is missing or fails
/// [`idempotency_key`] validation.
pub fn require_idempotency_key(headers: &HeaderMap) -> Result<String, ApiError> {
    idempotency_key(headers)?.ok_or_else(|| {
        ApiError::bad_request(
            "invalid_request",
            "X-Idempotency-Key is required for this endpoint",
        )
    })
}

/// Deterministic 64-bit FNV-1a hash of a serialized request payload.
///
/// # Errors
///
/// Returns `500 internal_error` if the request value cannot be serialized.
pub fn request_hash<T: Serialize>(request: &T) -> Result<u64, ApiError> {
    let bytes = serde_json::to_vec(request).map_err(ApiError::internal)?;
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    Ok(hash)
}

/// Serializes a response DTO into a JSON value for idempotency caching.
///
/// # Errors
///
/// Returns `500 internal_error` if the response value cannot be serialized.
pub fn response_value<T: Serialize>(response: &T) -> Result<serde_json::Value, ApiError> {
    serde_json::to_value(response).map_err(ApiError::internal)
}

/// Converts a committed or replayed idempotent mutation into an HTTP response.
#[must_use]
pub fn into_http_response(commit: IdempotentCommit) -> Response {
    let status = StatusCode::from_u16(commit.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(commit.body)).into_response()
}
