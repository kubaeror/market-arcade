//! Shared Axum application state and snapshot persistence helpers.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::FromRef;
use axum::http::StatusCode;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::GameConfig;
use engine::event_log::{AccountDelta, CommandLogMeta, MAX_EVENT_LOG_ACCOUNT_DELTAS, ReplayLog};
use engine::games::GamesCatalog;
use engine::idempotency::{IdempotencyEntry, IdempotencyState};
use engine::world::WORLD_SCHEMA_VERSION;
use engine::world::{World, WorldDelta, WorldMarker};
use persistence::{StoreError, StoredWorld, WorldStore, WriterGuard};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{Mutex, Notify, broadcast, watch};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::dto::SessionInfo;
use crate::observability::Observability;
use crate::session::{SessionClaims, verify_session};
pub use crate::snapshot::snapshot_fingerprint;
use crate::snapshot::{
    DeltaPrepOutcome, PersistenceStats, PersistenceStatsSnapshot, PreparedDelta, PreparedSnapshot,
    SnapshotPrepOutcome, patch_idempotency_snapshot, prepare_checkpoint_snapshot_off_executor,
    prepare_delta_off_executor, prepare_snapshot_off_executor,
    prepare_unconditional_snapshot_off_executor,
};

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
use crate::catalog_index::CatalogIndex;

/// Default coalesced tick persistence interval (`TICK_PERSIST_INTERVAL_MS`).
///
/// 15 s trades a wider tick-only crash window (RPO) for far less `save_lock`
/// saturation under high-speed ticks. Only background tick snapshots are
/// coalesced; mutations, session commands, catch-up checkpoints and shutdown
/// remain immediately durable.
pub const DEFAULT_TICK_PERSIST_INTERVAL_MS: u64 = 15_000;
/// Upper bound for exponential backoff between failed coalesced tick saves.
pub const MAX_TICK_PERSIST_RETRY_BACKOFF_MS: u64 = 30_000;
use crate::error::ApiError;
use crate::hardening::HardeningState;
use crate::projection::{ProjectionCache, ProjectionSnapshot};
use crate::sse::SseHub;

/// Whole-second-free real UTC clock in milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

fn persistence_error(message: impl std::fmt::Display) -> ApiError {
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
    fn revision(self) -> u64 {
        match self {
            Self::Saved(revision) | Self::Unchanged(revision) => revision,
            Self::Stale { attempted, .. } => attempted,
        }
    }
}

/// Policy for handling optimistic revision conflicts during a save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConflictPolicy {
    /// Surface conflicts as errors (mutations/explicit persistence).
    Strict,
    /// Drop stale coalesced tick saves without degrading readiness.
    CoalescedTick,
}

fn writer_lock_lost_error() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "writer_lock_lost",
        "This API instance no longer holds the PostgreSQL writer lock; restart it after confirming no other API writer is running",
    )
}

/// A snapshot prepared for persistence along with its bookkeeping markers.
#[derive(Debug)]
struct PreparedWorld {
    revision: u64,
    fingerprint: u64,
    snapshot: StoredWorld,
    serialized_bytes: u64,
    stored_bytes: u64,
    serialize_ms: u64,
    bumped_revision: bool,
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

/// One cached precomputed market-list row (owned scalar fields so it can be
/// reused across requests until the world revision changes).
#[derive(Debug, Clone)]
pub(crate) struct MarketListCoreRow {
    pub(crate) sku_index: usize,
    pub(crate) listed: i64,
    pub(crate) effective_price: i64,
    pub(crate) reference_price_cents: i64,
    pub(crate) best_bid_cents: Option<i64>,
    pub(crate) best_ask_cents: Option<i64>,
    pub(crate) discount_bps: Option<i64>,
    pub(crate) spread_bps: Option<i64>,
    pub(crate) volume_24h_qty: u64,
    pub(crate) volume_24h_gross_cents: i64,
}

/// Bounded revision/viewer-keyed cache of the all-SKU market-list price scan.
/// Catalog scan quotes depend only on the world revision (sub-tick clock
/// advances do not alter prices), so repeated filtered/sorted/paginated market
/// requests in the same revision reuse this compact row set.
#[derive(Debug, Default)]
pub(crate) struct MarketListCoreCache {
    entries: VecDeque<(u64, Option<String>, Arc<Vec<MarketListCoreRow>>)>,
}

impl MarketListCoreCache {
    const MAX_ENTRIES: usize = 4;

    pub(crate) fn get(
        &self,
        revision: u64,
        viewer: Option<&str>,
    ) -> Option<Arc<Vec<MarketListCoreRow>>> {
        self.entries
            .iter()
            .rev()
            .find(|(entry_revision, entry_viewer, _)| {
                *entry_revision == revision && entry_viewer.as_deref() == viewer
            })
            .map(|(_, _, rows)| Arc::clone(rows))
    }

