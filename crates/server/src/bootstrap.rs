//! Server bootstrap: load data files, connect/migrate Postgres, load or
//! initialize the persistent world and build [`AppState`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use domain::DomainError;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use engine::WorldError;
use engine::world::{
    WORLD_SCHEMA_VERSION, World, initialize_new_world_with_pricebook, snapshot_metadata_for,
    validate_runtime_data,
};
use tokio::sync::{Mutex, broadcast};
use tracing::{info, warn};

use crate::hardening::{HardeningConfig, HardeningState};
use crate::observability::Observability;
use crate::sse::{SseHub, replay_events_from_env};
use crate::state::{
    AppState, CancelToken, DEFAULT_TICK_PERSIST_INTERVAL_MS, TickPersistControl, now_ms,
    snapshot_fingerprint,
};
use runtime::read_models::ProjectionCacheCore;
use runtime::snapshot::PersistenceStats;
use runtime::state::RuntimeState;
use runtime::{
    Database, MemoryWorldStore, StoreError, StoredWorld, WorldStore, WriterGuard, connect_database,
    decode_snapshot_value, open_store, run_migrations,
};

/// Attempts made when connecting to PostgreSQL at startup before aborting
/// bootstrap (startup is fail-closed; there is no in-memory fallback).
const DB_CONNECT_ATTEMPTS: u32 = 5;
/// Initial retry backoff; doubled after every failed attempt.
const DB_CONNECT_BASE_DELAY_MS: u64 = 500;

/// Retries an async fallible operation with bounded exponential backoff.
async fn retry_async<T, E, Fut, F>(
    attempts: u32,
    base_delay: Duration,
    mut operation: F,
) -> Result<T, E>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, E>>,
{
    let attempts = attempts.max(1);
    let mut delay = base_delay;
    let mut attempt = 1;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(err) if attempt >= attempts => return Err(err),
            Err(_) => {
                tokio::time::sleep(delay).await;
                delay = delay.saturating_mul(2);
                attempt += 1;
            }
        }
    }
}

/// Environment/CLI configuration needed to boot the API server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Data directory containing `catalog.json`, `content/` and `images/`.
    pub data_dir: PathBuf,
    /// Optional PostgreSQL connection URL.
    pub database_url: Option<String>,
    /// Bearer token for `/api/operator/*`.
    pub operator_key: String,
    /// HMAC key for the `vault_session` cookie.
    pub session_secret: String,
    /// Optional deterministic world seed (random when `None`).
    pub world_seed: Option<u64>,
    /// Server version reported by `/api/health`.
    pub version: &'static str,
    /// Expose `/api/test/*` helper routes (env `TEST_HELPERS=1`; never in production).
    pub test_helpers: bool,
    /// Maximum catch-up ticks applied synchronously during restart recovery
    /// before the remainder is deferred to the background worker. Defaults to
    /// `engine::sim::catchup::DEFAULT_STARTUP_CATCHUP_TICKS`.
    pub startup_catchup_max_ticks: Option<u64>,
    /// Explicit local/dev opt-in to run with the in-memory store when no
    /// `DATABASE_URL` is configured (env `ALLOW_MEMORY_STORE=1`).
    pub allow_memory_store: bool,
    /// Optional override for startup PostgreSQL connect attempts (tests use
    /// `Some(1)` to fail fast); defaults to [`DB_CONNECT_ATTEMPTS`].
    pub database_connect_attempts: Option<u32>,
    /// Coalesced tick-boundary persistence interval in milliseconds (env
    /// `TICK_PERSIST_INTERVAL_MS`); `None` uses
    /// [`crate::state::DEFAULT_TICK_PERSIST_INTERVAL_MS`].
    pub tick_persist_interval_ms: Option<u64>,
    /// Runtime hardening configuration (trusted proxy headers, session
    /// lifetime, timeouts, rate limits, SSE subscriber cap).
    pub hardening: HardeningConfig,
}

/// Fatal errors during bootstrap.
#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    /// Catalog/content file loading or validation failed.
    #[error(transparent)]
    Domain(#[from] DomainError),
    /// Snapshot store or migration failure.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// World snapshot decode/encode failure.
    #[error(transparent)]
    World(#[from] WorldError),
    /// Stored row and snapshot revision disagree.
    #[error("snapshot revision mismatch: row {row}, snapshot {snapshot}")]
    RevisionMismatch {
        /// Revision in the `world_state` row.
        row: u64,
        /// Revision embedded in the JSON snapshot.
        snapshot: u64,
    },
    /// Snapshot fingerprinting failed.
    #[error("snapshot error: {0}")]
    Snapshot(String),
    /// A database URL was configured but the database is unreachable.
    #[error("database unavailable: {0}")]
    DatabaseUnavailable(String),
    /// No database URL is configured and the in-memory store was not opted in.
    #[error(
        "no DATABASE_URL configured; refusing to boot with an ephemeral in-memory store (set ALLOW_MEMORY_STORE=1 for local development or E2E)"
    )]
    MemoryStoreNotAllowed,
}

