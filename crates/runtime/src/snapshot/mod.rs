//! World snapshot preparation, fingerprinting and persistence statistics.
//!
//! Snapshot preparation (JSON value conversion, fingerprinting, byte counting
//! and `StoredWorld` construction) runs on Tokio's blocking thread pool via
//! [`tokio::task::spawn_blocking`], never while holding the world mutex and
//! never on an async executor worker thread. Callers only clone the world under
//! the lock (capturing a consistent point-in-time state) and then release the
//! lock before awaiting this module.
//!
//! This module is a thin facade over focused submodules: streaming FNV
//! fingerprinting (`fingerprint`), snapshot preparation/patching (`prepare`),
//! delta preparation (`delta`) and persistence statistics (`stats`),
//! re-exporting the public API unchanged.

mod bridge;
mod delta;
mod fingerprint;
mod prepare;
mod stats;

#[cfg(test)]
mod tests;

pub use bridge::{
    apply_delta_to_value, decode_snapshot_value, decoded_delta, decoded_world,
    encode_snapshot_value, inspect_delta, inspect_snapshot, inspect_snapshot_header,
    stored_delta_from_world_delta, stored_world_from_canonical, stored_world_from_canonical_json,
    stored_world_from_value, stored_world_from_world,
};
pub use delta::{DeltaPrepOutcome, PreparedDelta, prepare_delta_off_executor};
pub use fingerprint::{snapshot_fingerprint, snapshot_fingerprint_with_len};
pub use persistence::{StoredDelta, StoredWorld};
pub use prepare::{
    PreparedSnapshot, SnapshotPrepOutcome, patch_idempotency_snapshot,
    prepare_checkpoint_snapshot_off_executor, prepare_snapshot_off_executor,
    prepare_unconditional_snapshot_off_executor,
};
pub use stats::{PersistenceStats, PersistenceStatsSnapshot};