    pub(crate) fn insert(
        &mut self,
        revision: u64,
        viewer: Option<&str>,
        rows: Arc<Vec<MarketListCoreRow>>,
    ) {
        self.entries.retain(|(entry_revision, entry_viewer, _)| {
            !(*entry_revision == revision && entry_viewer.as_deref() == viewer)
        });
        while self.entries.len() >= Self::MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries
            .push_back((revision, viewer.map(str::to_string), rows));
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Bounded revision-keyed cache of compact Screener rows. At most two
/// revision/viewer snapshots are retained so memory stays bounded while
/// repeated Screener queries in one revision avoid rebuilding all rows.
#[derive(Debug, Default)]
pub struct ScreenerCache {
    entries: VecDeque<ScreenerCacheEntry>,
}

#[derive(Debug)]
struct ScreenerCacheEntry {
    revision: u64,
    world_time_ms: i64,
    viewer: Option<String>,
    rows: Arc<Vec<crate::dto::screener::ScreenerRow>>,
    consensus_count: usize,
}

impl ScreenerCache {
    const MAX_ENTRIES: usize = 2;

    /// Returns a cached Screener snapshot for the exact world revision,
    /// world time and viewer, if retained.
    pub(crate) fn get(
        &self,
        revision: u64,
        world_time_ms: i64,
        viewer: Option<&str>,
    ) -> Option<(Arc<Vec<crate::dto::screener::ScreenerRow>>, usize)> {
        self.entries
            .iter()
            .rev()
            .find(|entry| {
                entry.revision == revision
                    && entry.world_time_ms == world_time_ms
                    && entry.viewer.as_deref() == viewer
            })
            .map(|entry| (Arc::clone(&entry.rows), entry.consensus_count))
    }

    /// Stores a newly built snapshot, replacing an identical key and evicting
    /// the oldest entry when full.
    pub(crate) fn insert(
        &mut self,
        revision: u64,
        world_time_ms: i64,
        viewer: Option<&str>,
        rows: Arc<Vec<crate::dto::screener::ScreenerRow>>,
        consensus_count: usize,
    ) {
        self.entries.retain(|entry| {
            !(entry.revision == revision
                && entry.world_time_ms == world_time_ms
                && entry.viewer.as_deref() == viewer)
        });
        while self.entries.len() >= Self::MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(ScreenerCacheEntry {
            revision,
            world_time_ms,
            viewer: viewer.map(str::to_string),
            rows,
            consensus_count,
        });
    }

    /// Clears all cached snapshots (operator world replacement).
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Bounded revision-keyed cache of operator economy aggregate metrics. At
/// most two revision/time snapshots are retained so repeated operator reads in
/// one revision avoid rebuilding the aggregate while memory stays bounded.
#[derive(Debug, Default)]
pub struct EconomyMetricsCache {
    entries: VecDeque<EconomyMetricsCacheEntry>,
}

#[derive(Debug)]
struct EconomyMetricsCacheEntry {
    revision: u64,
    world_time_ms: i64,
    snapshot: Arc<crate::dto::OperatorEconomyMetricsSnapshot>,
}

impl EconomyMetricsCache {
    /// Maximum retained revision snapshots.
    pub const MAX_ENTRIES: usize = 2;

    /// Returns a cached snapshot for the exact revision and world time.
    pub(crate) fn get(
        &self,
        revision: u64,
        world_time_ms: i64,
    ) -> Option<Arc<crate::dto::OperatorEconomyMetricsSnapshot>> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.revision == revision && entry.world_time_ms == world_time_ms)
            .map(|entry| Arc::clone(&entry.snapshot))
    }

    /// Stores a newly built snapshot, replacing an identical key and evicting
    /// the oldest entry when full.
    pub(crate) fn insert(
        &mut self,
        revision: u64,
        world_time_ms: i64,
        snapshot: Arc<crate::dto::OperatorEconomyMetricsSnapshot>,
    ) {
        self.entries
            .retain(|entry| !(entry.revision == revision && entry.world_time_ms == world_time_ms));
        while self.entries.len() >= Self::MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(EconomyMetricsCacheEntry {
            revision,
            world_time_ms,
            snapshot,
        });
    }

    /// Clears all cached snapshots (operator world replacement).
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Shared state for coalesced tick persistence: one pending flag, a single
/// worker, and the last attempt timestamp used as the cadence fence.
pub struct TickPersistControl {
    pending: AtomicBool,
    stop: AtomicBool,
    last_attempt_ms: AtomicI64,
    consecutive_failures: AtomicU64,
    notify: Notify,
    stop_notify: Notify,
    task: StdMutex<Option<JoinHandle<()>>>,
}

impl Default for TickPersistControl {
    fn default() -> Self {
        Self {
            pending: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            last_attempt_ms: AtomicI64::new(0),
            consecutive_failures: AtomicU64::new(0),
            notify: Notify::new(),
            stop_notify: Notify::new(),
            task: StdMutex::new(None),
        }
    }
}

impl TickPersistControl {
    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn is_pending(&self) -> bool {
        self.pending.load(Ordering::SeqCst)
    }

    /// Waits for a coalesced persistence request or worker shutdown.
    async fn wait_for_request(&self) {
        tokio::select! {
            biased;
            () = self.stop_notify.notified() => {},
            () = self.notify.notified() => {},
        }
    }

    /// Waits up to `wait_ms` while still waking promptly on shutdown.
    async fn wait_for_cadence_or_stop(&self, wait_ms: u64) {
        if wait_ms == 0 {
            return;
        }
        tokio::select! {
            biased;
            () = self.stop_notify.notified() => {},
            () = tokio::time::sleep(Duration::from_millis(wait_ms)) => {},
        }
    }
}

impl AppState {
    /// Records a failed snapshot save so readiness probes fail closed.
    ///
    /// Callers must hold `save_lock` so the readiness marker is ordered with
    /// every other save/replace/commit completion and can never be overwritten
    /// out of order by a concurrent persisted attempt.
    pub(crate) fn mark_persistence_failed(&self) {
        self.last_persistence_failed.store(true, Ordering::SeqCst);
    }

    /// Clears the failed-save marker after a successful snapshot save.
    ///
    /// Callers must hold `save_lock` (see [`Self::mark_persistence_failed`]).
    pub(crate) fn mark_persistence_ok(&self) {
        self.last_persistence_failed.store(false, Ordering::SeqCst);
    }

    fn saved_fingerprint(&self) -> Option<u64> {
        *self
            .last_saved_fingerprint
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn set_saved_fingerprint(&self, fingerprint: Option<u64>) {
        *self
            .last_saved_fingerprint
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = fingerprint;
    }

    fn saved_marker(&self) -> Option<WorldMarker> {
        self.last_saved_marker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set_saved_marker(&self, marker: Option<WorldMarker>) {
        *self
            .last_saved_marker
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = marker;
    }

    fn current_persist_epoch(&self) -> u64 {
        self.persist_epoch.load(Ordering::SeqCst)
    }

    /// Marks persisted-state bookkeeping as changed. Callers must hold
    /// `save_lock`.
    fn bump_persist_epoch(&self) {
        self.persist_epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// Current retry cadence for coalesced tick persistence. Successful saves
    /// use `TICK_PERSIST_INTERVAL_MS`; consecutive failed coalesced saves
    /// back off exponentially (base, 2×, 4×, …) up to
    /// [`MAX_TICK_PERSIST_RETRY_BACKOFF_MS`] (or the configured base if larger).
    fn tick_persist_effective_interval_ms(&self) -> u64 {
        let base = self.tick_persist_interval_ms.max(1);
        let failures = self
            .tick_persist
            .consecutive_failures
            .load(Ordering::SeqCst);
        if failures <= 1 {
            return base;
        }
        let exponent = u32::try_from(failures.saturating_sub(1).min(20)).unwrap_or(20);
        let cap = MAX_TICK_PERSIST_RETRY_BACKOFF_MS.max(base);
        base.saturating_mul(1_u64 << exponent).min(cap)
    }

    /// Records a heartbeat on the active session without acquiring
    /// `save_lock`. The update lands in both the live world and the volatile
    /// runtime cache under the world mutex so a concurrent commit swapping a
    /// trial world cloned before this call reconciles it instead of dropping it.
    ///
    /// # Errors
    ///
    /// Returns the structured `catching_up`, session mismatch/no-active-session
    /// or profile-retired API errors.
    pub async fn heartbeat_session(
        &self,
        claims: &SessionClaims,
        now_ms: i64,
    ) -> Result<(u64, i64, SessionInfo), ApiError> {
        let mut world = self.world.lock().await;
        if world.restart_catchup_pending() {
            return Err(crate::error::catching_up_error());
        }
        verify_session(&world, claims)?;
        world
            .heartbeat(&claims.session_id, now_ms)
            .map_err(ApiError::from)?;
        let session = crate::views::session_info(&world).ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "no_active_session",
                "No active session",
            )
        })?;
        self.record_runtime_heartbeat(&claims.session_id, now_ms);
        Ok((world.revision, world.world_time_ms, session))
    }

    pub(crate) fn record_runtime_heartbeat(&self, session_id: &str, last_heartbeat_ms: i64) {
        *self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(RuntimeHeartbeat {
            session_id: session_id.to_string(),
            last_heartbeat_ms,
        });
    }

    pub(crate) fn clear_runtime_heartbeat(&self) {
        *self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Reconciles the volatile runtime heartbeat into `world` when it belongs
    /// to the same active session, keeping the maximum timestamp. A runtime
    /// heartbeat for a different (or no longer active) session is discarded so
    /// a stale session id can never extend a newer session. Calls that mutate
    /// the live world happen under its mutex so reconciliation is ordered with
    /// heartbeats and swaps.
    ///
    /// The runtime cache lock is held across the match and clear so a
    /// concurrent heartbeat recorded for a newer session cannot be wiped
    /// between inspecting a stale entry and clearing it.
    pub(crate) fn merge_runtime_heartbeat(&self, world: &mut World) {
        let mut runtime = self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let matches = runtime.as_ref().is_some_and(|entry| {
            world
                .active_session
                .as_ref()
                .is_some_and(|session| session.id == entry.session_id)
        });
        if matches {
            if let (Some(entry), Some(session)) = (runtime.as_ref(), world.active_session.as_mut())
                && entry.last_heartbeat_ms > session.last_heartbeat_ms
            {
                session.last_heartbeat_ms = entry.last_heartbeat_ms;
            }
        } else {
            *runtime = None;
        }
    }

    /// Best-effort merge of the runtime heartbeat into an owned trial world
    /// before persistence. A mismatch must not clear the shared cache because
    /// the trial may be discarded on a failed save and the live world still
    /// owns that heartbeat; authoritative swaps call
    /// [`Self::merge_runtime_heartbeat`] under the live world mutex.
    pub(crate) fn merge_runtime_heartbeat_into_trial(&self, world: &mut World) {
        let runtime = self
            .runtime_heartbeat
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = runtime.as_ref() else {
            return;
        };
        if let Some(session) = world.active_session.as_mut()
            && session.id == entry.session_id
            && entry.last_heartbeat_ms > session.last_heartbeat_ms
        {
            session.last_heartbeat_ms = entry.last_heartbeat_ms;
        }
    }
}

/// Cloneable state shared by every request and background task.
#[derive(Clone)]
pub struct AppState {
    /// Snapshot store (PostgreSQL or in-memory).
    pub store: Arc<dyn WorldStore>,
    /// Exclusive writer guard for this process (`Some` for PostgreSQL, `None`
    /// for the single-process in-memory store). Held until shutdown's final
    /// snapshot save completes.
    pub writer_guard: Option<Arc<dyn WriterGuard>>,
    /// Parsed catalog (`data/catalog.json`).
    pub catalog: Arc<Catalog>,
    /// Precomputed lookup index over the immutable catalog.
    pub(crate) catalog_index: Arc<CatalogIndex>,
    /// Parsed content bundle (`data/content/*.json`).
    pub content: Arc<ContentBundle>,
    /// Parsed config anchors.
    pub config: Arc<GameConfig>,
    /// Optional validated offline `PriceBook` loaded once at bootstrap.
    pub pricebook: Option<Arc<crate::pricebook::LoadedPriceBook>>,
    /// Optional validated games runtime catalog loaded once at bootstrap.
    pub games_catalog: Option<Arc<GamesCatalog>>,
    /// The single world behind an async mutex.
    pub world: Arc<Mutex<World>>,
    /// Legacy raw SSE broadcast channel of JSON event payloads.
    ///
    /// Kept for existing white-box tests/back-compat; production `/api/events`
    /// and replay/resync use [`Self::event_hub`]. `/api/metrics` reports
    /// `event_hub.subscriber_count()` rather than `events.receiver_count()`
    /// (the legacy channel is not subscribed by SSE).
    pub events: broadcast::Sender<Value>,
    /// SSE hub with monotonic ids, bounded replay ring and lag resync.
    pub event_hub: Arc<SseHub>,
    /// Optional PostgreSQL pool for `/api/health` and `/api/ready`.
    pub db: Option<PgPool>,
    /// Root data directory (`DATA_DIR`).
    pub data_dir: PathBuf,
    /// Allowlisted image filenames served from `DATA_DIR/images`.
    pub allowed_images: Arc<BTreeSet<String>>,
    /// Constant-time compared operator bearer key.
    pub operator_key: Arc<String>,
    /// HMAC key for the signed `vault_session` cookie.
    pub session_secret: Arc<Vec<u8>>,
    /// Server crate version reported by `/api/health` and `/api/ready`.
    pub version: &'static str,
    /// Whether `/api/test/*` helper routes are registered (`TEST_HELPERS=1`).
    pub test_helpers: bool,
    /// Serializes snapshot commits/saves so mutations and persisted revisions
    /// stay totally ordered. Mutating handlers/background saves acquire this
    /// before touching the world, while reads only use `world`. The coalesced
    /// tick persistence worker takes this lock around capture (with the world
    /// mutex) and final write/bookkeeping, so its off-lock serialization/final
    /// store I/O avoid ticker engine contention; capture can still wait behind
    /// a ticker slice on `world`, and that wait is reported as world-lock wait
    /// rather than `persist_save_lock_wait_ms`, though it still counts toward
    /// total save latency.
    pub save_lock: Arc<Mutex<()>>,
    /// Serializes ticker slices with trial-based world commits (mutations,
    /// catch-up finish, operator reset) so a tick slice cannot interleave
    /// between a commit's world clone and its trial swap. The ticker takes this
    /// lock plus `world` but never `save_lock`; the coalesced tick persistence
    /// worker takes `save_lock` but never this lock. Global lock order is
    /// `tick_commit_lock` -> `save_lock` -> `world`.
    pub tick_commit_lock: Arc<Mutex<()>>,
    /// Revision of the last successfully persisted snapshot.
    pub last_saved_revision: Arc<AtomicU64>,
    /// Fingerprint of the last successfully persisted snapshot payload.
    /// Accessed only while holding `save_lock`, so a standard mutex avoids an
    /// extra async cancellation point after a successful store write.
    pub last_saved_fingerprint: Arc<StdMutex<Option<u64>>>,
    /// Cheap COW partition marker of the last successfully persisted world
    /// state. Used to skip full serialization for unchanged worlds while still
    /// detecting direct mutations (generation/raw comparison).
    pub last_saved_marker: Arc<StdMutex<Option<WorldMarker>>>,
    /// Monotonic epoch bumped under `save_lock` whenever persisted-state
    /// bookkeeping (`last_saved_revision`/fingerprint/marker) changes. Off-lock
    /// coalesced tick preparation captures it and drops stale snapshots if a
    /// concurrent commit, checkpoint or reset updated the durable identity.
    pub persist_epoch: Arc<AtomicU64>,
    /// Whether the persisted snapshot baseline uses the current snapshot
    /// schema version. Legacy snapshots hydrated in memory to the current
    /// schema cannot accept new-schema journal deltas until a full checkpoint
    /// replaces the old-schema baseline row.
    pub journal_schema_ready: Arc<AtomicBool>,
    /// Set when the most recent snapshot save failed; cleared only after a
    /// subsequent successful store save (not by replays/no-ops/probes).
    /// Drives `GET /api/ready`.
    pub last_persistence_failed: Arc<AtomicBool>,
    /// Lock-free persistence counters (saves/failures/stale/coalesced, byte
    /// counts, durations and lock wait/hold stats) for readiness health,
    /// logs and the `/api/metrics` hook.
    pub persistence_stats: Arc<PersistenceStats>,
    /// Coalesced tick persistence cadence in milliseconds.
    pub tick_persist_interval_ms: u64,
    /// Single-flight, latest-wins coalesced tick persistence control.
    pub tick_persist: Arc<TickPersistControl>,
    /// Set when the chunked catch-up worker exits unexpectedly while its
    /// session/restart recovery is still catching up; drives readiness failure
    /// until restart/new worker.
    pub catchup_failed: Arc<AtomicBool>,
    /// Volatile last heartbeat recorded without `save_lock`; reconciled with a
    /// world by matching `session_id` at save/swap/idle boundaries.
    pub(crate) runtime_heartbeat: Arc<StdMutex<Option<RuntimeHeartbeat>>>,
    /// Cooperative shutdown token shared by the ticker, idle watchdog,
    /// writer-lock keepalive, coalesced tick persistence worker and catch-up
    /// workers. Cancelled before draining persistence and the final snapshot.
    pub shutdown: CancelToken,
    /// Currently spawned chunked catch-up worker keyed by session token (empty
    /// token for startup/restart recovery).
    pub catchup_task: CatchupTaskSlot,
    /// Count of expensive read-model builds executed after conditional-GET
    /// misses (observability and tests proving 304 responses avoid work).
    pub read_model_builds: Arc<AtomicU64>,
    /// Bounded revision-keyed compact Screener row cache.
    pub(crate) screener_cache: Arc<StdMutex<ScreenerCache>>,
    /// Bounded revision-keyed market-list all-SKU price scan cache.
    pub(crate) market_list_core_cache: Arc<StdMutex<MarketListCoreCache>>,
    /// Bounded revision-keyed operator economy aggregate cache.
    pub(crate) economy_metrics_cache: Arc<StdMutex<EconomyMetricsCache>>,
    /// Bounded revision-keyed projection cache (serialized list read models).
    pub projections: Arc<ProjectionCache>,
    /// Bounded structured command/event log with deterministic replay (T51).
    pub event_log: Arc<StdMutex<ReplayLog>>,
    /// Cheap persistence marker of the world state represented by the event log
    /// head; a mismatch (external tick/clock/catch-up mutation) triggers a
    /// deterministic rebase before the next logged command.
    pub(crate) event_log_marker: Arc<StdMutex<Option<WorldMarker>>>,
    /// Runtime hardening state: trusted-proxy/session/lifetime config,
    /// bounded rate limiters and active SSE subscriber counter.
    pub hardening: Arc<HardeningState>,
    /// Process observability: metrics counters, request-id/access-log state,
    /// client-error rate limiter and process start time.
    pub observability: Arc<Observability>,
}

impl AppState {
    /// Broadcasts an SSE event payload; ignored when no clients are connected.
    /// The hub assigns the epoch-qualified monotonic event id and retains the
    /// event for replay; the legacy raw channel is also fed for existing tests.
    pub fn broadcast(&self, event: Value) {
        self.observability.metrics().record_broadcast();
        self.event_hub.publish(event.clone());
        let _ = self.events.send(event);
    }

    fn event_log_head_revision(&self) -> u64 {
        self.event_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .head_revision()
    }

    fn event_log_base_world(
        &self,
        base_revision: u64,
        world: &World,
        marker: &WorldMarker,
    ) -> Option<World> {
        let marker_matches = self
            .event_log_marker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            == Some(marker);
        (self.event_log_head_revision() != base_revision || !marker_matches).then(|| world.clone())
    }

    fn bot_actor_for_id(world: &World, id: &str) -> Option<String> {
        world
            .bots
            .bots
            .values()
            .find(|bot| bot.actor_id == id || bot.id == id)
            .map(|bot| bot.actor_id.clone())
    }

    fn infer_event_venue(delta: &WorldDelta) -> Option<&'static str> {
        for (field, venue) in [
            ("market", "market"),
            ("vault", "vault"),
            ("quiet", "quiet"),
            ("exchange", "exchange"),
            ("wanted", "wanted"),
            ("lots", "lots"),
            ("predictions", "predictions"),
            ("credit", "credit"),
            ("office", "office"),
            ("games", "games"),
            ("active_session", "session"),
            ("speed", "session"),
            ("operator_paused", "operator"),
            ("profiles", "profiles"),
            ("ledger", "economy"),
        ] {
            if delta.sets.contains_key(field) || delta.removes.iter().any(|key| key == field) {
                return Some(venue);
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn record_event_log_command(
        &self,
        command: &str,
        explicit_meta: Option<&CommandLogMeta>,
        base_revision: u64,
        base_world: Option<&World>,
        base_next_ledger_id: u64,
        base_next_tape_id: u64,
        delta: Option<&WorldDelta>,
        after_world: &World,
    ) {
        let Some(delta) = delta else {
            return;
        };
        let account_deltas: Vec<AccountDelta> =
            if let Some(meta) = explicit_meta.filter(|meta| !meta.account_deltas.is_empty()) {
                meta.account_deltas.clone()
            } else {
                after_world
                    .ledger
                    .iter()
                    .filter(|entry| entry.id >= base_next_ledger_id)
                    .take(MAX_EVENT_LOG_ACCOUNT_DELTAS)
                    .map(|entry| {
                        AccountDelta::new(
                            &entry.profile_id,
                            entry.wallet,
                            entry.kind,
                            entry.amount_cents,
                            entry.balance_after_cents,
                        )
                    })
                    .collect()
            };
        let mut refs = BTreeMap::new();
        let mut fields: Vec<String> = delta
            .sets
            .keys()
            .chain(delta.removes.iter())
            .cloned()
            .collect();
        fields.sort();
        fields.dedup();
        if !fields.is_empty() {
            refs.insert("fields".to_string(), fields.join(","));
        }
        if let Some(first) = account_deltas.first() {
            refs.insert("profile_id".to_string(), first.profile_id.clone());
        }
        let mut account_id = explicit_meta
            .and_then(|meta| meta.account_id.clone())
            .or_else(|| account_deltas.first().map(|delta| delta.profile_id.clone()));
        let mut agent_id = explicit_meta.and_then(|meta| meta.agent_id.clone());
        if agent_id.is_none() {
            for delta in &account_deltas {
                if let Some(actor) = Self::bot_actor_for_id(after_world, &delta.profile_id) {
                    agent_id = Some(actor);
                    break;
                }
            }
        }
        let mut venue = explicit_meta
            .and_then(|meta| meta.venue.clone())
            .or_else(|| Self::infer_event_venue(delta).map(str::to_string));
        let mut sku_slots = 0usize;
        for tape in after_world
            .tape
            .entries
            .iter()
            .filter(|entry| entry.id >= base_next_tape_id)
        {
            if venue.is_none() {
                venue = Some(tape.venue.as_str().to_string());
            }
            if account_id.is_none() {
                account_id = (!tape.buyer_id.is_empty())
                    .then(|| tape.buyer_id.clone())
                    .or_else(|| (!tape.seller_id.is_empty()).then(|| tape.seller_id.clone()));
            }
            if agent_id.is_none() {
                agent_id = Self::bot_actor_for_id(after_world, &tape.buyer_id)
                    .or_else(|| Self::bot_actor_for_id(after_world, &tape.seller_id));
            }
            if sku_slots < 4 && !tape.sku.is_empty() {
                let key = if sku_slots == 0 {
                    "sku".to_string()
                } else {
                    format!("sku_{}", sku_slots + 1)
                };
                refs.entry(key).or_insert_with(|| tape.sku.clone());
                sku_slots = sku_slots.saturating_add(1);
            }
        }
        if let Some(meta) = explicit_meta {
            for (key, value) in &meta.refs {
                refs.insert(key.clone(), value.clone());
            }
        }
        if !refs.contains_key("base_id")
            && let Some((_, sku)) = refs
                .iter()
                .find(|(key, _)| key.as_str() == "sku" || key.starts_with("sku_"))
            && let Some(meta) = after_world.catalog.sku(sku)
            && !meta.base_id.is_empty()
        {
            refs.insert("base_id".to_string(), meta.base_id.clone());
        }
        let final_command = explicit_meta
            .map(|meta| meta.command.trim())
            .filter(|value| !value.is_empty())
            .unwrap_or(command);
        let meta = CommandLogMeta {
            command: final_command.to_string(),
            agent_id,
            account_id,
            venue,
            amount_cents: explicit_meta.and_then(|meta| meta.amount_cents),
            refs,
            account_deltas,
        };
        let mut log = self
            .event_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(base) = base_world {
            if let Err(err) = log.rebase_to_world(base) {
                warn!(%err, "event log rebase failed");
                return;
            }
        } else if log.head_revision() != base_revision
            && let Err(err) = log.rebase_to_world(after_world)
        {
            warn!(%err, "event log rebase failed");
            return;
        }
        match log.record_command(&meta, delta, after_world) {
            Ok(_) => {
                *self
                    .event_log_marker
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) =
                    Some(after_world.persistence_marker());
            }
            Err(err) => {
                warn!(%err, command, "event log command capture failed");
            }
        }
    }

    fn log_command_name<'a>(explicit: Option<&'a str>, delta: Option<&WorldDelta>) -> &'a str {
        if let Some(command) = explicit {
            return command;
        }
        let Some(delta) = delta else {
            return "state.commit";
        };
        for (field, name) in [
            ("profiles", "profile.mutation"),
            ("market", "market.mutation"),
            ("vault", "vault.mutation"),
            ("quiet", "quiet.mutation"),
            ("exchange", "exchange.mutation"),
            ("wanted", "wanted.mutation"),
            ("lots", "lots.mutation"),
            ("predictions", "predictions.mutation"),
            ("credit", "credit.mutation"),
            ("ledger", "economy.ledger"),
            ("operator_paused", "operator.pause"),
            ("speed", "session.speed"),
        ] {
            if delta.sets.contains_key(field) || delta.removes.iter().any(|key| key == field) {
                return name;
            }
        }
        "state.commit"
    }

    /// Records one expensive read-model build (conditional-GET miss).
    pub fn record_read_model_build(&self) {
        self.read_model_builds.fetch_add(1, Ordering::Relaxed);
    }

    /// Looks up a cached serialized projection for `(key, revision, world_time)`.
    #[must_use]
    pub fn projection_get(
        &self,
        key: &str,
        revision: u64,
        world_time_ms: i64,
    ) -> Option<Arc<[u8]>> {
        self.projections.get(key, revision, world_time_ms)
    }

    /// Serializes and caches a projection body outside the world lock.
    ///
    /// # Errors
    ///
    /// Returns a structured internal error when serialization fails.
    pub fn projection_put<T: serde::Serialize>(
        &self,
        key: &str,
        revision: u64,
        world_time_ms: i64,
        value: &T,
    ) -> Result<Arc<[u8]>, ApiError> {
        self.projections.put(key, revision, world_time_ms, value)
    }

    /// Snapshot of projection cache/read counters.
    #[must_use]
    pub fn projection_metrics(&self) -> ProjectionSnapshot {
        self.projections.snapshot()
    }

    /// Snapshot of the shared persistence counters.
    #[must_use]
    pub fn persistence_metrics(&self) -> PersistenceStatsSnapshot {
        self.persistence_stats.snapshot()
    }

    /// Requests a coalesced tick-boundary save (non-blocking). Multiple
    /// requests between flush attempts fold into one pending save; the worker
    /// captures the latest world at flush time, so at most one snapshot is
    /// ever pending and memory is bounded.
    pub fn request_tick_persist(&self) {
        self.persistence_stats.record_tick_request();
        if self.tick_persist.pending.swap(true, Ordering::SeqCst) {
            self.persistence_stats.record_tick_coalesced();
        } else {
            self.tick_persist.notify.notify_one();
        }
    }

    /// Whether a coalesced tick save is pending.
    #[must_use]
    pub fn tick_persist_pending(&self) -> bool {
        self.tick_persist.is_pending()
    }

    /// Whether a coalesced tick flush is currently due at `now_ms` according
    /// to the effective cadence/backoff interval.
    fn tick_persist_due(&self, now_ms: i64) -> bool {
        if !self.tick_persist.is_pending() {
            return false;
        }
        let interval = i64::try_from(self.tick_persist_effective_interval_ms()).unwrap_or(i64::MAX);
        let last_attempt = self.tick_persist.last_attempt_ms.load(Ordering::SeqCst);
        last_attempt == 0 || now_ms.saturating_sub(last_attempt) >= interval
    }

    /// Runs a coalesced tick save if one is pending and the effective
    /// cadence/backoff has elapsed at fake-clock time `now_ms`. Tests use
    /// this deterministic clock hook; the production worker uses
    /// [`Self::flush_tick_persist_due_now`], which reads the wall clock once
    /// at flush entry for both the due check and the recorded attempt
    /// timestamp.
    ///
    /// Only the brief world capture and final store write/bookkeeping hold
    /// `save_lock`; canonical serialization and compression run off the
    /// commit lock so ticker slices are not stalled by snapshot encoding.
    pub fn flush_tick_persist_if_due(
        &self,
        now_ms: i64,
    ) -> impl Future<Output = Option<Result<PersistOutcome, ApiError>>> + '_ {
        Box::pin(async move {
            if !self.tick_persist_due(now_ms) {
                return None;
            }
            self.flush_tick_persist(now_ms).await
        })
    }

    /// Production worker path: reads the wall clock once at flush entry before
    /// the pending/due check so the due decision and recorded attempt timestamp
    /// use the same reading rather than a timestamp stale from an earlier
    /// wait.
    pub fn flush_tick_persist_due_now(
        &self,
    ) -> impl Future<Output = Option<Result<PersistOutcome, ApiError>>> + '_ {
        Box::pin(async move {
            let now = now_ms();
            if !self.tick_persist_due(now) {
                return None;
            }
            self.flush_tick_persist(now).await
        })
    }

