//! Server-side mapping from transport-neutral runtime errors to the API error
//! envelope.

use axum::http::StatusCode;

use super::ApiError;
use crate::runtime::error::RuntimeError;

impl From<RuntimeError> for ApiError {
    fn from(err: RuntimeError) -> Self {
        match err {
            RuntimeError::Persistence(message) => {
                Self::internal(format!("persistence failed: {message}"))
            }
            RuntimeError::Internal(detail) => Self::internal(detail),
            RuntimeError::WriterLockLost => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "writer_lock_lost",
                "This API instance no longer holds the PostgreSQL writer lock; restart it after confirming no other API writer is running",
            ),
            RuntimeError::IdempotencyKeyReused => Self::new(
                StatusCode::CONFLICT,
                "idempotency_key_reused",
                "X-Idempotency-Key was already used with a different request body",
            ),
        }
    }
}
