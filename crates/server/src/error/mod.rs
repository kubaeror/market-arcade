//! Structured API error envelope.
//!
//! Every error response uses the global contract:
//!
//! ```json
//! { "error": { "code": "snake_case", "message": "human readable" } }
//! ```
//!
//! `session_active` adds an `active_profile` field next to `code`/`message`.

mod mapping;
mod runtime;

use std::collections::BTreeMap;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Value;

/// Error envelope body shared by every non-2xx API response.
#[derive(Debug, Serialize)]
pub struct ErrorEnvelope {
    /// Machine-readable `snake_case` code, e.g. `not_found`.
    pub error: ErrorBody,
}

/// Inner error payload.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    /// Machine-readable `snake_case` code, e.g. `not_found`.
    pub code: &'static str,
    /// Human-readable, English message for the player or operator.
    pub message: String,
    /// Optional extra fields (for example `active_profile`).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A structured API error: HTTP status plus envelope payload.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    envelope: ErrorEnvelope,
}

/// Structured `409 catching_up` error used while any deferred catch-up
/// (session-owned or startup/restart recovery) is still running.
#[must_use]
pub(crate) fn catching_up_error() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "catching_up",
        "Offline catch-up is still in progress; retry shortly",
    )
}

impl ApiError {
    /// Creates an error with the given status, code and message.
    #[must_use]
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            envelope: ErrorEnvelope {
                error: ErrorBody {
                    code,
                    message: message.into(),
                    extra: BTreeMap::new(),
                },
            },
        }
    }

    /// Adds an extra field to the error object (JSON body or `null`).
    #[must_use]
    pub fn with_extra(mut self, key: &str, value: Value) -> Self {
        self.envelope.error.extra.insert(key.to_string(), value);
        self
    }

    /// The standard 404 for unknown routes under `/api/*`.
    #[must_use]
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "Route not found")
    }

    /// Missing or invalid session cookie (HTTP 401).
    #[must_use]
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }

    /// Wrong operator bearer token (HTTP 403).
    #[must_use]
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    /// Malformed request field (HTTP 400).
    #[must_use]
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    /// Generic client-facing 500 for internal failures (logs full detail).
    #[must_use]
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        tracing::error!(detail = %detail, "internal server error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Internal server error",
        )
    }

    /// Invalid JSON body or extractor rejection.
    #[must_use]
    pub fn from_json_status(status: StatusCode, message: impl Into<String>) -> Self {
        let code = if status == StatusCode::PAYLOAD_TOO_LARGE {
            "payload_too_large"
        } else if status == StatusCode::UNSUPPORTED_MEDIA_TYPE {
            "unsupported_media_type"
        } else {
            "invalid_request"
        };
        Self::new(status, code, message)
    }

    /// Adds a JSON extra field serialized through serde (`null` on failure).
    fn with_serialized_extra<T: Serialize>(self, key: &str, value: T) -> Self {
        self.with_extra(key, serde_json::to_value(value).unwrap_or(Value::Null))
    }

    /// The HTTP status for this error.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.status
    }

    /// The machine-readable error code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.envelope.error.code
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.envelope)).into_response()
    }
}

#[cfg(test)]
mod tests;