    async fn flush_tick_persist(&self, now_ms: i64) -> Option<Result<PersistOutcome, ApiError>> {
        if !self.tick_persist.pending.swap(false, Ordering::SeqCst) {
            return None;
        }
        self.tick_persist
            .last_attempt_ms
            .store(now_ms.max(1), Ordering::SeqCst);
        self.persistence_stats.record_tick_flush();
        let outcome = self.persist_coalesced_tick().await;
        match &outcome {
            Ok(PersistOutcome::Saved(revision)) => {
                self.tick_persist
                    .consecutive_failures
                    .store(0, Ordering::SeqCst);
                debug!(
                    revision,
                    duration_ms = self.persistence_metrics().last_save_duration_ms,
                    bytes = self.persistence_metrics().last_serialized_bytes,
                    stored_bytes = self.persistence_metrics().last_stored_bytes,
                    "coalesced tick snapshot persisted"
                );
            }
            Ok(PersistOutcome::Unchanged(revision)) => {
                self.tick_persist
                    .consecutive_failures
                    .store(0, Ordering::SeqCst);
                debug!(revision, "coalesced tick snapshot already persisted");
            }
            Ok(PersistOutcome::Stale { attempted, stored }) => {
                // A newer revision was already persisted. Re-arm so the next
                // cadence saves the latest coherent world; never surface to
                // clients and never degrade readiness.
                self.tick_persist
                    .consecutive_failures
                    .store(0, Ordering::SeqCst);
                self.tick_persist.pending.store(true, Ordering::SeqCst);
                debug!(
                    attempted,
                    ?stored,
                    "coalesced tick snapshot dropped as stale"
                );
            }
            Err(err) => {
                // Failed tick saves degrade readiness (via persist path) and
                // re-arm for a bounded exponential-backoff retry. Log at warn
                // only for the first consecutive failure to avoid outage log
                // churn; subsequent retries stay at debug while readiness
                // remains failed until a save succeeds.
                let failures = self
                    .tick_persist
                    .consecutive_failures
                    .fetch_add(1, Ordering::SeqCst)
                    .saturating_add(1);
                self.tick_persist.pending.store(true, Ordering::SeqCst);
                let retry_delay_ms = self.tick_persist_effective_interval_ms();
                if failures == 1 {
                    warn!(
                        ?err,
                        failures,
                        retry_delay_ms,
                        "coalesced tick snapshot persist failed; retry scheduled"
                    );
                } else {
                    debug!(
                        ?err,
                        failures,
                        retry_delay_ms,
                        "coalesced tick snapshot retry failed; backing off"
                    );
                }
            }
        }
        Some(outcome)
    }

