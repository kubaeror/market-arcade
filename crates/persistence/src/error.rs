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
    /// The snapshot payload is missing or has an invalid `revision` field or
    /// fails world decode/invariant validation.
    #[error("invalid snapshot payload: {0}")]
    InvalidSnapshot(String),
    /// Durable incremental journal failure or invalid chain.
    #[error("world journal error: {0}")]
    Journal(String),
    /// Store backend does not implement the incremental journal protocol.
    #[error("store backend does not support world journal deltas")]
    JournalUnsupported,
    /// The compact snapshot envelope failed format/version/checksum/size
    /// validation.
    #[error(transparent)]
    SnapshotCodec(#[from] crate::codec::CodecError),
    /// Another API writer or maintenance process holds the PostgreSQL
    /// single-writer advisory lock.
    #[error(
        "another vault730-server instance already holds the PostgreSQL writer advisory lock (key {key}); only one API writer may run per database — stop the other server or reset process and retry"
    )]
    WriterLockHeld {
        /// Fixed application advisory-lock key.
        key: i64,
    },
    /// The writer-lock connection was released, lost or stopped answering.
    #[error("PostgreSQL writer lock lost: {0}")]
    WriterLockLost(String),
}
