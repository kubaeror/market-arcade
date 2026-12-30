//! VAULT730 transport-neutral runtime core: world state, persistence facade,
//! mutations, events, clock, snapshot preparation and read-model caches.
//! Contains no Axum transport, HTTP errors/DTOs or server-only modules.

pub mod clock;
pub mod error;
pub mod events;
pub mod hardening;
pub mod mutations;
pub mod observability;
pub mod perf;
pub mod persist;
pub mod read_models;
pub mod snapshot;
pub mod sse;
pub mod state;
pub mod trace_util;
pub mod types;

pub use error::RuntimeError;
pub use persist::TickPersistControl;
pub use persistence::{
    Database, DatabaseUrlError, MemoryWorldStore, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN,
    SNAPSHOT_SIZE_TARGET_BYTES, StoreError, StoredWorld, WRITER_HEALTH_TIMEOUT, WorldStore,
    WriterGuard,
};
pub use read_models::ProjectionSnapshot;
pub use snapshot::decode_snapshot_value;
pub use state::RuntimeState;
pub use types::{
    CancelToken, CatchupTaskSlot, DEFAULT_TICK_PERSIST_INTERVAL_MS, DatabaseHealth,
    IdempotentCommit, MAX_TICK_PERSIST_RETRY_BACKOFF_MS, PersistOutcome, StoreMode,
    WriterLockStatus, connect_database, now_ms, open_store, run_migrations,
};
