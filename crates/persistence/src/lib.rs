//! VAULT730 persistence layer.
//!
//! Owns everything that talks to PostgreSQL: the versioned world snapshot
//! store, migrations and repository tables. This crate exposes both a
//! PostgreSQL store (`PgWorldStore`, the production backend) and an explicit
//! in-memory store (`MemoryWorldStore`, tests/E2E only). Server bootstrap in
//! `crates/server` is fail-closed: a configured `DATABASE_URL` must connect
//! and migrate or startup aborts; the in-memory store is used only without
//! `DATABASE_URL` and with explicit `ALLOW_MEMORY_STORE=1` for local
//! development/E2E.

mod canonical;
pub mod codec;
mod database;
pub mod db;
pub mod delta;
pub mod error;
pub mod postgres;
pub mod store;
pub mod writer_lock;

pub use canonical::{
    CanonicalError, CanonicalJson, canonical_json, canonical_world_bytes, canonical_world_snapshot,
};
pub use codec::{
    CodecError, MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
    SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN,
    SNAPSHOT_MAGIC, SNAPSHOT_SIZE_TARGET_BYTES, SnapshotEnvelopeMeta, decode_snapshot_value,
    decode_world_snapshot, encode_snapshot_value, encode_world_snapshot, inspect_snapshot,
    inspect_snapshot_header, snapshot_within_size_target,
};
pub use database::{Database, DatabaseUrlError};
pub use delta::{
    DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, DeltaEnvelopeMeta, StoredDelta,
    apply_delta_to_value, decode_delta_envelope, inspect_delta,
};
pub use error::StoreError;
pub use postgres::{PgWorldStore, STORE_TX_LOCK_KEY, run_migrations};
pub use sqlx;
pub use store::{MemoryWorldStore, StoredWorld, WorldStore};
pub use writer_lock::{PgWriterLock, WRITER_ADVISORY_LOCK_KEY, WRITER_HEALTH_TIMEOUT, WriterGuard};
