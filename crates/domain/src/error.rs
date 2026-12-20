//! Shared domain error type.
//!
//! Domain and engine code return structured errors; the server maps them to
//! the API error envelope without string matching.

/// Errors produced by pure domain validation and integer helpers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    /// An arithmetic operation overflowed or divided by zero.
    #[error("arithmetic overflow or invalid divisor in {context}")]
    Arithmetic {
        /// Short description of the operation that failed.
        context: &'static str,
    },
    /// A profile or entity name failed length/content validation.
    #[error("invalid name: {0}")]
    InvalidName(String),
    /// An avatar definition was malformed.
    #[error("invalid avatar: {0}")]
    InvalidAvatar(String),
    /// A difficulty key is not one of `casual`, `standard`, `hardcore`.
    #[error("invalid difficulty `{0}`")]
    InvalidDifficulty(String),
    /// A wallet key is not `market` or `vault`.
    #[error("invalid wallet `{0}`")]
    InvalidWallet(String),
    /// An enum-like identifier is not in the known vocabulary.
    #[error("unknown {kind} `{value}`")]
    UnknownVocabulary {
        /// Vocabulary name (for example `venue` or `contact`).
        kind: &'static str,
        /// Offending value.
        value: String,
    },
    /// Configuration data failed a sanity check.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    /// A JSON file could not be read or parsed.
    #[error("failed to load {path}: {message}")]
    Load {
        /// Path that failed to load.
        path: String,
        /// Human-readable failure description.
        message: String,
    },
    /// A snapshot has a schema version newer than this build understands.
    #[error("unsupported snapshot schema version {found} (max {supported})")]
    UnsupportedSchema {
        /// Version found in the snapshot.
        found: u32,
        /// Highest version this build can read.
        supported: u32,
    },
    /// Any other validation failure.
    #[error("{0}")]
    Validation(String),
}

impl DomainError {
    /// Builds an [`DomainError::Arithmetic`] with the given context.
    #[must_use]
    pub const fn arithmetic(context: &'static str) -> Self {
        Self::Arithmetic { context }
    }
}
