//! Structured API error envelope.
//!
//! Every error response uses the global contract:
//!
//! ```json
//! { "error": { "code": "snake_case", "message": "human readable" } }
//! ```

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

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
}

/// A structured API error: HTTP status plus envelope payload.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    envelope: ErrorEnvelope,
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
                },
            },
        }
    }

    /// The standard 404 for unknown routes under `/api/*`.
    #[must_use]
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "Route not found")
    }

    /// The HTTP status for this error.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.status
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.envelope)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::{ApiError, ErrorBody, ErrorEnvelope};
    use axum::http::StatusCode;

    #[test]
    fn not_found_uses_the_standard_envelope() {
        let err = ApiError::not_found();
        assert_eq!(err.status(), StatusCode::NOT_FOUND);
        assert_eq!(err.envelope.error.code, "not_found");
    }

    #[test]
    fn envelope_serializes_to_the_global_contract() {
        let envelope = ErrorEnvelope {
            error: ErrorBody {
                code: "not_found",
                message: "Route not found".to_string(),
            },
        };
        let json = serde_json::to_value(&envelope).unwrap();
        assert_eq!(json["error"]["code"], "not_found");
        assert_eq!(json["error"]["message"], "Route not found");
    }
}