    /// Starts the single coalesced tick persistence worker if no worker is
    /// running and the state has not been shut down. Returns `true` when a
    /// worker was started, `false` for a duplicate start or after
    /// [`Self::shutdown_persistence`] (shutdown is terminal for this
    /// `AppState`; construct/boot a fresh state to restart). The handle stays
    /// on `AppState` so shutdown drains it cooperatively instead of aborting
    /// an in-flight store write.
    pub fn start_tick_persist_worker(&self) -> bool {
        let mut slot = self
            .tick_persist
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.tick_persist.is_stopped() || slot.is_some() {
            return false;
        }
        let state = self.clone();
        let handle = tokio::spawn(async move {
            loop {
                let control = Arc::clone(&state.tick_persist);
                if control.is_stopped() || state.shutdown.is_cancelled() {
                    break;
                }
                if !control.is_pending() {
                    tokio::select! {
                        biased;
                        () = state.shutdown.cancelled() => break,
                        () = control.wait_for_request() => {}
                    }
                    if control.is_stopped() {
                        break;
                    }
                }
                while control.is_pending()
                    && !control.is_stopped()
                    && !state.shutdown.is_cancelled()
                {
                    let now = now_ms();
                    let interval = i64::try_from(state.tick_persist_effective_interval_ms())
                        .unwrap_or(i64::MAX);
                    let last_attempt = control.last_attempt_ms.load(Ordering::SeqCst);
                    let wait_ms = if last_attempt == 0 {
                        0
                    } else {
                        let elapsed = now.saturating_sub(last_attempt);
                        u64::try_from(interval.saturating_sub(elapsed).max(0)).unwrap_or(0)
                    };
                    if wait_ms > 0 {
                        tokio::select! {
                            biased;
                            () = state.shutdown.cancelled() => break,
                            () = control.wait_for_cadence_or_stop(wait_ms) => {}
                        }
                    }
                    if control.is_stopped() || state.shutdown.is_cancelled() {
                        break;
                    }
                    let _ = state.flush_tick_persist_due_now().await;
                }
            }
        });
        *slot = Some(handle);
        true
    }

    /// Stops the coalesced tick persistence worker and waits for any in-flight
    /// save to complete so the final shutdown snapshot sees fully updated
    /// bookkeeping and never overlaps an aborted write. Pending unsaved tick
    /// state is left dirty for the caller's final `persist_world`. The drain
    /// await has no internal timeout and is bounded by the store/database
    /// timeout and the compose stop grace period; shutdown is terminal, so
    /// later `start_tick_persist_worker` calls are no-ops.
    pub async fn shutdown_persistence(&self) {
        self.tick_persist.stop.store(true, Ordering::SeqCst);
        self.tick_persist.stop_notify.notify_one();
        self.tick_persist.notify.notify_one();
        let handle = {
            let mut slot = self
                .tick_persist
                .task
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            slot.take()
        };
        if let Some(handle) = handle
            && let Err(err) = handle.await
            && err.is_panic()
        {
            warn!(?err, "tick persistence worker panicked during shutdown");
        }
    }

    /// Whether this process currently owns a healthy writer guard, or whether
    /// the backend has no cross-process writer guard (memory store).
    #[must_use]
    pub fn writer_lock_healthy(&self) -> bool {
        self.writer_guard
            .as_ref()
            .is_none_or(|guard| guard.is_healthy())
    }

    /// Fails closed when this instance lost the exclusive database writer
    /// lock so it cannot diverge from or overwrite a replacement writer.
    ///
    /// # Errors
    ///
    /// Returns HTTP 503 `writer_lock_lost` when the guard exists and is
    /// unhealthy.
    pub(crate) fn ensure_writer_lock_healthy(&self) -> Result<(), ApiError> {
        if self.writer_lock_healthy() {
            Ok(())
        } else {
            Err(writer_lock_lost_error())
        }
    }

