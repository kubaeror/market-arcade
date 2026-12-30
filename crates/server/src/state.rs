//! Shared Axum application state adapter and snapshot persistence helpers.

use std::collections::{BTreeSet, VecDeque};
use std::future::Future;
use std::ops::Deref;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Instant;

use axum::extract::FromRef;
use axum::http::StatusCode;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::GameConfig;
use engine::event_log::{CommandLogMeta, ReplayLog};
use engine::games::GamesCatalog;
use engine::world::World;
use serde_json::Value;
use sqlx::PgPool;

use crate::catalog_index::CatalogIndex;
use crate::dto::SessionInfo;
use crate::error::ApiError;
use crate::hardening::HardeningConfig;
pub use crate::runtime::error::RuntimeError;
use crate::runtime::types::{PreparedWorld, persistence_error};
use crate::session::{SessionClaims, verify_session};
use crate::snapshot::prepare_unconditional_snapshot_off_executor;
pub use crate::snapshot::snapshot_fingerprint;

pub use crate::runtime::persist::TickPersistControl;
pub(crate) use crate::runtime::read_models::{MarketListCoreCache, MarketListCoreRow};
pub use crate::runtime::state::RuntimeState;
pub use crate::runtime::types::{
    CancelToken, CatchupTaskSlot, DEFAULT_TICK_PERSIST_INTERVAL_MS, IdempotentCommit,
    MAX_TICK_PERSIST_RETRY_BACKOFF_MS, PersistOutcome, now_ms,
};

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

/// Cloneable server adapter state shared by every request and background task.
///
/// Owns the server/transport-specific fields and delegates runtime ownership
/// to [`RuntimeState`] through `Deref`, so `state.<runtime_field>` reads and
/// runtime method calls keep working unchanged.
#[derive(Clone)]
pub struct AppState {
    /// Core runtime state (world, persistence, event log, caches, services).
    pub runtime: Arc<RuntimeState>,
    /// Server hardening configuration (proxy trust, session lifetime,
    /// request timeout and runtime rate-limit limits).
    pub hardening_config: Arc<HardeningConfig>,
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
    /// Bounded revision-keyed compact Screener row cache.
    pub(crate) screener_cache: Arc<StdMutex<ScreenerCache>>,
    /// Bounded revision-keyed operator economy aggregate cache.
    pub(crate) economy_metrics_cache: Arc<StdMutex<EconomyMetricsCache>>,
}

impl Deref for AppState {
    type Target = RuntimeState;

    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl AppState {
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

    /// Atomically applies a mutating command and persists the resulting
    /// snapshot through the runtime core.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub async fn commit_mutation<T, F>(&self, apply: F) -> Result<(T, u64, i64), ApiError>
    where
        F: FnOnce(&mut World) -> Result<T, ApiError>,
    {
        self.runtime.commit_mutation::<T, ApiError, F>(apply).await
    }

    /// Like [`AppState::commit_mutation`] but records an explicit command name
    /// in the bounded event/trace log.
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
        self.runtime
            .commit_mutation_command::<T, ApiError, F>(command, apply)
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
        self.runtime
            .commit_mutation_command_if::<T, ApiError, F>(command, apply)
    }

    /// Like [`AppState::commit_mutation`] but the closure reports whether it
    /// actually changed the world.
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
        self.runtime.commit_mutation_if::<T, ApiError, F>(apply)
    }

    /// Applies a mutating command with optional client idempotency-key
    /// caching, committing the mutation and its cached response atomically.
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
        self.runtime
            .commit_idempotent_mutation::<T, ApiError, V, F, B>(
                profile_id,
                scope,
                key,
                request_hash,
                status.as_u16(),
                validate,
                apply,
                build,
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
        self.runtime
            .commit_idempotent_mutation_with_metadata::<T, ApiError, V, F, B>(
                profile_id,
                scope,
                key,
                request_hash,
                status.as_u16(),
                validate,
                apply,
                build,
                metadata,
            )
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
                        return Err(persistence_error(message).into());
                    }
                };
            let new_event_log = ReplayLog::new(&new_world).map_err(|err| {
                ApiError::from(persistence_error(format!("event log reset failed: {err}")))
            })?;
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
                return Err(persistence_error(err.to_string()).into());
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
