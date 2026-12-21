//! Server bootstrap: load data files, connect/migrate Postgres, load or
//! initialize the persistent world and build [`AppState`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use domain::DomainError;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use engine::WorldError;
use engine::world::{World, initialize_new_world};
use persistence::{MemoryWorldStore, PgWorldStore, StoreError, StoredWorld, WorldStore};
use sqlx::PgPool;
use tokio::sync::{Mutex, broadcast};
use tracing::{info, warn};

use crate::state::{AppState, now_ms, snapshot_fingerprint};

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

/// Loads and parses the six content JSON files beneath `content_dir`.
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
    let value = world.to_snapshot_value()?;
    Ok(StoredWorld::from_world_value(value, saved_at_ms)?)
}

/// Connects to PostgreSQL when configured, runs migrations, then boots with
/// the PostgreSQL store (falling back to the in-memory store with a warning
/// when the database is unreachable).
///
/// # Errors
///
/// Returns [`BootstrapError`] when data files are invalid, migrations fail on
/// a reachable database, or the world cannot be loaded/initialized.
pub async fn bootstrap(config: ServerConfig) -> Result<AppState, BootstrapError> {
    let db = if let Some(url) = config
        .database_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        match persistence::db::connect(url).await {
            Ok(pool) => {
                persistence::run_migrations(&pool).await?;
                info!("connected to PostgreSQL and ran migrations");
                Some(pool)
            }
            Err(err) => {
                warn!(%err, "database unavailable at startup; using in-memory world store");
                None
            }
        }
    } else {
        info!("DATABASE_URL not set; using in-memory world store");
        None
    };
    let store: Arc<dyn WorldStore> = match &db {
        Some(pool) => Arc::new(PgWorldStore::new(pool.clone())),
        None => Arc::new(MemoryWorldStore::new()),
    };
    bootstrap_inner(config, store, db).await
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
    bootstrap_inner(config, store, None).await
}

async fn bootstrap_inner(
    config: ServerConfig,
    store: Arc<dyn WorldStore>,
    db: Option<PgPool>,
) -> Result<AppState, BootstrapError> {
    let catalog = load_catalog_data(&config.data_dir)?;
    let content = load_content_data(&config.data_dir.join("content"))?;
    let game_config = content.config.clone();
    let allowed_images: Arc<BTreeSet<String>> = Arc::new(
        catalog
            .image_files()
            .into_iter()
            .chain(std::iter::once("placeholder-item.svg".to_string()))
            .collect(),
    );

    let now = now_ms();
    let loaded = store.load().await?;
    let (world, last_saved_revision) = if let Some(stored) = loaded {
        let row_revision = stored.revision;
        let mut world = World::from_snapshot_value(stored.state)?;
        world.hydrate_legacy_market(&catalog, &game_config);
        world.hydrate_progression(&content);
        world.hydrate_world_content(&content);
        if world.revision != row_revision {
            return Err(BootstrapError::RevisionMismatch {
                row: row_revision,
                snapshot: world.revision,
            });
        }
        if world.recover_after_restart(now).is_some() {
            let snapshot = snapshot_from_world(&world, now)?;
            store.save(snapshot).await?;
            info!(
                revision = world.revision,
                "recovered persisted active session as offline x1"
            );
        } else {
            info!(
                revision = world.revision,
                world_time_ms = world.world_time_ms,
                "loaded world snapshot"
            );
        }
        let revision = world.revision;
        (world, revision)
    } else {
        let seed = config.world_seed.unwrap_or_else(random_world_seed);
        let world = initialize_new_world(&catalog, &content, &game_config, seed, now)?;
        let snapshot = snapshot_from_world(&world, now)?;
        store.save(snapshot).await?;
        info!(
            seed,
            revision = world.revision,
            profiles = world.profiles.len(),
            "initialized new world"
        );
        let revision = world.revision;
        (world, revision)
    };
    info!(
        catalog_version = %catalog.catalog_version,
        content_version = %content.content_version,
        "loaded catalog and content"
    );
    let fingerprint_value = world.to_snapshot_value()?;
    let fingerprint = snapshot_fingerprint(&fingerprint_value)
        .map_err(|err| BootstrapError::Snapshot(err.to_string()))?;
    let (events, _) = broadcast::channel(256);
    Ok(AppState {
        store,
        catalog: Arc::new(catalog),
        content: Arc::new(content),
        config: Arc::new(game_config),
        world: Arc::new(Mutex::new(world)),
        events,
        db,
        data_dir: config.data_dir,
        allowed_images,
        operator_key: Arc::new(config.operator_key),
        session_secret: Arc::new(config.session_secret.into_bytes()),
        version: config.version,
        test_helpers: config.test_helpers,
        save_lock: Arc::new(Mutex::new(())),
        last_saved_revision: Arc::new(AtomicU64::new(last_saved_revision)),
        last_saved_fingerprint: Arc::new(Mutex::new(Some(fingerprint))),
        catchup_task: Arc::new(Mutex::new(None)),
    })
}

/// Helper used by tests: loads the repository `data/` directory path.
#[must_use]
pub fn default_data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}
