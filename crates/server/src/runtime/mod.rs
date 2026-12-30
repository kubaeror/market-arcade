//! Server runtime core: world state, persistence, mutations, events and
//! read-model caches. Kept transport-neutral so later refactor batches can
//! extract it into its own crate.

pub mod clock;
pub mod error;
pub mod events;
pub mod hardening;
pub mod mutations;
pub mod observability;
pub mod perf;
pub mod persist;
pub mod read_models;
pub mod sse;
pub mod state;
pub mod trace_util;
pub mod types;

pub use error::RuntimeError;
pub use persist::TickPersistControl;
pub use read_models::ProjectionSnapshot;
pub use state::RuntimeState;
pub use types::{
    CancelToken, CatchupTaskSlot, DEFAULT_TICK_PERSIST_INTERVAL_MS, IdempotentCommit,
    MAX_TICK_PERSIST_RETRY_BACKOFF_MS, PersistOutcome, now_ms,
};