    /// Actively probes the writer guard immediately before a store write so a
    /// lost advisory-lock connection cannot slip through the keepalive window.
    async fn probe_writer_lock_writable(&self) -> Result<(), ApiError> {
        if let Some(guard) = &self.writer_guard {
            let was_healthy = guard.is_healthy();
            if let Err(err) = guard.check_health().await {
                if was_healthy {
                    tracing::warn!(
                        %err,
                        "PostgreSQL writer advisory lock lost during persistence; rejecting write"
                    );
                }
                return Err(writer_lock_lost_error());
            }
        }
        Ok(())
    }

    /// Probes the writer guard for readiness and keepalive reporting.
    ///
    /// # Errors
    ///
    /// Propagates [`persistence::StoreError::WriterLockLost`] when the guard
    /// is lost or its connection probe fails.
    pub async fn check_writer_lock(&self) -> Result<(), persistence::StoreError> {
        if let Some(guard) = &self.writer_guard {
            guard.check_health().await?;
        }
        Ok(())
    }

    /// Aborts and awaits the active chunked catch-up worker, if any.
    pub async fn abort_catchup_task(&self) {
        let handle = {
            let mut slot = self.catchup_task.lock().await;
            slot.take().map(|(_, handle)| handle)
        };
        if let Some(handle) = handle {
            handle.abort();
            let _ = handle.await;
        }
    }

    /// Marks catch-up failed when the worker exited while its session is still
    /// in `catching_up` state (or restart recovery progress is still pending),
    /// so readiness fails closed instead of leaving wedged catch-up with no
    /// worker. `session_id` is `None` for startup/restart recovery workers.
    pub(crate) async fn mark_catchup_failed_if_stuck(&self, session_id: Option<&str>) {
        let stuck = {
            let world = self.world.lock().await;
            match session_id {
                Some(session_id) => world
                    .active_session
                    .as_ref()
                    .is_some_and(|session| session.id == session_id && session.catching_up),
                None => world.restart_catchup_pending(),
            }
        };
        if stuck && !self.catchup_failed.swap(true, Ordering::SeqCst) {
            tracing::error!(
                session_id = session_id.unwrap_or("<startup-recovery>"),
                "chunked catch-up worker exited while catch-up is still pending; /api/ready will fail until restart"
            );
        }
    }

    /// Clears the catch-up failure marker when a new worker or world is
    /// installed.
    pub(crate) fn clear_catchup_failed(&self) {
        self.catchup_failed.store(false, Ordering::SeqCst);
    }

    /// Graceful shutdown ordering: cancel and join background workers
    /// (ticker/idle/keepalive/catch-up) cooperatively, drain the coalesced tick
    /// persistence worker, attempt the final snapshot save (revision-neutral
    /// checkpoint when catch-up progress is still pending, otherwise normal
    /// persistence), then release the exclusive writer guard. The guard is
    /// released even when the final save fails; the lock connection's close
    /// releases the session advisory lock in all error paths.
    ///
    /// # Errors
    ///
    /// Returns the final snapshot persistence error, if any.
    pub async fn finalize_shutdown(&self, workers: Vec<JoinHandle<()>>) -> Result<u64, ApiError> {
        crate::clock::shutdown_background_tasks(self, workers).await;
        let catchup_pending = self.world.lock().await.catchup_in_progress();
        let result = if catchup_pending {
            self.persist_checkpoint().await
        } else {
            self.persist_world().await
        };
        if let Some(guard) = &self.writer_guard
            && let Err(err) = guard.release().await
        {
            tracing::warn!(%err, "failed to release PostgreSQL writer advisory lock");
        }
        result
    }

