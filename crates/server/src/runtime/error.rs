//! Transport-neutral runtime error type.
//!
//! The runtime core reports failures with these variants so it does not depend
//! on HTTP status codes or the server API error envelope. The server adapter
//! maps each variant to its transport error with the same status/code/message
//! contract as before.

use std::fmt;

/// Transport-neutral runtime failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeError {
    /// Internal persistence failure detail.
    Persistence(String),
    /// Generic internal failure detail (for example projection serialization).
    Internal(String),
    /// Writer advisory lock lost.
    WriterLockLost,
    /// Idempotency key reused with a different request body.
    IdempotencyKeyReused,
}

impl RuntimeError {
    /// Creates a persistence failure with the given detail.
    #[must_use]
    pub fn persistence(message: impl Into<String>) -> Self {
        Self::Persistence(message.into())
    }

    /// Creates a generic internal failure with the given detail.
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }

    /// Creates a writer-advisory-lock-lost failure.
    #[must_use]
    pub const fn writer_lock_lost() -> Self {
        Self::WriterLockLost
    }

    /// Creates an idempotency-key-reused failure.
    #[must_use]
    pub const fn idempotency_key_reused() -> Self {
        Self::IdempotencyKeyReused
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Persistence(message) => write!(formatter, "persistence failed: {message}"),
            Self::Internal(message) => formatter.write_str(message),
            Self::WriterLockLost => formatter.write_str(
                "This API instance no longer holds the PostgreSQL writer lock; restart it after confirming no other API writer is running",
            ),
            Self::IdempotencyKeyReused => formatter.write_str(
                "X-Idempotency-Key was already used with a different request body",
            ),
        }
    }
}

impl std::error::Error for RuntimeError {}
