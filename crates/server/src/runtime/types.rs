//! Runtime value types, error helpers and idempotent-commit result.

use std::sync::Arc;

use axum::http::StatusCode;
use persistence::StoredWorld;
use serde_json::Value;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;

use crate::error::ApiError;
use crate::snapshot::PreparedSnapshot;

/// Stored chunked catch-up task handle keyed by owning session token.
pub type CatchupTaskSlot = Arc<Mutex<Option<(String, JoinHandle<()>)>>>;

/// Latest volatile session heartbeat recorded outside `save_lock`.
///
/// Heartbeats update the live world under its mutex and also store the latest
/// timestamp here. Commit paths reconcile it by `session_id` before saving and
/// swapping a trial world so a heartbeat racing a commit is never reverted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuntimeHeartbeat {
    pub(crate) session_id: String,
    pub(crate) last_heartbeat_ms: i64,
}

/// Cooperative cancellation token shared by background tasks. Cancellation
/// wakes all clones; tasks check [`CancelToken::is_cancelled`] or await
/// [`CancelToken::cancelled`] and exit at the next safe boundary.
#[derive(Clone)]
pub struct CancelToken {
    tx: Arc<watch::Sender<bool>>,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    /// Creates a fresh, non-cancelled token.
    #[must_use]
    pub fn new() -> Self {
        let (tx, _) = watch::channel(false);
        Self { tx: Arc::new(tx) }
    }

    /// Signals cancellation to every clone.
    pub fn cancel(&self) {
        let _ = self.tx.send_replace(true);
    }

    /// Whether cancellation has been signalled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        *self.tx.borrow()
    }

    /// Resolves once cancellation has been signalled.
    pub async fn cancelled(&self) {
        let mut rx = self.tx.subscribe();
        if *rx.borrow() {
            return;
        }
        while rx.changed().await.is_ok() {
            if *rx.borrow() {
                return;
            }
        }
    }
}

/// Default coalesced tick persistence interval (`TICK_PERSIST_INTERVAL_MS`).
///
/// 15 s trades a wider tick-only crash window (RPO) for far less `save_lock`
/// saturation under high-speed ticks. Only background tick snapshots are
/// coalesced; mutations, session commands, catch-up checkpoints and shutdown
/// remain immediately durable.
pub const DEFAULT_TICK_PERSIST_INTERVAL_MS: u64 = 15_000;
/// Upper bound for exponential backoff between failed coalesced tick saves.
pub const MAX_TICK_PERSIST_RETRY_BACKOFF_MS: u64 = 30_000;

/// Whole-second-free real UTC clock in milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

pub(crate) fn persistence_error(message: impl std::fmt::Display) -> ApiError {
    ApiError::internal(format!("persistence failed: {message}"))
}

/// Result of a persistence attempt under the save/commit lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistOutcome {
    /// Snapshot was written to the store at this revision.
    Saved(u64),
    /// World matched the last saved fingerprint; no store write was needed.
    Unchanged(u64),
    /// Coalesced tick snapshot lost an optimistic revision race and was
    /// dropped; the newer stored revision is preserved and retry is pending.
    Stale {
        /// Revision the stale snapshot would have written.
        attempted: u64,
        /// Revision reported by the store as already persisted.
        stored: Option<u64>,
    },
}

impl PersistOutcome {
    pub(crate) fn revision(self) -> u64 {
        match self {
            Self::Saved(revision) | Self::Unchanged(revision) => revision,
            Self::Stale { attempted, .. } => attempted,
        }
    }
}

/// Policy for handling optimistic revision conflicts during a save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConflictPolicy {
    /// Surface conflicts as errors (mutations/explicit persistence).
    Strict,
    /// Drop stale coalesced tick saves without degrading readiness.
    CoalescedTick,
}

pub(crate) fn writer_lock_lost_error() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "writer_lock_lost",
        "This API instance no longer holds the PostgreSQL writer lock; restart it after confirming no other API writer is running",
    )
}

/// A snapshot prepared for persistence along with its bookkeeping markers.
#[derive(Debug)]
pub(crate) struct PreparedWorld {
    pub(crate) revision: u64,
    pub(crate) fingerprint: u64,
    pub(crate) snapshot: StoredWorld,
    pub(crate) serialized_bytes: u64,
    pub(crate) stored_bytes: u64,
    pub(crate) serialize_ms: u64,
    pub(crate) bumped_revision: bool,
}

impl From<PreparedSnapshot> for PreparedWorld {
    fn from(prepared: PreparedSnapshot) -> Self {
        Self {
            revision: prepared.revision,
            fingerprint: prepared.fingerprint,
            snapshot: prepared.snapshot,
            serialized_bytes: prepared.serialized_bytes,
            stored_bytes: prepared.stored_bytes,
            serialize_ms: prepared.serialize_ms,
            bumped_revision: prepared.bumped_revision,
        }
    }
}

/// Result of a committed idempotent mutation request.
#[derive(Debug)]
pub struct IdempotentCommit {
    /// HTTP status of the original response.
    pub status: StatusCode,
    /// Original JSON response body (including its original `revision`).
    pub body: Value,
    /// `true` when the response was replayed from the idempotency cache.
    pub replayed: bool,
    /// Revision persisted by (or originally persisted for) this request.
    pub revision: u64,
    /// World time (game milliseconds) at the committed mutation.
    pub world_time_ms: i64,
}