/// Generates a fresh seed for a brand-new world (used when `WORLD_SEED` is
/// unset and by the operator reset endpoint when no seed is supplied).
#[must_use]
pub fn random_world_seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map_or(0, |duration| {
            u64::try_from(duration.as_nanos() & u128::from(u64::MAX)).unwrap_or(0)
        });
    domain::rng::splitmix64(nanos ^ u64::from(std::process::id()))
}

fn read_data_file(path: &Path) -> Result<String, DomainError> {
    std::fs::read_to_string(path).map_err(|source| DomainError::Load {
        path: path.display().to_string(),
        message: source.to_string(),
    })
}

/// Loads and parses `catalog.json` beneath `data_dir` (no validation beyond schema).
///
/// # Errors
///
/// Returns [`DomainError::Load`] when the file cannot be read or parsed.
pub fn load_catalog_data(data_dir: &Path) -> Result<Catalog, DomainError> {
    let path = data_dir.join("catalog.json");
    let text = read_data_file(&path)?;
    domain::catalog::parse_catalog(&text).map_err(|err| DomainError::Load {
        path: path.display().to_string(),
        message: err.to_string(),
    })
}

/// Loads and parses the seven content JSON files beneath `content_dir`.
///
/// # Errors
///
/// Returns [`DomainError::Load`] when any file cannot be read or parsed.
pub fn load_content_data(content_dir: &Path) -> Result<ContentBundle, DomainError> {
    let mut documents = BTreeMap::new();
    for stem in domain::content::CONTENT_FILES {
        let path = content_dir.join(format!("{stem}.json"));
        documents.insert(stem.to_string(), read_data_file(&path)?);
    }
    domain::content::parse_content(&documents).map_err(|err| DomainError::Load {
        path: content_dir.display().to_string(),
        message: err.to_string(),
    })
}

fn snapshot_from_world(world: &World, saved_at_ms: i64) -> Result<StoredWorld, BootstrapError> {
    Ok(runtime::snapshot::stored_world_from_world(
        world,
        saved_at_ms,
    )?)
}

/// Connects to PostgreSQL when configured, runs migrations, then boots with
/// the PostgreSQL store. Startup is fail-closed: a configured but unreachable
/// database, or a migration error, aborts bootstrap. The in-memory store is
/// used only when no `DATABASE_URL` is configured and the caller explicitly
/// opted in via `ALLOW_MEMORY_STORE=1` (`allow_memory_store`).
///
/// # Errors
///
/// Returns [`BootstrapError`] when data files are invalid, the database is
/// unreachable or migrations fail, the in-memory store is not explicitly
/// allowed, or the world cannot be loaded/initialized.
pub async fn bootstrap(config: ServerConfig) -> Result<AppState, BootstrapError> {
    let db = if let Some(url) = config
        .database_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        let url = url.to_owned();
        let attempts = config
            .database_connect_attempts
            .unwrap_or(DB_CONNECT_ATTEMPTS)
            .max(1);
        let mut attempt_number = 0_u32;
        let connected = retry_async(
            attempts,
            Duration::from_millis(DB_CONNECT_BASE_DELAY_MS),
            move || {
                let url = url.clone();
                attempt_number = attempt_number.saturating_add(1);
                let attempt = attempt_number;
                async move {
                    match connect_database(&url).await {
                        Ok(database) => Ok(database),
                        Err(err) => {
                            if attempt < attempts {
                                let delay_ms = DB_CONNECT_BASE_DELAY_MS
                                    .saturating_mul(1_u64 << (attempt - 1).min(20));
                                warn!(
                                    attempt,
                                    attempts,
                                    delay_ms,
                                    %err,
                                    "database connection failed; retrying"
                                );
                            }
                            Err(err)
                        }
                    }
                }
            },
        )
        .await;
        match connected {
            Ok(database) => Some(Arc::new(database)),
            Err(err) => {
                tracing::error!(
                    %err,
                    attempts,
                    "database unavailable at startup; refusing to fall back to in-memory store"
                );
                return Err(BootstrapError::DatabaseUnavailable(err.to_string()));
            }
        }
    } else {
        if !config.allow_memory_store {
            return Err(BootstrapError::MemoryStoreNotAllowed);
        }
        warn!(
            "DATABASE_URL not set and ALLOW_MEMORY_STORE=1; using ephemeral in-memory world store"
        );
        None
    };
    let (store, writer_guard): (Arc<dyn WorldStore>, Option<Arc<dyn WriterGuard>>) = match &db {
        Some(database) => {
            let store = open_store(database);
            let guard = store.acquire_writer_guard().await?;
            run_migrations(database).await?;
            info!("connected to PostgreSQL, acquired writer advisory lock and ran migrations");
            (store, guard.map(Arc::from))
        }
        None => (Arc::new(MemoryWorldStore::new()), None),
    };
    Box::pin(bootstrap_inner(config, store, db, writer_guard)).await
}

