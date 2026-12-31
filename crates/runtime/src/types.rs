//! Runtime value types, error helpers and idempotent-commit result.

use std::sync::Arc;

use engine::world::World;
use persistence::{Database, StoreError, StoredWorld, WorldStore};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;

use crate::error::RuntimeError;
use crate::snapshot::PreparedSnapshot;

/// Active persistence backend mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreMode {
    /// PostgreSQL-backed snapshot store.
    Postgres,
    /// Ephemeral in-memory store (tests/local development).
    Memory,
}

/// Database reachability state reported by the runtime facade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseHealth {
    /// Configured database answered the bounded probe.
    Ok,
    /// Configured database failed the bounded probe.
    Unavailable,
    /// No database is configured for this runtime state.
    NotConfigured,
}

/// Exclusive writer-lock state reported by the runtime facade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriterLockStatus {
    /// The active store has no cross-process writer guard.
    NotApplicable,
    /// The writer guard answered the bounded probe.
    Ok,
    /// The writer guard was lost or failed its bounded probe.
    Lost,
}

/// Connects a database handle using the shared bootstrap pool settings.
///
/// # Errors
///
/// Propagates [`StoreError::Database`] from the connection attempt.
pub async fn connect_database(url: &str) -> Result<Database, StoreError> {
    Database::connect(url).await
}

/// Runs the embedded migrations against `database`.
///
/// # Errors
///
/// Propagates [`StoreError::Migration`] from the migration runner.
pub async fn run_migrations(database: &Database) -> Result<(), StoreError> {
    database.run_migrations().await
}

/// Opens the world snapshot store for `database` as an opaque trait object.
#[must_use]
pub fn open_store(database: &Database) -> Arc<dyn WorldStore> {
    database.open_store()
}

/// Public summary of the single active session.
#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    /// Session id bound to the signed cookie.
    pub session_id: String,
    /// Playing profile id.
    pub profile_id: String,
    /// Playing profile display name.
    pub profile_name: String,
    /// Current online speed multiplier.
    pub speed: u64,
    /// Real UTC session start timestamp in milliseconds.
    pub started_at_ms: i64,
    /// Real UTC last heartbeat timestamp in milliseconds.
    pub last_heartbeat_ms: i64,
    /// Placeholder catch-up flag (Task 11 fills real catch-up).
    pub catching_up: bool,
    /// Profile actions recorded during this session.
    #[serde(default)]
    pub action_count: u64,
}

/// Builds the public session summary, if a session is active.
#[must_use]
pub fn session_info(world: &World) -> Option<SessionInfo> {
    let session = world.active_session.as_ref()?;
    let profile_name = world.profile(&session.profile_id).map_or_else(
        || session.profile_id.clone(),
        |profile| profile.name.clone(),
    );
    Some(SessionInfo {
        session_id: session.id.clone(),
        profile_id: session.profile_id.clone(),
        profile_name,
        speed: session.speed,
        started_at_ms: session.started_at_ms,
        last_heartbeat_ms: session.last_heartbeat_ms,
        catching_up: session.catching_up,
        action_count: session.action_count,
    })
}

/// Stored chunked catch-up task handle keyed by owning session token.
pub type CatchupTaskSlot = Arc<Mutex<Option<(String, JoinHandle<()>)>>>;

/// Latest volatile session heartbeat recorded outside `save_lock`.
///
/// Heartbeats update the live world under its mutex and also store the latest
/// timestamp here. Commit paths reconcile it by `session_id` before saving and
/// swapping a trial world so a heartbeat racing a commit is never reverted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeHeartbeat {
    /// Active session id this heartbeat belongs to.
    pub session_id: String,
    /// Real UTC timestamp of the heartbeat in milliseconds.
    pub last_heartbeat_ms: i64,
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

/// Wraps a persistence failure detail in [`RuntimeError::Persistence`].
pub fn persistence_error(message: impl std::fmt::Display) -> RuntimeError {
    RuntimeError::persistence(message.to_string())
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

pub(crate) const fn writer_lock_lost_error() -> RuntimeError {
    RuntimeError::writer_lock_lost()
}

/// A snapshot prepared for persistence along with its bookkeeping markers.
#[derive(Debug)]
pub struct PreparedWorld {
    /// World revision of the prepared snapshot.
    pub revision: u64,
    /// Canonical snapshot fingerprint.
    pub fingerprint: u64,
    /// Stored snapshot envelope.
    pub snapshot: StoredWorld,
    /// Uncompressed serialized snapshot bytes.
    pub serialized_bytes: u64,
    /// Compressed stored snapshot bytes.
    pub stored_bytes: u64,
    /// Serialization duration in milliseconds.
    pub serialize_ms: u64,
    /// Whether preparation bumped the persisted revision.
    pub bumped_revision: bool,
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
    /// Transport-neutral HTTP status code (numeric) of the original response.
    pub status: u16,
    /// Original JSON response body (including its original `revision`).
    pub body: Value,
    /// `true` when the response was replayed from the idempotency cache.
    pub replayed: bool,
    /// Revision persisted by (or originally persisted for) this request.
    pub revision: u64,
    /// World time (game milliseconds) at the committed mutation.
    pub world_time_ms: i64,
}
