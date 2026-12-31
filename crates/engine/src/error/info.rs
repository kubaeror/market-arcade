//! Structured error payload returned for nested results.

use serde::{Deserialize, Serialize};

use super::WorldError;

/// Machine-readable error payload embedded in basket leg results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineErrorInfo {
    /// Stable `snake_case` code (same as the API error envelope).
    pub code: String,
    /// Human-readable English message.
    pub message: String,
}

impl WorldError {
    /// Structured error payload for nested results such as basket legs.
    #[must_use]
    pub fn info(&self) -> EngineErrorInfo {
        EngineErrorInfo {
            code: self.code().to_string(),
            message: self.to_string(),
        }
    }
}
