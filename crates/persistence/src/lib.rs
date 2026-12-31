//! VAULT730 persistence layer.
//!
//! Owns everything that talks to PostgreSQL: the versioned world snapshot
//! store, migrations and repository tables. This crate exposes both a
//! PostgreSQL store (internal `PgWorldStore`, the production backend behind
//! the opaque [`Database`] handle) and an explicit in-memory store
//! (`MemoryWorldStore`, tests/E2E only). Server bootstrap in `crates/server`
//! is fail-closed: a configured `DATABASE_URL` must connect and migrate or
//! startup aborts; the in-memory store is used only without `DATABASE_URL`
//! and with explicit `ALLOW_MEMORY_STORE=1` for local development/E2E.
//!
//! Persistence is engine/domain-independent: snapshots and deltas are opaque
//! envelope bytes/values validated structurally, raw journal replay uses
//! `snapshot-codec`, and engine schema-range validation plus World hydration
//! live in `runtime::snapshot` and the engine snapshot module. `SQLx` is an
//! internal implementation detail (no `pub use sqlx` and no public sqlx
//! signatures);
//! higher layers use the opaque [`Database`] handle and [`WorldStore`]
//! abstraction.

pub mod codec;
mod database;
mod db;
pub mod delta;
pub mod error;
mod postgres;
pub mod store;
mod writer_lock;

pub use codec::{
    CodecError, MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
    SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN,
    SNAPSHOT_MAGIC, SNAPSHOT_SIZE_TARGET_BYTES, SnapshotEnvelopeMeta, snapshot_within_size_target,
};
pub use database::{Database, DatabaseUrlError};
pub use delta::{
    DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, DeltaEnvelopeMeta, StoredDelta,
};
pub use error::StoreError;
pub use postgres::STORE_TX_LOCK_KEY;
pub use store::{MemoryWorldStore, StoredWorld, WorldStore};
pub use writer_lock::{PgWriterLock, WRITER_ADVISORY_LOCK_KEY, WRITER_HEALTH_TIMEOUT, WriterGuard};
