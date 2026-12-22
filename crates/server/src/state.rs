//! Shared Axum application state and snapshot persistence helpers.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::FromRef;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::GameConfig;
use engine::world::World;
use persistence::{StoredWorld, WorldStore};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{Mutex, broadcast, watch};
use tokio::task::JoinHandle;

/// Stored chunked catch-up task handle keyed by owning session token.
pub type CatchupTaskSlot = Arc<Mutex<Option<(String, JoinHandle<()>)>>>;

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

use crate::error::ApiError;

/// Whole-second-free real UTC clock in milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

/// Deterministic 64-bit FNV-1a fingerprint of a serialized snapshot payload.
///
/// Used to detect volatile clock/session changes (sub-tick `world_time_ms`,
/// `last_clock_real_ms`, heartbeat timestamps) that do not bump the engine
/// revision, so [`AppState::persist_world`] can bump and save instead of
/// skipping them.
///
/// # Errors
///
/// Returns the underlying `serde_json` error when the value cannot be encoded.
pub fn snapshot_fingerprint(value: &Value) -> Result<u64, serde_json::Error> {
    let bytes = serde_json::to_vec(value)?;
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    Ok(hash)
}

fn persistence_error(message: impl std::fmt::Display) -> ApiError {
    ApiError::internal(format!("persistence failed: {message}"))
}

/// Cloneable state shared by every request and background task.
#[derive(Clone)]
pub struct AppState {
    /// Snapshot store (PostgreSQL or in-memory).
    pub store: Arc<dyn WorldStore>,
    /// Parsed catalog (`data/catalog.json`).
    pub catalog: Arc<Catalog>,
    /// Parsed content bundle (`data/content/*.json`).
    pub content: Arc<ContentBundle>,
    /// Parsed config anchors.
    pub config: Arc<GameConfig>,
    /// The single world behind an async mutex.
    pub world: Arc<Mutex<World>>,
    /// SSE broadcast channel of JSON event payloads.
    pub events: broadcast::Sender<Value>,
    /// Optional PostgreSQL pool for `/api/health`.
    pub db: Option<PgPool>,
    /// Root data directory (`DATA_DIR`).
    pub data_dir: PathBuf,
    /// Allowlisted image filenames served from `DATA_DIR/images`.
    pub allowed_images: Arc<BTreeSet<String>>,
    /// Constant-time compared operator bearer key.
    pub operator_key: Arc<String>,
    /// HMAC key for the signed `vault_session` cookie.
    pub session_secret: Arc<Vec<u8>>,
    /// Server crate version reported by `/api/health`.
    pub version: &'static str,
    /// Whether `/api/test/*` helper routes are registered (`TEST_HELPERS=1`).
    pub test_helpers: bool,
    /// Serializes snapshot saves so revisions persist in order.
    pub save_lock: Arc<Mutex<()>>,
    /// Revision of the last successfully persisted snapshot.
    pub last_saved_revision: Arc<AtomicU64>,
    /// Fingerprint of the last successfully persisted snapshot payload.
    pub last_saved_fingerprint: Arc<Mutex<Option<u64>>>,
    /// Cooperative shutdown token for ticker, idle watchdog and catch-up
    /// workers. Cancelled before the final snapshot save.
    pub shutdown: CancelToken,
    /// Currently spawned chunked catch-up worker keyed by session token.
    pub catchup_task: CatchupTaskSlot,
}

impl AppState {
    /// Broadcasts an SSE event payload; ignored when no clients are connected.
    pub fn broadcast(&self, event: Value) {
        let _ = self.events.send(event);
    }

    /// Persists the current world snapshot whenever its state changed since
    /// the last successful save. Saves are serialized through `save_lock`.
    ///
    /// The snapshot fingerprint catches volatile-only changes (sub-tick
    /// `world_time_ms`/`last_clock_real_ms`, session heartbeat timestamps)
    /// that do not bump the engine revision; in that case the world revision
    /// is bumped via [`World::bump_revision_for_persistence`] so the store's
    /// optimistic revision check still accepts the newer snapshot.
    ///
    /// # Errors
    ///
    /// Returns a generic `500 internal_error` error when the snapshot cannot
    /// be serialized or written (detail logged server-side).
    pub async fn persist_world(&self) -> Result<u64, ApiError> {
        let _guard = self.save_lock.lock().await;
        let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
        let last_fingerprint = *self.last_saved_fingerprint.lock().await;
        let (revision, fingerprint, snapshot) = {
            let mut world = self.world.lock().await;
            let mut value = world
                .to_snapshot_value()
                .map_err(|err| persistence_error(err.to_string()))?;
            let current_fingerprint =
                snapshot_fingerprint(&value).map_err(|err| persistence_error(err.to_string()))?;
            if world.revision <= last_revision && last_fingerprint == Some(current_fingerprint) {
                return Ok(world.revision);
            }
            if world.revision <= last_revision {
                world.bump_revision_for_persistence(last_revision);
                value = world
                    .to_snapshot_value()
                    .map_err(|err| persistence_error(err.to_string()))?;
            }
            let fingerprint =
                snapshot_fingerprint(&value).map_err(|err| persistence_error(err.to_string()))?;
            let snapshot = StoredWorld::from_world_value(value, now_ms())
                .map_err(|err| persistence_error(err.to_string()))?;
            (world.revision, fingerprint, snapshot)
        };
        self.store
            .save(snapshot)
            .await
            .map_err(|err| persistence_error(err.to_string()))?;
        self.last_saved_revision.store(revision, Ordering::SeqCst);
        *self.last_saved_fingerprint.lock().await = Some(fingerprint);
        Ok(revision)
    }