/// Boots with an explicit store and no database pool (used by tests to share
/// a memory store across simulated restarts).
///
/// # Errors
///
/// Returns [`BootstrapError`] on data or snapshot failures.
pub async fn bootstrap_with_store(
    config: ServerConfig,
    store: Arc<dyn WorldStore>,
) -> Result<AppState, BootstrapError> {
    let writer_guard = store.acquire_writer_guard().await?.map(Arc::from);
    Box::pin(bootstrap_inner(config, store, None, writer_guard)).await
}

async fn probe_writer_guard(
    writer_guard: Option<&Arc<dyn WriterGuard>>,
) -> Result<(), BootstrapError> {
    if let Some(guard) = writer_guard {
        guard.check_health().await?;
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
async fn bootstrap_inner(
    config: ServerConfig,
    store: Arc<dyn WorldStore>,
    db: Option<Arc<Database>>,
    writer_guard: Option<Arc<dyn WriterGuard>>,
) -> Result<AppState, BootstrapError> {
    let catalog = Arc::new(load_catalog_data(&config.data_dir)?);
    let catalog_index = Arc::new(crate::catalog_index::CatalogIndex::new(Arc::clone(
        &catalog,
    )));
    let content = load_content_data(&config.data_dir.join("content"))?;
    let loaded_pricebook = crate::pricebook::load_pricebook_data(&config.data_dir)?;
    let game_config = content.config.clone();
    validate_runtime_data(&catalog, &content, &game_config)?;
    let loaded_games = crate::games::load_games_data(
        &config.data_dir,
        &catalog,
        &content,
        loaded_pricebook.as_ref().map(|loaded| &loaded.book),
    )?;
    if let Some(loaded) = &loaded_games {
        info!(
            games_version = %loaded.artifact.games_version,
            cases = loaded.catalog.case_count(),
            sha256 = %loaded.sha256,
            "loaded games artifact"
        );
    }
    let expected_metadata = snapshot_metadata_for(&catalog, &content, &game_config)?;
    let allowed_images: Arc<BTreeSet<String>> = Arc::new(
        catalog
            .image_files()
            .into_iter()
            .chain(std::iter::once("placeholder-item.svg".to_string()))
            .collect(),
    );

    let now = now_ms();
    probe_writer_guard(writer_guard.as_ref()).await?;
    let loaded = store.load().await?;
    let (world, last_saved_revision, journal_schema_ready) = if let Some(stored) = loaded {
        let row_revision = stored.revision;
        let mut baseline_schema_ready = stored.schema_version == WORLD_SCHEMA_VERSION;
        let value = decode_snapshot_value(&stored.state)?;
        let mut world = World::from_snapshot_value(value)?;
        world.hydrate_loaded_snapshot(&catalog, &content)?;
        if let Some(loaded) = &loaded_games {
            world.attach_games_catalog_arc(Arc::clone(&loaded.catalog))?;
        }
        let drift = world.snapshot_drift(&expected_metadata);
        if drift.legacy_missing_metadata {
            warn!(
                "snapshot has no metadata block (legacy format); attaching catalog/content/config fingerprints in memory (persisted on the next snapshot write)"
            );
        } else if drift.has_drift() {
            warn!(
                drift = %drift.describe(),
                "snapshot metadata drift detected; accepting snapshot and hydrating loaded data (attached metadata persists on the next snapshot write)"
            );
        }
        world.attach_snapshot_metadata(expected_metadata);
        world.validate_against_catalog(&catalog)?;
        if world.revision != row_revision {
            return Err(BootstrapError::RevisionMismatch {
                row: row_revision,
                snapshot: world.revision,
            });
        }
        // Apply a changed artifact BEFORE any restart-recovery ticks so every
        // recovered tick (bounded synchronous or deferred chunks) observes the
        // same reference state independent of startup catch-up budgets.
        let pricebook_changed = match &loaded_pricebook {
            Some(loaded) => {
                let outcome = world
                    .apply_pricebook_at_boot(&loaded.book, &loaded.sha256)
                    .map_err(BootstrapError::from)?;
                info!(
                    pricebook_version = %loaded.book.pricebook_version,
                    sha256 = %loaded.sha256,
                    applied = outcome.is_applied(),
                    revision = outcome.revision(),
                    "pricebook boot apply"
                );
                outcome.is_applied()
            }
            None => false,
        };
        let budget = config
            .startup_catchup_max_ticks
            .unwrap_or(engine::sim::catchup::DEFAULT_STARTUP_CATCHUP_TICKS);
        let had_catchup_progress = world.catchup_progress.is_some();
        let recovered = world.recover_after_restart_with_budget(now, budget);
        let restart_pending = world.restart_catchup_pending();
        if recovered.is_some() || restart_pending || had_catchup_progress || pricebook_changed {
            let snapshot = snapshot_from_world(&world, now)?;
            probe_writer_guard(writer_guard.as_ref()).await?;
            if world.revision > row_revision {
                store.save(snapshot).await?;
            } else {
                // Resume progress/checkpoint changes advance ticks/time
                // without a logic revision bump; persist revision-neutrally
                // so final revision/tape parity matches unbounded recovery.
                store.save_checkpoint(snapshot).await?;
            }
            baseline_schema_ready = true;
            if restart_pending {
                info!(
                    revision = world.revision,
                    world_time_ms = world.world_time_ms,
                    processed_ticks = world
                        .catchup_progress
                        .as_ref()
                        .map_or(0, |progress| progress.processed_ticks),
                    total_ticks = world
                        .catchup_progress
                        .as_ref()
                        .map_or(0, |progress| progress.total_ticks),
                    "deferred restart catch-up to background worker"
                );
            } else if recovered.is_some() {
                info!(
                    revision = world.revision,
                    "recovered persisted active session as offline x1"
                );
            } else if pricebook_changed {
                info!(
                    revision = world.revision,
                    world_time_ms = world.world_time_ms,
                    "persisted applied pricebook state"
                );
            } else {
                info!(
                    revision = world.revision,
                    world_time_ms = world.world_time_ms,
                    "persisted completed/cleared restart recovery state"
                );
            }
        } else {
            info!(
                revision = world.revision,
                world_time_ms = world.world_time_ms,
                "loaded world snapshot"
            );
        }
        let revision = world.revision;
        (world, revision, baseline_schema_ready)
    } else {
        let seed = config.world_seed.unwrap_or_else(random_world_seed);
        let (mut world, pricebook_outcome) = initialize_new_world_with_pricebook(
            &catalog,
            &content,
            &game_config,
            seed,
            now,
            loaded_pricebook
                .as_ref()
                .map(|loaded| (&loaded.book, loaded.sha256.as_str())),
        )?;
        if let Some(loaded) = &loaded_games {
            // Attaching the validated catalog is transient and does not bump
            // revision or alter the fresh snapshot shape.
            world.attach_games_catalog_arc(Arc::clone(&loaded.catalog))?;
        }
        if let Some(outcome) = &pricebook_outcome
            && let Some(loaded) = &loaded_pricebook
        {
            info!(
                pricebook_version = %loaded.book.pricebook_version,
                sha256 = %loaded.sha256,
                applied = outcome.is_applied(),
                revision = outcome.revision(),
                "pricebook boot apply"
            );
        }
        let snapshot = snapshot_from_world(&world, now)?;
        probe_writer_guard(writer_guard.as_ref()).await?;
        store.save(snapshot).await?;
        info!(
            seed,
            revision = world.revision,
            profiles = world.profiles.len(),
            "initialized new world"
        );
        let revision = world.revision;
        (world, revision, true)
    };
    let journal_pending = store.journal_len().await.unwrap_or(0) > 0;
    info!(
        catalog_version = %catalog.catalog_version,
        content_version = %content.content_version,
        journal_pending,
        "loaded catalog and content"
    );
    let restart_pending = world.restart_catchup_pending();
    let fingerprint_value = world.to_snapshot_value()?;
    let fingerprint = snapshot_fingerprint(&fingerprint_value)
        .map_err(|err| BootstrapError::Snapshot(err.to_string()))?;
    let initial_marker = world.persistence_marker();
    let event_log = engine::event_log::ReplayLog::new(&world)
        .map_err(|err| BootstrapError::Snapshot(err.to_string()))?;
    let event_log_marker = Some(initial_marker.clone());
    probe_writer_guard(writer_guard.as_ref()).await?;
    let (events, _) = broadcast::channel(256);
    let sse_replay_events = replay_events_from_env();
    info!(sse_replay_events, "configured SSE replay buffer");
    let event_hub = Arc::new(SseHub::new(sse_replay_events));
    let observability = Arc::new(Observability::new(now));
    let runtime = RuntimeState {
        store,
        writer_guard,
        database: Arc::new(std::sync::Mutex::new(db)),
        world: Arc::new(Mutex::new(world)),
        events,
        event_hub,
        save_lock: Arc::new(Mutex::new(())),
        tick_commit_lock: Arc::new(Mutex::new(())),
        last_saved_revision: Arc::new(AtomicU64::new(last_saved_revision)),
        // After replaying a non-empty durable journal the in-memory world is
        // newer than the full-snapshot fingerprint; leave the fingerprint
        // unknown so the next checkpoint/coalesced tick persists a compacted
        // full snapshot and prunes journal rows.
        last_saved_fingerprint: Arc::new(std::sync::Mutex::new(if journal_pending {
            None
        } else {
            Some(fingerprint)
        })),
        last_saved_marker: Arc::new(std::sync::Mutex::new(Some(initial_marker))),
        persist_epoch: Arc::new(AtomicU64::new(0)),
        journal_schema_ready: Arc::new(std::sync::atomic::AtomicBool::new(journal_schema_ready)),
        last_persistence_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        persistence_stats: Arc::new(PersistenceStats::default()),
        tick_persist_interval_ms: config
            .tick_persist_interval_ms
            .unwrap_or(DEFAULT_TICK_PERSIST_INTERVAL_MS)
            .max(1),
        tick_persist: Arc::new(TickPersistControl::default()),
        catchup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        runtime_heartbeat: Arc::new(std::sync::Mutex::new(None)),
        shutdown: CancelToken::new(),
        catchup_task: Arc::new(Mutex::new(None)),
        read_model_builds: Arc::new(AtomicU64::new(0)),
        market_list_core_cache: Arc::new(std::sync::Mutex::new(
            crate::state::MarketListCoreCache::default(),
        )),
        projections: Arc::new(ProjectionCacheCore::new()),
        event_log: Arc::new(std::sync::Mutex::new(event_log)),
        event_log_marker: Arc::new(std::sync::Mutex::new(event_log_marker)),
        hardening: Arc::new(HardeningState::new(config.hardening.limits.clone())),
        observability,
    };
    let state = AppState {
        runtime: Arc::new(runtime),
        hardening_config: Arc::new(config.hardening.clone()),
        catalog,
        catalog_index,
        content: Arc::new(content),
        config: Arc::new(game_config),
        pricebook: loaded_pricebook.map(Arc::new),
        games_catalog: loaded_games
            .as_ref()
            .map(|loaded| Arc::clone(&loaded.catalog)),
        data_dir: config.data_dir,
        allowed_images,
        operator_key: Arc::new(config.operator_key),
        session_secret: Arc::new(config.session_secret.into_bytes()),
        version: config.version,
        test_helpers: config.test_helpers,
        screener_cache: Arc::new(std::sync::Mutex::new(crate::state::ScreenerCache::default())),
        economy_metrics_cache: Arc::new(std::sync::Mutex::new(
            crate::state::EconomyMetricsCache::default(),
        )),
    };
    if restart_pending {
        let handle = crate::clock::spawn_recovery_catchup_task(state.clone());
        *state.catchup_task.lock().await = Some((String::new(), handle));
    }
    Ok(state)
}

/// Helper used by tests: loads the repository `data/` directory path.
#[must_use]
pub fn default_data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use super::retry_async;

    #[tokio::test]
    async fn retry_async_succeeds_after_transient_failures() {
        let calls = Arc::new(AtomicU32::new(0));
        let seen = Arc::clone(&calls);
        let result: Result<u32, &'static str> =
            retry_async(4, Duration::from_millis(1), move || {
                let seen = Arc::clone(&seen);
                let attempt = seen.fetch_add(1, Ordering::SeqCst) + 1;
                async move {
                    if attempt < 3 {
                        Err("transient")
                    } else {
                        Ok(attempt)
                    }
                }
            })
            .await;
        assert_eq!(result, Ok(3));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn retry_async_is_bounded_on_persistent_failure() {
        let calls = Arc::new(AtomicU32::new(0));
        let seen = Arc::clone(&calls);
        let result: Result<(), &'static str> =
            retry_async(3, Duration::from_millis(1), move || {
                let seen = Arc::clone(&seen);
                seen.fetch_add(1, Ordering::SeqCst);
                async { Err("down") }
            })
            .await;
        assert_eq!(result, Err("down"));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }
}