    /// Persists the current world snapshot whenever its state changed since
    /// the last successful save. Saves are serialized through `save_lock`.
    /// The world lock is held only to clone a consistent snapshot; JSON
    /// serialization runs on Tokio's blocking pool and the store write is
    /// awaited without holding the world mutex.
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
    pub fn persist_world(&self) -> impl Future<Output = Result<u64, ApiError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let outcome = self.persist_world_locked(ConflictPolicy::Strict).await?;
            Ok(outcome.revision())
        })
    }

    /// Persists a revision-neutral catch-up checkpoint. Updates the stored
    /// snapshot and saved fingerprint bookkeeping when state changed without
    /// bumping `world.revision` (for example chunked progress or clock/time
    /// inside one engine revision). Same-revision rows use
    /// [`WorldStore::save_checkpoint`] while strictly newer revisions use the
    /// normal optimistic [`WorldStore::save`], so normal mutation persistence
    /// keeps its stricter contract. Bookkeeping, readiness markers and
    /// persistence metrics follow the same transaction as [`Self::persist_world`].
    ///
    /// # Errors
    ///
    /// Returns a generic `500 internal_error` error when serialization or the
    /// store fails (detail logged server-side).
    #[allow(clippy::too_many_lines)]
    pub fn persist_checkpoint(&self) -> impl Future<Output = Result<u64, ApiError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let world_wait = Instant::now();
            let mut world = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            let hold_start = Instant::now();
            self.merge_runtime_heartbeat(&mut world);
            let captured = world.clone();
            let saved_marker = Some(captured.persistence_marker());
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world);
            self.persistence_stats.record_full_snapshot_serialize();
            let prep =
                prepare_checkpoint_snapshot_off_executor(captured, last_revision, last_fingerprint)
                    .await;
            let prepared = match prep {
                Ok(prepared) => prepared,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            let Some(prepared) = prepared else {
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                self.persistence_stats.record_skipped_unchanged();
                return Ok(last_revision);
            };
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = if prepared.revision == last_revision {
                self.store.save_checkpoint(prepared.snapshot).await
            } else {
                self.store.save(prepared.snapshot).await
            };
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()));
            }
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(saved_marker);
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            Ok(prepared.revision)
        })
    }

    /// Atomically finishes a deferred catch-up phase and persists its
    /// resulting snapshot before swapping the trial world in. Progress stays
    /// visible to readers (and in the stored row) until the final persisted
    /// state is safely installed, so `catching_up` never reports completion
    /// ahead of the durable snapshot. Uses revision-neutral checkpoint save
    /// semantics when the phase did not bump the engine revision.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors and returns generic `500 internal_error`
    /// errors on serialization/writer-lock/store failure (trial discarded).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn commit_catchup_finish<'a, T, F>(
        &'a self,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), ApiError>> + 'a
    where
        F: FnOnce(&mut World) -> Result<T, ApiError> + 'a,
    {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let _tick_commit_guard = self.tick_commit_lock.lock().await;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let world_wait = Instant::now();
            let mut trial = {
                let world = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(world_wait.elapsed());
                let hold = Instant::now();
                let cloned = world.clone();
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                cloned
            };
            let value = apply(&mut trial)?;
            self.merge_runtime_heartbeat_into_trial(&mut trial);
            let world_time_ms = trial.world_time_ms;
            let trial_revision = trial.revision;
            let saved_marker = Some(trial.persistence_marker());
            self.persistence_stats.record_full_snapshot_serialize();
            let prep = prepare_checkpoint_snapshot_off_executor(
                trial.clone(),
                last_revision,
                last_fingerprint,
            )
            .await;
            let prepared = match prep {
                Ok(prepared) => prepared,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            let Some(prepared) = prepared else {
                self.persistence_stats.record_skipped_unchanged();
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                let wait = Instant::now();
                let mut world = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(wait.elapsed());
                let hold = Instant::now();
                self.merge_runtime_heartbeat(&mut trial);
                *world = trial;
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                return Ok((value, trial_revision, world_time_ms));
            };
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = if prepared.revision == last_revision {
                self.store.save_checkpoint(prepared.snapshot).await
            } else {
                self.store.save(prepared.snapshot).await
            };
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()));
            }
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(saved_marker.clone());
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            let wait = Instant::now();
            let mut world = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(wait.elapsed());
            let hold = Instant::now();
            self.merge_runtime_heartbeat(&mut trial);
            *world = trial;
            self.persistence_stats
                .record_world_lock_hold(hold.elapsed());
            drop(world);
            Ok((value, prepared.revision, world_time_ms))
        })
    }

    /// Persists one coalesced tick snapshot without holding `save_lock` during
    /// canonical serialization/compression. Capture and final store write +
    /// bookkeeping run under `save_lock`; the captured durable identity
    /// (`persist_epoch` plus last-saved revision/fingerprint/marker) must still
    /// match under the final lock and the prepared revision must be newer than
    /// the current saved revision. Otherwise a concurrent commit, same-revision
    /// checkpoint or operator reset won the race and the stale snapshot is
    /// dropped (re-armed by [`Self::flush_tick_persist`]) without touching
    /// bookkeeping or the store.
    #[allow(clippy::too_many_lines)]
    fn persist_coalesced_tick(
        &self,
    ) -> impl Future<Output = Result<PersistOutcome, ApiError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let (
                last_revision,
                last_fingerprint,
                captured_saved_marker,
                captured_epoch,
                captured_revision,
                marker_matches,
                captured,
            ) = {
                let save_wait = Instant::now();
                let _guard = self.save_lock.lock().await;
                self.ensure_writer_lock_healthy()?;
                self.persistence_stats
                    .record_save_lock_wait(save_wait.elapsed());
                let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
                let last_fingerprint = self.saved_fingerprint();
                let captured_saved_marker = self.saved_marker();
                let captured_epoch = self.current_persist_epoch();
                let world_wait = Instant::now();
                let mut world = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(world_wait.elapsed());
                self.merge_runtime_heartbeat(&mut world);
                let current_marker = world.persistence_marker();
                let marker_matches = captured_saved_marker.as_ref() == Some(&current_marker);
                let captured_revision = world.revision;
                let hold_start = Instant::now();
                let captured = world.clone();
                self.persistence_stats
                    .record_world_lock_hold(hold_start.elapsed());
                drop(world);
                (
                    last_revision,
                    last_fingerprint,
                    captured_saved_marker,
                    captured_epoch,
                    captured_revision,
                    marker_matches,
                    captured,
                )
            };
            let mut captured = captured;
            if marker_matches && self.store.journal_len().await.unwrap_or(0) == 0 {
                self.persistence_stats.record_skipped_unchanged();
                debug!(captured_revision, "coalesced tick snapshot unchanged");
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            if captured.online_batch_pending() {
                self.persistence_stats.record_skipped_unchanged();
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            self.persistence_stats.record_full_snapshot_serialize();
            let prep =
                prepare_snapshot_off_executor(captured, last_revision, last_fingerprint).await;
            let SnapshotPrepOutcome { world, prepared } = match prep {
                Ok(outcome) => outcome,
                Err(message) => {
                    let save_wait = Instant::now();
                    let _guard = self.save_lock.lock().await;
                    self.persistence_stats
                        .record_save_lock_wait(save_wait.elapsed());
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            captured = world;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            self.ensure_writer_lock_healthy()?;
            let current_saved = self.last_saved_revision.load(Ordering::SeqCst);
            let identity_matches = self.current_persist_epoch() == captured_epoch
                && current_saved == last_revision
                && self.saved_fingerprint() == last_fingerprint
                && self.saved_marker() == captured_saved_marker;
            let Some(prepared) = prepared else {
                if !identity_matches {
                    self.persistence_stats
                        .record_skipped_stale(attempt_start.elapsed());
                    debug!(
                        attempted = captured_revision,
                        stored = current_saved,
                        "coalesced tick snapshot dropped as stale after concurrent commit"
                    );
                    return Ok(PersistOutcome::Stale {
                        attempted: captured_revision,
                        stored: Some(current_saved),
                    });
                }
                self.set_saved_marker(Some(captured.persistence_marker()));
                self.bump_persist_epoch();
                self.persistence_stats.record_skipped_unchanged();
                let revision = captured_revision.max(current_saved);
                debug!(revision, "coalesced tick snapshot unchanged");
                return Ok(PersistOutcome::Unchanged(revision));
            };
            if !identity_matches || prepared.revision <= current_saved {
                self.persistence_stats
                    .record_skipped_stale(attempt_start.elapsed());
                debug!(
                    attempted = prepared.revision,
                    stored = current_saved,
                    "coalesced tick snapshot dropped as stale after concurrent commit"
                );
                return Ok(PersistOutcome::Stale {
                    attempted: prepared.revision,
                    stored: Some(current_saved),
                });
            }
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            let saved_marker = Some(captured.persistence_marker());
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            match save_result {
                Ok(()) => {
                    self.last_saved_revision
                        .store(prepared.revision, Ordering::SeqCst);
                    self.set_saved_fingerprint(Some(prepared.fingerprint));
                    self.set_saved_marker(saved_marker);
                    self.journal_schema_ready.store(true, Ordering::SeqCst);
                    self.bump_persist_epoch();
                    self.mark_persistence_ok();
                    self.persistence_stats
                        .record_success(attempt_start.elapsed(), now_ms());
                    if prepared.bumped_revision {
                        let wait = Instant::now();
                        let mut live = self.world.lock().await;
                        self.persistence_stats
                            .record_world_lock_wait(wait.elapsed());
                        let hold = Instant::now();
                        if live.revision < prepared.revision {
                            live.revision = prepared.revision;
                        }
                        self.persistence_stats
                            .record_world_lock_hold(hold.elapsed());
                    }
                    Ok(PersistOutcome::Saved(prepared.revision))
                }
                Err(StoreError::RevisionConflict { stored, .. }) => {
                    self.persistence_stats
                        .record_skipped_stale(attempt_start.elapsed());
                    if let Some(stored) = stored
                        && stored > current_saved
                    {
                        self.last_saved_revision.store(stored, Ordering::SeqCst);
                        self.set_saved_fingerprint(None);
                        self.set_saved_marker(None);
                        self.bump_persist_epoch();
                    }
                    debug!(
                        attempted = prepared.revision,
                        ?stored,
                        "coalesced tick snapshot skipped as stale"
                    );
                    Ok(PersistOutcome::Stale {
                        attempted: prepared.revision,
                        stored,
                    })
                }
                Err(err) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failure(attempt_start.elapsed(), now_ms());
                    Err(persistence_error(err.to_string()))
                }
            }
        })
    }

    #[allow(clippy::too_many_lines)]
    fn persist_world_locked(
        &self,
        conflict_policy: ConflictPolicy,
    ) -> impl Future<Output = Result<PersistOutcome, ApiError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let world_wait = Instant::now();
            let mut world = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            self.merge_runtime_heartbeat(&mut world);
            let current_marker = world.persistence_marker();
            let saved_marker = self.saved_marker();
            let marker_matches = saved_marker.as_ref() == Some(&current_marker);
            let captured_revision = world.revision;
            if marker_matches && conflict_policy == ConflictPolicy::Strict {
                drop(world);
                self.persistence_stats.record_skipped_unchanged();
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            let hold_start = Instant::now();
            let captured = world.clone();
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world);
            if conflict_policy == ConflictPolicy::CoalescedTick && captured.online_batch_pending() {
                // A bounded online tick batch applied intermediate slices whose
                // single revision bump is still pending. Defer the coalesced
                // save until the batch finalizes so persistence cannot bump the
                // live revision an extra time (which would diverge from an
                // unlimited advance). The batch's final request re-arms saving.
                self.persistence_stats.record_skipped_unchanged();
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            if marker_matches && self.store.journal_len().await.unwrap_or(0) == 0 {
                self.persistence_stats.record_skipped_unchanged();
                if conflict_policy == ConflictPolicy::CoalescedTick {
                    debug!(captured_revision, "coalesced tick snapshot unchanged");
                }
                return Ok(PersistOutcome::Unchanged(captured_revision));
            }
            self.persistence_stats.record_full_snapshot_serialize();
            let prep =
                prepare_snapshot_off_executor(captured, last_revision, last_fingerprint).await;
            let SnapshotPrepOutcome {
                world: captured,
                prepared,
            } = match prep {
                Ok(outcome) => outcome,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            let Some(prepared) = prepared else {
                let revision = if captured.revision >= captured_revision {
                    captured.revision
                } else {
                    captured_revision
                };
                self.set_saved_marker(Some(captured.persistence_marker()));
                self.bump_persist_epoch();
                self.persistence_stats.record_skipped_unchanged();
                if conflict_policy == ConflictPolicy::CoalescedTick {
                    debug!(revision, "coalesced tick snapshot unchanged");
                }
                return Ok(PersistOutcome::Unchanged(revision));
            };
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            let saved_marker = Some(captured.persistence_marker());
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            match save_result {
                Ok(()) => {
                    // Update durable bookkeeping/readiness immediately after the
                    // store write commits, before awaiting the world lock, so a
                    // cancellation while waiting cannot leave `last_saved_*`
                    // stale and block later saves with RevisionConflict.
                    self.last_saved_revision
                        .store(prepared.revision, Ordering::SeqCst);
                    self.set_saved_fingerprint(Some(prepared.fingerprint));
                    self.set_saved_marker(saved_marker);
                    self.journal_schema_ready.store(true, Ordering::SeqCst);
                    self.bump_persist_epoch();
                    self.mark_persistence_ok();
                    self.persistence_stats
                        .record_success(attempt_start.elapsed(), now_ms());
                    if prepared.bumped_revision {
                        let wait = Instant::now();
                        let mut live = self.world.lock().await;
                        self.persistence_stats
                            .record_world_lock_wait(wait.elapsed());
                        let hold = Instant::now();
                        if live.revision < prepared.revision {
                            live.revision = prepared.revision;
                        }
                        self.persistence_stats
                            .record_world_lock_hold(hold.elapsed());
                    }
                    Ok(PersistOutcome::Saved(prepared.revision))
                }
                Err(StoreError::RevisionConflict { stored, .. })
                    if conflict_policy == ConflictPolicy::CoalescedTick =>
                {
                    self.persistence_stats
                        .record_skipped_stale(attempt_start.elapsed());
                    if let Some(stored) = stored
                        && stored > self.last_saved_revision.load(Ordering::SeqCst)
                    {
                        self.last_saved_revision.store(stored, Ordering::SeqCst);
                        self.set_saved_fingerprint(None);
                        self.set_saved_marker(None);
                        self.bump_persist_epoch();
                    }
                    debug!(
                        attempted = prepared.revision,
                        ?stored,
                        "coalesced tick snapshot skipped as stale"
                    );
                    Ok(PersistOutcome::Stale {
                        attempted: prepared.revision,
                        stored,
                    })
                }
                Err(err) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failure(attempt_start.elapsed(), now_ms());
                    Err(persistence_error(err.to_string()))
                }
            }
        })
    }

    /// Atomically applies a mutating command and persists the resulting
    /// snapshot.
    ///
    /// The command runs on a cloned trial world while the commit/save lock is
    /// held, so no other mutation or background tick can interleave. The trial
    /// is serialized off the world lock and async executor, saved to the store
    /// before it replaces the live in-memory world, and only then swapped in.
    /// A persistence failure discards the trial: balances, orders, profiles,
    /// revision and tick state stay identical to the pre-request snapshot and
    /// the caller receives a structured `500 internal_error`. The returned
    /// revision is the revision that was actually persisted. Use
    /// [`AppState::commit_mutation_if`] for commands that can legitimately be
    /// a no-op; this helper always treats the command as a mutation and
    /// persists volatile clock changes too.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub async fn commit_mutation<T, F>(&self, apply: F) -> Result<(T, u64, i64), ApiError>
    where
        F: FnOnce(&mut World) -> Result<T, ApiError>,
    {
        self.commit_mutation_logged(None, |world| Ok((apply(world)?, true)))
            .await
    }

    /// Like [`AppState::commit_mutation`] but records an explicit command name
    /// in the bounded event/trace log (T51).
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub async fn commit_mutation_command<T, F>(
        &self,
        command: &str,
        apply: F,
    ) -> Result<(T, u64, i64), ApiError>
    where
        F: FnOnce(&mut World) -> Result<T, ApiError>,
    {
        self.commit_mutation_logged(Some(command), |world| Ok((apply(world)?, true)))
            .await
    }

    /// Named variant of [`AppState::commit_mutation_if`] for the event/trace
    /// log command name.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub fn commit_mutation_command_if<'a, T, F>(
        &'a self,
        command: &'a str,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), ApiError>> + 'a
    where
        F: FnOnce(&mut World) -> Result<(T, bool), ApiError> + 'a,
    {
        self.commit_mutation_logged(Some(command), apply)
    }

    /// Like [`AppState::commit_mutation`] but the closure reports whether it
    /// actually changed the world. When it returns `changed == false`, the
    /// trial is discarded without snapshot serialization, store write, or
    /// swapping, and volatile clock/heartbeat changes are not persisted. The
    /// live world `revision`/`world_time_ms` are returned.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub fn commit_mutation_if<'a, T, F>(
        &'a self,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), ApiError>> + 'a
    where
        F: FnOnce(&mut World) -> Result<(T, bool), ApiError> + 'a,
    {
        self.commit_mutation_logged(None, apply)
    }

    #[allow(clippy::too_many_lines)]
    fn commit_mutation_logged<'a, T, F>(
        &'a self,
        command: Option<&'a str>,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), ApiError>> + 'a
    where
        F: FnOnce(&mut World) -> Result<(T, bool), ApiError> + 'a,
    {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let _tick_commit_guard = self.tick_commit_lock.lock().await;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let saved_marker = self.saved_marker();
            let world_wait = Instant::now();
            let world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            let hold_start = Instant::now();
            let current_marker = world_guard.persistence_marker();
            let journal_marker = if self.store.supports_journal()
                && self.journal_schema_ready.load(Ordering::SeqCst)
                && world_guard.revision == last_revision
                && saved_marker.as_ref() == Some(&current_marker)
            {
                Some(current_marker.clone())
            } else {
                None
            };
            let cow_bytes_before = engine::cow::partition_copy_bytes();
            let mut trial = world_guard.clone();
            let base_revision = world_guard.revision;
            let base_world_time = world_guard.world_time_ms;
            let base_next_ledger_id = world_guard.next_ledger_id;
            let base_next_tape_id = world_guard.tape.next_id;
            let base_log_world =
                self.event_log_base_world(base_revision, &world_guard, &current_marker);
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world_guard);
            let (value, changed) = apply(&mut trial)?;
            if !changed {
                return Ok((value, base_revision, base_world_time));
            }
            self.merge_runtime_heartbeat_into_trial(&mut trial);
            if let Some(marker) = journal_marker {
                let prep =
                    prepare_delta_off_executor(trial, marker, last_revision, WORLD_SCHEMA_VERSION)
                        .await;
                let DeltaPrepOutcome {
                    world: mut trial,
                    prepared,
                } = match prep {
                    Ok(outcome) => outcome,
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_journal_failure(attempt_start.elapsed());
                        return Err(persistence_error(message));
                    }
                };
                let Some(prepared) = prepared else {
                    self.persistence_stats.record_journal_skipped_unchanged();
                    return Ok((value, trial.revision, trial.world_time_ms));
                };
                let PreparedDelta {
                    stored,
                    delta,
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                } = prepared;
                let world_time_ms = trial.world_time_ms;
                let persisted_revision = stored.revision;
                let cow_copy_bytes =
                    engine::cow::partition_copy_bytes().saturating_sub(cow_bytes_before);
                self.persistence_stats.record_journal_prepared(
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                    cow_copy_bytes,
                );
                self.ensure_writer_lock_healthy()?;
                self.probe_writer_lock_writable().await?;
                let append_result = self.store.append_delta(stored).await;
                if let Err(err) = append_result {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_journal_failure(attempt_start.elapsed());
                    return Err(persistence_error(err.to_string()));
                }
                let saved_marker = Some(trial.persistence_marker());
                self.last_saved_revision
                    .store(persisted_revision, Ordering::SeqCst);
                self.set_saved_fingerprint(None);
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                self.mark_persistence_ok();
                self.persistence_stats
                    .record_journal_success(attempt_start.elapsed(), uncompressed_bytes);
                let wait = Instant::now();
                let mut world_guard = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(wait.elapsed());
                let hold = Instant::now();
                self.merge_runtime_heartbeat(&mut trial);
                let command_name = Self::log_command_name(command, Some(&delta)).to_string();
                self.record_event_log_command(
                    &command_name,
                    None,
                    base_revision,
                    base_log_world.as_ref(),
                    base_next_ledger_id,
                    base_next_tape_id,
                    Some(&delta),
                    &trial,
                );
                *world_guard = trial;
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                drop(world_guard);
                return Ok((value, persisted_revision, world_time_ms));
            }
            self.persistence_stats.record_full_snapshot_serialize();
            let prep = prepare_snapshot_off_executor(trial, last_revision, last_fingerprint).await;
            let SnapshotPrepOutcome {
                world: trial,
                prepared,
            } = match prep {
                Ok(outcome) => outcome,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
            };
            let Some(prepared) = prepared else {
                self.persistence_stats.record_skipped_unchanged();
                return Ok((value, trial.revision, trial.world_time_ms));
            };
            let mut trial = trial;
            let log_delta = trial
                .delta_since(&current_marker, last_revision)
                .ok()
                .flatten();
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let world_time_ms = trial.world_time_ms;
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()));
            }
            // Bookkeeping and readiness reflect the committed store write
            // before awaiting the world lock for the trial swap. If this task
            // is cancelled during that lock wait, the next save sees the new
            // last_saved revision and bumps past it (bounded single-process
            // healing; see docs/ARCHITECTURE cancellation note).
            let saved_marker = Some(trial.persistence_marker());
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(saved_marker);
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            let wait = Instant::now();
            let mut world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(wait.elapsed());
            let hold = Instant::now();
            self.merge_runtime_heartbeat(&mut trial);
            let command_name = Self::log_command_name(command, log_delta.as_ref()).to_string();
            self.record_event_log_command(
                &command_name,
                None,
                base_revision,
                base_log_world.as_ref(),
                base_next_ledger_id,
                base_next_tape_id,
                log_delta.as_ref(),
                &trial,
            );
            *world_guard = trial;
            self.persistence_stats
                .record_world_lock_hold(hold.elapsed());
            drop(world_guard);
            Ok((value, prepared.revision, world_time_ms))
        })
    }

    /// Applies a mutating command with optional client idempotency-key
    /// caching, committing the mutation and its cached response atomically.
    ///
    /// * `profile_id`/`scope`/`key` scope the cache so one profile cannot
    ///   observe another profile's response and endpoints do not collide.
    /// * A retry with the same key/profile/scope and `request_hash` returns the
    ///   original response with `replayed: true` without saving or mutating.
    /// * Reusing the key with a different request body returns
    ///   `409 idempotency_key_reused`.
    /// * `validate` runs before cache lookup (session/ownership checks) so a
    ///   replay still requires a valid active session.
    /// * Without a key this behaves like [`AppState::commit_mutation`], built
    ///   through `build` to produce the JSON body.
    /// * Cache hits are checked on the live world before cloning, so replays
    ///   do not pay the trial-clone cost.
    /// * Only mutating successes are cached: a successful command that leaves
    ///   the world byte-identical is returned but not stored in the cache
    ///   (all five wired endpoints always mutate/bump revision on success).
    ///
    /// # Errors
    ///
    /// Propagates validation/command errors and returns generic `500` errors
    /// on serialization or store failure (with no in-memory mutation).
    #[allow(clippy::too_many_arguments)]
    pub fn commit_idempotent_mutation<'a, T, V, F, B>(
        &'a self,
        profile_id: &'a str,
        scope: &'a str,
        key: Option<&'a str>,
        request_hash: u64,
        status: StatusCode,
        validate: V,
        apply: F,
        build: B,
    ) -> impl Future<Output = Result<IdempotentCommit, ApiError>> + 'a
    where
        V: FnOnce(&World) -> Result<(), ApiError> + 'a,
        F: FnOnce(&mut World) -> Result<T, ApiError> + 'a,
        B: FnOnce(T, u64, i64) -> Result<Value, ApiError> + 'a,
    {
        self.commit_idempotent_mutation_inner(
            profile_id,
            scope,
            key,
            request_hash,
            status,
            validate,
            apply,
            build,
            None,
        )
    }

    /// Like [`AppState::commit_idempotent_mutation`] with explicit sanitized
    /// structured command metadata (venue/refs/amount) for the event trace log.
    ///
    /// # Errors
    ///
    /// Propagates validation/command errors and returns generic `500` errors
    /// on serialization or store failure (with no in-memory mutation).
    #[allow(clippy::too_many_arguments)]
    pub fn commit_idempotent_mutation_with_metadata<'a, T, V, F, B>(
        &'a self,
        profile_id: &'a str,
        scope: &'a str,
        key: Option<&'a str>,
        request_hash: u64,
        status: StatusCode,
        validate: V,
        apply: F,
        build: B,
        metadata: CommandLogMeta,
    ) -> impl Future<Output = Result<IdempotentCommit, ApiError>> + 'a
    where
        V: FnOnce(&World) -> Result<(), ApiError> + 'a,
        F: FnOnce(&mut World) -> Result<T, ApiError> + 'a,
        B: FnOnce(T, u64, i64) -> Result<Value, ApiError> + 'a,
    {
        self.commit_idempotent_mutation_inner(
            profile_id,
            scope,
            key,
            request_hash,
            status,
            validate,
            apply,
            build,
            Some(metadata),
        )
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn commit_idempotent_mutation_inner<'a, T, V, F, B>(
        &'a self,
        profile_id: &'a str,
        scope: &'a str,
        key: Option<&'a str>,
        request_hash: u64,
        status: StatusCode,
        validate: V,
        apply: F,
        build: B,
        metadata: Option<CommandLogMeta>,
    ) -> impl Future<Output = Result<IdempotentCommit, ApiError>> + 'a
    where
        V: FnOnce(&World) -> Result<(), ApiError> + 'a,
        F: FnOnce(&mut World) -> Result<T, ApiError> + 'a,
        B: FnOnce(T, u64, i64) -> Result<Value, ApiError> + 'a,
    {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let _tick_commit_guard = self.tick_commit_lock.lock().await;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let saved_marker = self.saved_marker();
            let world_wait = Instant::now();
            let world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            validate(&world_guard)?;
            if let Some(key) = key
                && let Some(entry) = world_guard.idempotency.lookup(profile_id, scope, key)
            {
                if entry.request_hash != request_hash {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "idempotency_key_reused",
                        "X-Idempotency-Key was already used with a different request body",
                    ));
                }
                return Ok(IdempotentCommit {
                    status: StatusCode::from_u16(entry.status).unwrap_or(status),
                    body: entry.response.clone(),
                    replayed: true,
                    revision: entry.revision,
                    world_time_ms: entry.world_time_ms,
                });
            }
            let hold_start = Instant::now();
            let current_marker = world_guard.persistence_marker();
            let journal_marker = if self.store.supports_journal()
                && self.journal_schema_ready.load(Ordering::SeqCst)
                && world_guard.revision == last_revision
                && saved_marker.as_ref() == Some(&current_marker)
            {
                Some(current_marker.clone())
            } else {
                None
            };
            let cow_bytes_before = engine::cow::partition_copy_bytes();
            let mut trial = world_guard.clone();
            let base_revision = world_guard.revision;
            let base_next_ledger_id = world_guard.next_ledger_id;
            let base_next_tape_id = world_guard.tape.next_id;
            let base_log_world =
                self.event_log_base_world(base_revision, &world_guard, &current_marker);
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world_guard);
            let value = apply(&mut trial)?;
            self.merge_runtime_heartbeat_into_trial(&mut trial);
            if let Some(marker) = journal_marker {
                let mut trial = trial;
                if trial.revision <= last_revision {
                    let precheck = prepare_delta_off_executor(
                        trial,
                        marker.clone(),
                        last_revision,
                        WORLD_SCHEMA_VERSION,
                    )
                    .await;
                    let DeltaPrepOutcome {
                        world: returned_world,
                        prepared,
                    } = match precheck {
                        Ok(outcome) => outcome,
                        Err(message) => {
                            self.mark_persistence_failed();
                            self.persistence_stats
                                .record_journal_failure(attempt_start.elapsed());
                            return Err(persistence_error(message));
                        }
                    };
                    trial = returned_world;
                    if prepared.is_none() {
                        let body = build(value, trial.revision, trial.world_time_ms)?;
                        self.persistence_stats.record_journal_skipped_unchanged();
                        return Ok(IdempotentCommit {
                            status,
                            body,
                            replayed: false,
                            revision: trial.revision,
                            world_time_ms: trial.world_time_ms,
                        });
                    }
                }
                let revision = trial.revision;
                let world_time_ms = trial.world_time_ms;
                let body = build(value, revision, world_time_ms)?;
                if let Some(key) = key {
                    let map_key = IdempotencyState::map_key(profile_id, scope, key);
                    trial.idempotency.insert(
                        map_key,
                        IdempotencyEntry {
                            profile_id: profile_id.to_string(),
                            scope: scope.to_string(),
                            request_hash,
                            status: status.as_u16(),
                            response: body.clone(),
                            revision,
                            world_time_ms,
                            created_at_ms: now_ms(),
                        },
                    );
                }
                let prep =
                    prepare_delta_off_executor(trial, marker, last_revision, WORLD_SCHEMA_VERSION)
                        .await;
                let DeltaPrepOutcome {
                    world: mut trial,
                    prepared,
                } = match prep {
                    Ok(outcome) => outcome,
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_journal_failure(attempt_start.elapsed());
                        return Err(persistence_error(message));
                    }
                };
                let Some(prepared) = prepared else {
                    self.persistence_stats.record_journal_skipped_unchanged();
                    return Ok(IdempotentCommit {
                        status,
                        body,
                        replayed: false,
                        revision: trial.revision,
                        world_time_ms: trial.world_time_ms,
                    });
                };
                let PreparedDelta {
                    stored,
                    delta,
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                } = prepared;
                let persisted_revision = stored.revision;
                let cow_copy_bytes =
                    engine::cow::partition_copy_bytes().saturating_sub(cow_bytes_before);
                self.persistence_stats.record_journal_prepared(
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                    cow_copy_bytes,
                );
                self.ensure_writer_lock_healthy()?;
                self.probe_writer_lock_writable().await?;
                if let Err(err) = self.store.append_delta(stored).await {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_journal_failure(attempt_start.elapsed());
                    return Err(persistence_error(err.to_string()));
                }
                let saved_marker = Some(trial.persistence_marker());
                self.last_saved_revision
                    .store(persisted_revision, Ordering::SeqCst);
                self.set_saved_fingerprint(None);
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                self.mark_persistence_ok();
                self.persistence_stats
                    .record_journal_success(attempt_start.elapsed(), uncompressed_bytes);
                let wait = Instant::now();
                let mut world_guard = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(wait.elapsed());
                let hold = Instant::now();
                self.merge_runtime_heartbeat(&mut trial);
                self.record_event_log_command(
                    scope,
                    metadata.as_ref(),
                    base_revision,
                    base_log_world.as_ref(),
                    base_next_ledger_id,
                    base_next_tape_id,
                    Some(&delta),
                    &trial,
                );
                *world_guard = trial;
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                drop(world_guard);
                return Ok(IdempotentCommit {
                    status,
                    body,
                    replayed: false,
                    revision: persisted_revision,
                    world_time_ms,
                });
            }
            let mut precomputed: Option<PreparedSnapshot> = None;
            if trial.revision <= last_revision {
                self.persistence_stats.record_full_snapshot_serialize();
                let prep =
                    prepare_snapshot_off_executor(trial, last_revision, last_fingerprint).await;
                match prep {
                    Ok(outcome) => {
                        trial = outcome.world;
                        if let Some(prepared) = outcome.prepared {
                            // Volatile-only change bumped the revision. Keep the
                            // already-prepared snapshot and reuse it after body
                            // build/cache insertion (patching only the bounded
                            // idempotency object) instead of re-serializing the
                            // whole world a second time.
                            precomputed = Some(prepared);
                        } else {
                            let body = build(value, trial.revision, trial.world_time_ms)?;
                            self.persistence_stats.record_skipped_unchanged();
                            return Ok(IdempotentCommit {
                                status,
                                body,
                                replayed: false,
                                revision: trial.revision,
                                world_time_ms: trial.world_time_ms,
                            });
                        }
                    }
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_failed_attempt(attempt_start.elapsed(), now_ms());
                        return Err(persistence_error(message));
                    }
                }
            }
            let revision = trial.revision;
            let world_time_ms = trial.world_time_ms;
            let body = build(value, revision, world_time_ms)?;
            let cache_inserted = if let Some(key) = key {
                let map_key = IdempotencyState::map_key(profile_id, scope, key);
                trial.idempotency.insert(
                    map_key,
                    IdempotencyEntry {
                        profile_id: profile_id.to_string(),
                        scope: scope.to_string(),
                        request_hash,
                        status: status.as_u16(),
                        response: body.clone(),
                        revision,
                        world_time_ms,
                        created_at_ms: now_ms(),
                    },
                );
                true
            } else {
                false
            };
            let prepared = if let Some(mut prepared) = precomputed {
                if cache_inserted
                    && let Err(message) =
                        patch_idempotency_snapshot(&mut prepared, &trial.idempotency)
                {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message));
                }
                Some(prepared)
            } else {
                self.persistence_stats.record_full_snapshot_serialize();
                let prep =
                    prepare_snapshot_off_executor(trial, last_revision, last_fingerprint).await;
                let SnapshotPrepOutcome {
                    world: returned_world,
                    prepared,
                } = match prep {
                    Ok(outcome) => outcome,
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_failed_attempt(attempt_start.elapsed(), now_ms());
                        return Err(persistence_error(message));
                    }
                };
                trial = returned_world;
                prepared
            };
            let Some(prepared) = prepared else {
                self.persistence_stats.record_skipped_unchanged();
                return Ok(IdempotentCommit {
                    status,
                    body,
                    replayed: false,
                    revision: trial.revision,
                    world_time_ms: trial.world_time_ms,
                });
            };
            let mut trial = trial;
            let log_delta = trial
                .delta_since(&current_marker, last_revision)
                .ok()
                .flatten();
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()));
            }
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(Some(trial.persistence_marker()));
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            let wait = Instant::now();
            let mut world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(wait.elapsed());
            let hold = Instant::now();
            self.merge_runtime_heartbeat(&mut trial);
            self.record_event_log_command(
                scope,
                metadata.as_ref(),
                base_revision,
                base_log_world.as_ref(),
                base_next_ledger_id,
                base_next_tape_id,
                log_delta.as_ref(),
                &trial,
            );
            *world_guard = trial;
            self.persistence_stats
                .record_world_lock_hold(hold.elapsed());
            drop(world_guard);
            Ok(IdempotentCommit {
                status,
                body,
                replayed: false,
                revision: prepared.revision,
                world_time_ms,
            })
        })
    }

    /// Replaces the world (operator reset): atomically replaces the stored
    /// snapshot row (regardless of its prior revision) and then swaps the
    /// in-memory world. Serialization runs on the blocking pool and the world
    /// lock is held only for the final swap; a failed store replacement
    /// leaves both the old stored snapshot and the old in-memory world
    /// untouched (no clear-then-save window).
    ///
    /// # Errors
    ///
    /// Returns a generic `500 internal_error` error when serialization or the
    /// store fails (detail logged server-side).
    #[must_use]
    pub fn replace_world(
        &self,
        new_world: World,
    ) -> Pin<Box<dyn Future<Output = Result<u64, ApiError>> + Send + '_>> {
        Box::pin(async move { self.replace_world_inner(new_world).await })
    }

    fn replace_world_inner(
        &self,
        new_world: World,
    ) -> impl Future<Output = Result<u64, ApiError>> + '_ {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let _tick_commit_guard = self.tick_commit_lock.lock().await;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            self.persistence_stats.record_full_snapshot_serialize();
            let (new_world, prepared) =
                match prepare_unconditional_snapshot_off_executor(new_world).await {
                    Ok(pair) => pair,
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_failed_attempt(attempt_start.elapsed(), now_ms());
                        return Err(persistence_error(message));
                    }
                };
            let new_event_log = ReplayLog::new(&new_world)
                .map_err(|err| persistence_error(format!("event log reset failed: {err}")))?;
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let replace_result = self.store.replace(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = replace_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()));
            }
            // Readiness and bookkeeping are updated while `save_lock` is still
            // held, so a concurrent mutation/tick/reset cannot invert the
            // marker ordering. The world swap follows without holding the lock
            // across store I/O.
            let saved_marker = Some(new_world.persistence_marker());
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(saved_marker);
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.clear_catchup_failed();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            let wait = Instant::now();
            let mut world = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(wait.elapsed());
            let hold = Instant::now();
            *world = new_world;
            self.clear_runtime_heartbeat();
            self.persistence_stats
                .record_world_lock_hold(hold.elapsed());
            self.screener_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            self.market_list_core_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            self.economy_metrics_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            self.projections.clear();
            *self
                .event_log
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = new_event_log;
            *self
                .event_log_marker
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(world.persistence_marker());
            drop(world);
            Ok(prepared.revision)
        })
    }
}

impl FromRef<AppState> for Arc<Catalog> {
    fn from_ref(state: &AppState) -> Self {
        Arc::clone(&state.catalog)
    }
}