    /// Persists a revision-neutral catch-up checkpoint. Updates the stored
    /// snapshot and saved fingerprint bookkeeping when state changed without
    /// bumping `world.revision` (for example chunked progress/time inside one
    /// engine revision). Same-revision rows use [`WorldStore::save_checkpoint`]
    /// while strictly newer revisions use the normal optimistic save, so
    /// normal mutation persistence keeps its strict revision contract.
    ///
    /// # Errors
    ///
    /// Returns a generic `500 internal_error` error when serialization or the
    /// store fails (detail logged server-side).
    pub async fn persist_checkpoint(&self) -> Result<u64, ApiError> {
        let _guard = self.save_lock.lock().await;
        let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
        let last_fingerprint = *self.last_saved_fingerprint.lock().await;
        let (revision, fingerprint, snapshot, same_revision) = {
            let world = self.world.lock().await;
            let value = world
                .to_snapshot_value()
                .map_err(|err| persistence_error(err.to_string()))?;
            let current_fingerprint =
                snapshot_fingerprint(&value).map_err(|err| persistence_error(err.to_string()))?;
            if world.revision <= last_revision && last_fingerprint == Some(current_fingerprint) {
                return Ok(world.revision);
            }
            let snapshot = StoredWorld::from_world_value(value, now_ms())
                .map_err(|err| persistence_error(err.to_string()))?;
            (
                world.revision,
                current_fingerprint,
                snapshot,
                world.revision == last_revision,
            )
        };
        if same_revision {
            self.store
                .save_checkpoint(snapshot)
                .await
                .map_err(|err| persistence_error(err.to_string()))?;
        } else {
            self.store
                .save(snapshot)
                .await
                .map_err(|err| persistence_error(err.to_string()))?;
        }
        self.last_saved_revision.store(revision, Ordering::SeqCst);
        *self.last_saved_fingerprint.lock().await = Some(fingerprint);
        Ok(revision)
    }

    /// Replaces the world (operator reset): clears the stored row, saves the
    /// new snapshot, then swaps the in-memory world. Holding the world lock
    /// across the store update keeps the reset atomic from the perspective of
    /// concurrent commands. If clearing succeeds but saving the new snapshot
    /// fails, the old in-memory world is kept and the saved markers are reset
    /// so the next `persist_world` call retries instead of being skipped by
    /// stale revision/fingerprint bookkeeping.
    ///
    /// # Errors
    ///
    /// Returns a generic `500 internal_error` error when serialization or the
    /// store fails (detail logged server-side).
    pub async fn replace_world(&self, new_world: World) -> Result<u64, ApiError> {
        let _guard = self.save_lock.lock().await;
        let value = new_world
            .to_snapshot_value()
            .map_err(|err| persistence_error(err.to_string()))?;
        let fingerprint =
            snapshot_fingerprint(&value).map_err(|err| persistence_error(err.to_string()))?;
        let snapshot = StoredWorld::from_world_value(value, now_ms())
            .map_err(|err| persistence_error(err.to_string()))?;
        let revision = snapshot.revision;
        let mut world = self.world.lock().await;
        self.store
            .clear()
            .await
            .map_err(|err| persistence_error(err.to_string()))?;
        // The stored row is gone from here on. Reset bookkeeping before the
        // save so a failure cannot leave the old higher revision in place and
        // skip later persistence attempts.
        self.last_saved_revision.store(0, Ordering::SeqCst);
        *self.last_saved_fingerprint.lock().await = None;
        self.store
            .save(snapshot)
            .await
            .map_err(|err| persistence_error(err.to_string()))?;
        *world = new_world;
        self.last_saved_revision.store(revision, Ordering::SeqCst);
        *self.last_saved_fingerprint.lock().await = Some(fingerprint);
        Ok(revision)
    }
}

impl FromRef<AppState> for Arc<Catalog> {
    fn from_ref(state: &AppState) -> Self {
        Arc::clone(&state.catalog)
    }
}
