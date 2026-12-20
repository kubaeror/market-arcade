//! Persistence errors.

/// Errors returned by world snapshot stores and migrations.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Underlying database error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Migration runner failure.
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// The snapshot revision is not newer than the stored one.
    #[error("world snapshot revision conflict: stored {stored:?}, attempted {attempted}")]
    RevisionConflict {
        /// Revision currently stored, when a row exists.
        stored: Option<u64>,
        /// Revision the caller attempted to save.
        attempted: u64,
    },
    /// The snapshot payload is missing or has an invalid `revision` field.
    #[error("invalid snapshot payload: {0}")]
    InvalidSnapshot(String),
}
