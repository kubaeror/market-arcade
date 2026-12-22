//! Operator CLI helpers: database migrations and world reset.
//!
//! These functions are invoked by `vault730-server migrate` and
//! `vault730-server reset` (see `main.rs`). Runtime requests keep using the
//! operator HTTP endpoints; the CLI exists for bootstrap and local operations.

use std::path::Path;

use anyhow::{Context, bail};
use domain::Difficulty;
use engine::world::initialize_new_world;
use persistence::{PgWorldStore, StoredWorld, WorldStore};

use crate::bootstrap::{load_catalog_data, load_content_data, random_world_seed};
use crate::state::now_ms;

/// Applies pending PostgreSQL migrations to `database_url`.
///
/// `SQLx` acquires its own migration lock/transaction; `migrate` intentionally
/// does not take the single-writer API lock so it can run before bootstrapping
/// the server, while concurrent migration attempts still serialize on `SQLx`'s
/// migration lock.
///
/// # Errors
///
/// Returns an error when the database cannot be reached or a migration fails.
pub async fn migrate_database(database_url: &str) -> anyhow::Result<()> {
    let pool = persistence::db::connect(database_url)
        .await
        .context("connect to PostgreSQL")?;
    persistence::run_migrations(&pool)
        .await
        .context("run migrations")?;
    Ok(())
}

/// Arguments for the CLI world reset.
#[derive(Debug, Clone)]
pub struct ResetOptions {
    /// Data directory containing `catalog.json` and `content/`.
    pub data_dir: std::path::PathBuf,
    /// PostgreSQL connection URL (required: an in-memory reset is a no-op).
    pub database_url: String,
    /// Optional deterministic world seed (random when `None`).
    pub seed: Option<u64>,
    /// Optional demo profile name created in the fresh world.
    pub demo_profile: Option<String>,
    /// Difficulty for the optional demo profile.
    pub difficulty: Difficulty,
}

/// Summary printed by the CLI reset command.
#[derive(Debug, Clone)]
pub struct ResetSummary {
    /// Seed of the fresh world.
    pub seed: u64,
    /// Persisted revision (1, or 2 after creating a demo profile).
    pub revision: u64,
    /// World time after initialization.
    pub world_time_ms: i64,
    /// Demo profile id, when one was requested.
    pub demo_profile_id: Option<String>,
}

/// Clears the stored snapshot and initializes a fresh world for `seed`.
///
/// The operator HTTP endpoint remains the in-process reset path; this helper
/// is for bootstrapping/resetting a database from scripts.
///
/// # Errors
///
/// Returns an error when the data files are invalid, the database is
/// unreachable/migration fails, the world cannot be initialized or the
/// snapshot cannot be saved.
pub async fn reset_database(options: &ResetOptions) -> anyhow::Result<ResetSummary> {
    let catalog = load_catalog_data(&options.data_dir)
        .map_err(|err| anyhow::anyhow!("load catalog: {err}"))?;
    let content = load_content_data(&options.data_dir.join("content"))
        .map_err(|err| anyhow::anyhow!("load content: {err}"))?;
    let config = content.config.clone();
    let pool = persistence::db::connect(&options.database_url)
        .await
        .context("connect to PostgreSQL")?;
    let store = PgWorldStore::new(pool.clone());
    // Acquire the same exclusive advisory lock as the API server before any
    // migration/snapshot write: refuse safely while a live API owns the world.
    let writer_guard = store
        .acquire_writer_guard()
        .await
        .context(
            "acquire exclusive PostgreSQL writer lock (stop the running API server before reset)",
        )?
        .context("PostgreSQL writer guard unavailable")?;
    persistence::run_migrations(&pool)
        .await
        .context("run migrations")?;
    let now = now_ms();
    let seed = options.seed.unwrap_or_else(random_world_seed);
    let mut world = initialize_new_world(&catalog, &content, &config, seed, now)
        .map_err(|err| anyhow::anyhow!("initialize world: {err}"))?;
    let demo_profile_id = match options.demo_profile.as_deref() {
        Some(name) => {
            let profile = world
                .create_profile(name, options.difficulty, None, now)
                .map_err(|err| anyhow::anyhow!("create demo profile: {err}"))?;
            Some(profile.id)
        }
        None => None,
    };
    let value = world
        .to_snapshot_value()
        .map_err(|err| anyhow::anyhow!("serialize world: {err}"))?;
    let snapshot = StoredWorld::from_world_value(value, now)
        .map_err(|err| anyhow::anyhow!("snapshot: {err}"))?;
    let revision = snapshot.revision;
    writer_guard
        .check_health()
        .await
        .context("verify exclusive PostgreSQL writer lock before reset")?;
    store.clear().await.context("clear existing snapshot")?;
    writer_guard
        .check_health()
        .await
        .context("verify exclusive PostgreSQL writer lock before saving reset snapshot")?;
    store.save(snapshot).await.context("save fresh snapshot")?;
    writer_guard
        .release()
        .await
        .context("release PostgreSQL writer lock")?;
    Ok(ResetSummary {
        seed,
        revision,
        world_time_ms: world.world_time_ms,
        demo_profile_id,
    })
}

/// Validates that a data directory exists and contains readable files.
///
/// # Errors
///
/// Returns an error when `data_dir` is not a directory.
pub fn ensure_data_dir(data_dir: &Path) -> anyhow::Result<()> {
    if !data_dir.is_dir() {
        bail!("data directory not found: {}", data_dir.display());
    }
    Ok(())
}
