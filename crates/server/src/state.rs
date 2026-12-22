//! Shared Axum application state and snapshot persistence helpers.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use axum::extract::FromRef;
use axum::http::StatusCode;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::GameConfig;
use engine::idempotency::{IdempotencyEntry, IdempotencyState};
use engine::world::World;
use persistence::{StoredWorld, WorldStore, WriterGuard};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{Mutex, broadcast};
use tokio::task::JoinHandle;

/// Stored chunked catch-up task handle keyed by owning session token.
pub type CatchupTaskSlot = Arc<Mutex<Option<(String, JoinHandle<()>)>>>;

use crate::error::ApiError;
use crate::hardening::HardeningState;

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

fn writer_lock_lost_error() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "writer_lock_lost",
        "This API instance no longer holds the PostgreSQL writer lock; restart it after confirming no other API writer is running",
    )
}

/// A snapshot prepared for persistence along with its bookkeeping markers.
struct PreparedSnapshot {
    revision: u64,
    fingerprint: u64,
    snapshot: StoredWorld,
}

/// Serializes `world` for persistence, bumping its revision when only
/// volatile fields changed since `last_revision`. Returns `Ok(None)` when the
/// world is byte-for-byte unchanged since the last successful save.
fn prepare_snapshot(
    world: &mut World,
    last_revision: u64,
    last_fingerprint: Option<u64>,
) -> Result<Option<PreparedSnapshot>, ApiError> {
    let mut value = world
        .to_snapshot_value()
        .map_err(|err| persistence_error(err.to_string()))?;
    let current_fingerprint =
        snapshot_fingerprint(&value).map_err(|err| persistence_error(err.to_string()))?;
    if world.revision <= last_revision && last_fingerprint == Some(current_fingerprint) {
        return Ok(None);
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
    Ok(Some(PreparedSnapshot {
        revision: world.revision,
        fingerprint,
        snapshot,
    }))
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

impl AppState {
    /// Records a failed snapshot save so readiness probes fail closed.
    pub(crate) fn mark_persistence_failed(&self) {
        self.last_persistence_failed.store(true, Ordering::SeqCst);
    }

    /// Clears the failed-save marker after a successful snapshot save.
    pub(crate) fn mark_persistence_ok(&self) {
        self.last_persistence_failed.store(false, Ordering::SeqCst);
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
    /// Parsed content bundle (`data/content/*.json`).
    pub content: Arc<ContentBundle>,
    /// Parsed config anchors.
    pub config: Arc<GameConfig>,
    /// The single world behind an async mutex.
    pub world: Arc<Mutex<World>>,
    /// SSE broadcast channel of JSON event payloads.
    pub events: broadcast::Sender<Value>,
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
    /// stay totally ordered.
    pub save_lock: Arc<Mutex<()>>,
    /// Revision of the last successfully persisted snapshot.
    pub last_saved_revision: Arc<AtomicU64>,
    /// Fingerprint of the last successfully persisted snapshot payload.
    pub last_saved_fingerprint: Arc<Mutex<Option<u64>>>,
    /// Set when the most recent snapshot save failed; cleared only after a
    /// subsequent successful store save (not by replays/no-ops/probes).
    /// Drives `GET /api/ready`.
    pub last_persistence_failed: Arc<AtomicBool>,
    /// Set when the chunked catch-up worker exits unexpectedly while its
    /// session is still marked `catching_up`; drives readiness failure until
    /// restart/new worker.
    pub catchup_failed: Arc<AtomicBool>,
    /// Currently spawned chunked catch-up worker keyed by session token.
    pub catchup_task: CatchupTaskSlot,
    /// Runtime hardening state: trusted-proxy/session/lifetime config,
    /// bounded rate limiters and active SSE subscriber counter.
    pub hardening: Arc<HardeningState>,
}

impl AppState {
    /// Broadcasts an SSE event payload; ignored when no clients are connected.
    pub fn broadcast(&self, event: Value) {
        let _ = self.events.send(event);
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
    /// in `catching_up` state, so readiness fails closed instead of leaving a
    /// wedged session with no worker.
    pub(crate) async fn mark_catchup_failed_if_stuck(&self, session_id: &str) {
        let stuck = {
            let world = self.world.lock().await;
            world
                .active_session
                .as_ref()
                .is_some_and(|session| session.id == session_id && session.catching_up)
        };
        if stuck && !self.catchup_failed.swap(true, Ordering::SeqCst) {
            tracing::error!(
                session_id,
                "chunked catch-up worker exited while session is still catching up; /api/ready will fail until restart"
            );
        }
    }

    /// Clears the catch-up failure marker when a new worker or world is
    /// installed.
    pub(crate) fn clear_catchup_failed(&self) {
        self.catchup_failed.store(false, Ordering::SeqCst);
    }

    /// Graceful shutdown ordering: stop background workers, attempt the final
    /// snapshot save, then release the exclusive writer guard. The guard is
    /// released even when the final save fails (the task called for stopping
    /// writers and saving before releasing; the lock connection's close
    /// releases the session advisory lock in all error paths).
    ///
    /// # Errors
    ///
    /// Returns the final snapshot persistence error, if any.
    pub async fn finalize_shutdown(&self, workers: Vec<JoinHandle<()>>) -> Result<u64, ApiError> {
        self.abort_catchup_task().await;
        for worker in &workers {
            worker.abort();
        }
        for worker in workers {
            let _ = worker.await;
        }
        let result = self.persist_world().await;
        if let Some(guard) = &self.writer_guard
            && let Err(err) = guard.release().await
        {
            tracing::warn!(%err, "failed to release PostgreSQL writer advisory lock");
        }
        result
    }

    /// Persists the current world snapshot whenever its state changed since
    /// the last successful save. Saves are serialized through `save_lock` and
    /// hold the world mutex across the store write so background ticks,
    /// catch-up checkpoints and shutdown saves cannot interleave with a
    /// committed mutation snapshot.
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
        self.ensure_writer_lock_healthy()?;
        let _guard = self.save_lock.lock().await;
        self.ensure_writer_lock_healthy()?;
        let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
        let last_fingerprint = *self.last_saved_fingerprint.lock().await;
        let mut world = self.world.lock().await;
        let prepared = match prepare_snapshot(&mut world, last_revision, last_fingerprint) {
            Ok(prepared) => prepared,
            Err(err) => {
                self.mark_persistence_failed();
                return Err(err);
            }
        };
        let Some(prepared) = prepared else {
            return Ok(world.revision);
        };
        let revision = prepared.revision;
        let fingerprint = prepared.fingerprint;
        self.ensure_writer_lock_healthy()?;
        self.probe_writer_lock_writable().await?;
        if let Err(err) = self.store.save(prepared.snapshot).await {
            self.mark_persistence_failed();
            return Err(persistence_error(err.to_string()));
        }
        self.last_saved_revision.store(revision, Ordering::SeqCst);
        *self.last_saved_fingerprint.lock().await = Some(fingerprint);
        self.mark_persistence_ok();
        Ok(revision)
    }

    /// Atomically applies a mutating command and persists the resulting
    /// snapshot.
    ///
    /// The command runs on a cloned trial world while the commit/save lock and
    /// world mutex are held. The trial is serialized and saved to the store
    /// before it replaces the live in-memory world, so a persistence failure
    /// discards the trial: balances, orders, profiles, revision and tick state
    /// stay identical to the pre-request snapshot and the caller receives a
    /// structured `500 internal_error`. The returned revision is the revision
    /// that was actually persisted. Use [`AppState::commit_mutation_if`] for
    /// commands that can legitimately be a no-op; this helper always treats
    /// the command as a mutation and persists volatile clock changes too.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub async fn commit_mutation<T, F>(&self, apply: F) -> Result<(T, u64, i64), ApiError>
    where
        F: FnOnce(&mut World) -> Result<T, ApiError>,
    {
        self.commit_mutation_if(|world| Ok((apply(world)?, true)))
            .await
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
    #[allow(clippy::too_many_lines)]
    pub async fn commit_mutation_if<T, F>(&self, apply: F) -> Result<(T, u64, i64), ApiError>
    where
        F: FnOnce(&mut World) -> Result<(T, bool), ApiError>,
    {
        self.ensure_writer_lock_healthy()?;
        let _guard = self.save_lock.lock().await;
        self.ensure_writer_lock_healthy()?;
        let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
        let last_fingerprint = *self.last_saved_fingerprint.lock().await;
        let mut world_guard = self.world.lock().await;
        let mut trial = world_guard.clone();
        let (value, changed) = apply(&mut trial)?;
        if !changed {
            return Ok((value, world_guard.revision, world_guard.world_time_ms));
        }
        let prepared = match prepare_snapshot(&mut trial, last_revision, last_fingerprint) {
            Ok(prepared) => prepared,
            Err(err) => {
                self.mark_persistence_failed();
                return Err(err);
            }
        };
        let Some(prepared) = prepared else {
            return Ok((value, trial.revision, trial.world_time_ms));
        };
        let revision = prepared.revision;
        let fingerprint = prepared.fingerprint;
        let world_time_ms = trial.world_time_ms;
        self.ensure_writer_lock_healthy()?;
        self.probe_writer_lock_writable().await?;
        if let Err(err) = self.store.save(prepared.snapshot).await {
            self.mark_persistence_failed();
            return Err(persistence_error(err.to_string()));
        }
        *world_guard = trial;
        drop(world_guard);
        self.last_saved_revision.store(revision, Ordering::SeqCst);
        *self.last_saved_fingerprint.lock().await = Some(fingerprint);
        self.mark_persistence_ok();
        Ok((value, revision, world_time_ms))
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
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub async fn commit_idempotent_mutation<T, V, F, B>(
        &self,
        profile_id: &str,
        scope: &str,
        key: Option<&str>,
        request_hash: u64,
        status: StatusCode,
        validate: V,
        apply: F,
        build: B,
    ) -> Result<IdempotentCommit, ApiError>
    where
        V: FnOnce(&World) -> Result<(), ApiError>,
        F: FnOnce(&mut World) -> Result<T, ApiError>,
        B: FnOnce(T, u64, i64) -> Result<Value, ApiError>,
    {
        self.ensure_writer_lock_healthy()?;
        let _guard = self.save_lock.lock().await;
        self.ensure_writer_lock_healthy()?;
        let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
        let last_fingerprint = *self.last_saved_fingerprint.lock().await;
        let mut world_guard = self.world.lock().await;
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
        let mut trial = world_guard.clone();
        let value = apply(&mut trial)?;
        if trial.revision <= last_revision {
            match prepare_snapshot(&mut trial, last_revision, last_fingerprint) {
                Ok(Some(_)) => {
                    // Revision was bumped for volatile-only changes; the final
                    // snapshot will be prepared again after caching the body.
                }
                Ok(None) => {
                    let body = build(value, trial.revision, trial.world_time_ms)?;
                    return Ok(IdempotentCommit {
                        status,
                        body,
                        replayed: false,
                        revision: trial.revision,
                        world_time_ms: trial.world_time_ms,
                    });
                }
                Err(err) => {
                    self.mark_persistence_failed();
                    return Err(err);
                }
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
        let prepared = match prepare_snapshot(&mut trial, last_revision, last_fingerprint) {
            Ok(prepared) => prepared,
            Err(err) => {
                self.mark_persistence_failed();
                return Err(err);
            }
        };
        let Some(prepared) = prepared else {
            return Ok(IdempotentCommit {
                status,
                body,
                replayed: false,
                revision: trial.revision,
                world_time_ms: trial.world_time_ms,
            });
        };
        let persisted_revision = prepared.revision;
        let fingerprint = prepared.fingerprint;
        self.ensure_writer_lock_healthy()?;
        self.probe_writer_lock_writable().await?;
        if let Err(err) = self.store.save(prepared.snapshot).await {
            self.mark_persistence_failed();
            return Err(persistence_error(err.to_string()));
        }
        *world_guard = trial;
        drop(world_guard);
        self.last_saved_revision
            .store(persisted_revision, Ordering::SeqCst);
        *self.last_saved_fingerprint.lock().await = Some(fingerprint);
        self.mark_persistence_ok();
        Ok(IdempotentCommit {
            status,
            body,
            replayed: false,
            revision: persisted_revision,
            world_time_ms,
        })
    }

    /// Replaces the world (operator reset): atomically replaces the stored
    /// snapshot row (regardless of its prior revision) and then swaps the
    /// in-memory world. Holding the world lock across the store update keeps
    /// the reset atomic from the perspective of concurrent commands; a failed
    /// store replacement leaves both the old stored snapshot and the old
    /// in-memory world untouched (no clear-then-save window).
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
        Box::pin(async move {
            let result = self.replace_world_inner(new_world).await;
            match &result {
                Ok(_) => {
                    self.mark_persistence_ok();
                    self.clear_catchup_failed();
                }
                Err(_) => self.mark_persistence_failed(),
            }
            result
        })
    }

    async fn replace_world_inner(&self, new_world: World) -> Result<u64, ApiError> {
        self.ensure_writer_lock_healthy()?;
        let _guard = self.save_lock.lock().await;
        self.ensure_writer_lock_healthy()?;
        let value = new_world
            .to_snapshot_value()
            .map_err(|err| persistence_error(err.to_string()))?;
        let fingerprint =
            snapshot_fingerprint(&value).map_err(|err| persistence_error(err.to_string()))?;
        let snapshot = StoredWorld::from_world_value(value, now_ms())
            .map_err(|err| persistence_error(err.to_string()))?;
        let revision = snapshot.revision;
        let mut world = self.world.lock().await;
        self.ensure_writer_lock_healthy()?;
        self.probe_writer_lock_writable().await?;
        self.store
            .replace(snapshot)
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
