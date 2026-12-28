//! Operator CLI helpers: database migrations and world reset.
//!
//! These functions are invoked by `vault730-server migrate` and
//! `vault730-server reset` (see `main.rs`). Runtime requests keep using the
//! operator HTTP endpoints; the CLI exists for bootstrap and local operations.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, bail};
use domain::Difficulty;
use engine::world::initialize_new_world_with_pricebook;
use persistence::{PgWorldStore, StoredWorld, WorldStore, WriterGuard};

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
    /// Persisted revision (1, 2 after creating a demo profile, plus one when
    /// an offline `PriceBook` is applied).
    pub revision: u64,
    /// World time after initialization.
    pub world_time_ms: i64,
    /// Demo profile id, when one was requested.
    pub demo_profile_id: Option<String>,
}

/// Validated data artifacts prepared for an admin CLI world reset.
struct ResetContext {
    catalog: domain::catalog::Catalog,
    content: domain::content::ContentBundle,
    pricebook: Option<crate::pricebook::LoadedPriceBook>,
    games: Option<crate::games::LoadedGames>,
}

impl ResetContext {
    fn load(data_dir: &Path) -> anyhow::Result<Self> {
        let catalog =
            load_catalog_data(data_dir).map_err(|err| anyhow::anyhow!("load catalog: {err}"))?;
        let content = load_content_data(&data_dir.join("content"))
            .map_err(|err| anyhow::anyhow!("load content: {err}"))?;
        let pricebook = crate::pricebook::load_pricebook_data(data_dir)
            .map_err(|err| anyhow::anyhow!("load pricebook: {err}"))?;
        let games = crate::games::load_games_data(
            data_dir,
            &catalog,
            &content,
            pricebook.as_ref().map(|loaded| &loaded.book),
        )
        .map_err(|err| anyhow::anyhow!("load games: {err}"))?;
        Ok(Self {
            catalog,
            content,
            pricebook,
            games,
        })
    }
}

fn initialize_reset_world(
    context: &ResetContext,
    seed: u64,
    now: i64,
) -> anyhow::Result<engine::World> {
    let (mut world, _) = initialize_new_world_with_pricebook(
        &context.catalog,
        &context.content,
        &context.content.config,
        seed,
        now,
        context
            .pricebook
            .as_ref()
            .map(|loaded| (&loaded.book, loaded.sha256.as_str())),
    )
    .map_err(|err| anyhow::anyhow!("initialize world: {err}"))?;
    if let Some(games) = &context.games {
        world
            .attach_games_catalog_arc(Arc::clone(&games.catalog))
            .map_err(|err| anyhow::anyhow!("attach games catalog: {err}"))?;
    }
    Ok(world)
}

/// Atomically replaces the stored snapshot with a fresh world for `seed`.
///
/// The operator HTTP endpoint remains the in-process reset path; this helper
/// is for bootstrapping/resetting a database from scripts. It holds the same
/// exclusive writer lock as the API and releases it even on failure.
///
/// # Errors
///
/// Returns an error when the data files are invalid, the database is
/// unreachable/migration fails, the world cannot be initialized or the
/// snapshot cannot be replaced.
pub async fn reset_database(options: &ResetOptions) -> anyhow::Result<ResetSummary> {
    let context = ResetContext::load(&options.data_dir)?;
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
    let outcome: anyhow::Result<ResetSummary> = async {
        persistence::run_migrations(&pool)
            .await
            .context("run migrations")?;
        let now = now_ms();
        let seed = options.seed.unwrap_or_else(random_world_seed);
        let mut world = initialize_reset_world(&context, seed, now)?;
        let demo_profile_id = match options.demo_profile.as_deref() {
            Some(name) => {
                let profile = world
                    .create_profile(name, options.difficulty, None, now)
                    .map_err(|err| anyhow::anyhow!("create demo profile: {err}"))?;
                Some(profile.id)
            }
            None => None,
        };
        let snapshot = StoredWorld::from_world(&world, now)
            .map_err(|err| anyhow::anyhow!("snapshot: {err}"))?;
        let revision = snapshot.revision;
        write_reset_snapshot(&store, writer_guard.as_ref(), snapshot).await?;
        Ok(ResetSummary {
            seed,
            revision,
            world_time_ms: world.world_time_ms,
            demo_profile_id,
        })
    }
    .await;
    if let Err(err) = outcome {
        if let Err(release_err) = writer_guard.release().await {
            tracing::warn!(%release_err, "failed to release PostgreSQL writer lock after reset failure");
        }
        return Err(err);
    }
    outcome
}

/// Verifies the exclusive writer lock, atomically replaces the stored
/// snapshot (no clear-then-save window), then releases the lock even when the
/// replacement fails.
async fn write_reset_snapshot(
    store: &dyn WorldStore,
    writer_guard: &dyn WriterGuard,
    snapshot: StoredWorld,
) -> anyhow::Result<()> {
    let outcome: anyhow::Result<()> = async {
        writer_guard
            .check_health()
            .await
            .context("verify exclusive PostgreSQL writer lock before reset")?;
        store
            .replace(snapshot)
            .await
            .context("atomically replace stored reset snapshot")?;
        Ok(())
    }
    .await;
    let release_result = writer_guard
        .release()
        .await
        .context("release PostgreSQL writer lock");
    match (outcome, release_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(err), Ok(())) => Err(err),
        (Err(err), Err(release_err)) => {
            tracing::warn!(%release_err, "also failed to release PostgreSQL writer lock after reset error");
            Err(err)
        }
        (Ok(()), Err(release_err)) => Err(release_err),
    }
}

/// Options for the offline `vault730-server trace` replay debugger CLI.
#[derive(Debug, Clone)]
pub struct TraceOptions {
    /// Path to a serialized `ReplayLog` JSON file.
    pub log_path: std::path::PathBuf,
    /// Optional data directory used to resolve catalog display names.
    pub data_dir: Option<std::path::PathBuf>,
    /// Exact revision to reconstruct.
    pub revision: Option<u64>,
    /// Tick to reconstruct (last retained entry at or before the tick).
    pub tick: Option<u64>,
    /// Emit JSON instead of the human-readable text report.
    pub json: bool,
}

/// Renders an offline event-log trace report for the CLI.
///
/// # Errors
///
/// Returns an error when the log file cannot be read/validated, the requested
/// revision/tick is unavailable or output serialization fails.
pub fn run_trace_cli(options: &TraceOptions) -> anyhow::Result<String> {
    if options.revision.is_some() && options.tick.is_some() {
        bail!("specify either --revision or --tick, not both");
    }
    let bytes = std::fs::read(&options.log_path)
        .with_context(|| format!("read event log `{}`", options.log_path.display()))?;
    let log = engine::event_log::ReplayLog::from_json_bytes(&bytes)
        .map_err(|err| anyhow::anyhow!("invalid event log: {err} ({})", err.code()))?;
    let catalog = match &options.data_dir {
        Some(data_dir) => Some(
            load_catalog_data(data_dir).map_err(|err| anyhow::anyhow!("load catalog: {err}"))?,
        ),
        None => None,
    };
    let response = crate::event_trace::build_offline_trace(
        &log,
        options.revision,
        options.tick,
        catalog.as_ref(),
    )
    .map_err(|err| anyhow::anyhow!("replay failed: {err} ({})", err.code()))?;
    if options.json {
        serde_json::to_string_pretty(&response)
            .map_err(|err| anyhow::anyhow!("serialize trace: {err}"))
    } else {
        Ok(crate::event_trace::render_trace_text(&response))
    }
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use async_trait::async_trait;
    use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore, WriterGuard};
    use serde_json::json;

    use super::{ResetContext, initialize_reset_world, write_reset_snapshot};

    fn snapshot(revision: u64) -> StoredWorld {
        StoredWorld::from_world_value(
            json!({ "schema_version": engine::world::WORLD_SCHEMA_VERSION, "revision": revision }),
            1_000,
        )
        .expect("valid test snapshot")
    }

    struct FakeGuard {
        healthy: AtomicBool,
        released: AtomicBool,
        release_error: bool,
    }

    impl FakeGuard {
        fn new() -> Self {
            Self {
                healthy: AtomicBool::new(true),
                released: AtomicBool::new(false),
                release_error: false,
            }
        }
    }

    #[async_trait]
    impl WriterGuard for FakeGuard {
        fn is_healthy(&self) -> bool {
            self.healthy.load(Ordering::SeqCst)
        }

        async fn check_health(&self) -> Result<(), StoreError> {
            if self.is_healthy() {
                Ok(())
            } else {
                Err(StoreError::WriterLockLost("injected lost guard".into()))
            }
        }

        async fn release(&self) -> Result<(), StoreError> {
            self.healthy.store(false, Ordering::SeqCst);
            self.released.store(true, Ordering::SeqCst);
            if self.release_error {
                Err(StoreError::WriterLockLost(
                    "injected release failure".into(),
                ))
            } else {
                Ok(())
            }
        }
    }

    struct FailingReplaceStore {
        inner: MemoryWorldStore,
        fail_replace: bool,
        replaces: AtomicU32,
        clears: AtomicU32,
        saves: AtomicU32,
    }

    impl FailingReplaceStore {
        fn new(initial: Option<StoredWorld>, fail_replace: bool) -> Self {
            Self {
                inner: initial.map_or_else(MemoryWorldStore::new, MemoryWorldStore::with_snapshot),
                fail_replace,
                replaces: AtomicU32::new(0),
                clears: AtomicU32::new(0),
                saves: AtomicU32::new(0),
            }
        }
    }

    #[async_trait]
    impl WorldStore for FailingReplaceStore {
        async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
            self.inner.load().await
        }

        async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
            self.saves.fetch_add(1, Ordering::SeqCst);
            self.inner.save(snapshot).await
        }

        async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
            self.replaces.fetch_add(1, Ordering::SeqCst);
            if self.fail_replace {
                return Err(StoreError::InvalidSnapshot(
                    "injected atomic replace failure".into(),
                ));
            }
            self.inner.replace(snapshot).await
        }

        async fn clear(&self) -> Result<(), StoreError> {
            self.clears.fetch_add(1, Ordering::SeqCst);
            self.inner.clear().await
        }
    }

    #[test]
    fn admin_reset_attaches_loaded_games_catalog_before_snapshot_save() {
        let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let context = ResetContext::load(&data_dir).expect("load reset context");
        let world = initialize_reset_world(&context, 77, 1_766_210_000_000)
            .expect("initialize reset world");
        assert!(world.games_available());
        assert_eq!(world.games_catalog.version(), Some("1.0.0"));
        assert_eq!(world.games_catalog.case_count(), 100);
        assert_eq!(world.games_catalog.seasons().len(), 4);
        assert!(world.games.is_empty());
        let snapshot = world.to_snapshot_value().expect("serialize reset snapshot");
        assert!(snapshot.get("games").is_none());
        assert!(snapshot.get("games_catalog").is_none());
    }

    #[tokio::test]
    async fn reset_failure_releases_lock_without_clearing_or_losing_snapshot() {
        let store = FailingReplaceStore::new(Some(snapshot(5)), true);
        let guard = FakeGuard::new();
        let err = write_reset_snapshot(&store, &guard, snapshot(1))
            .await
            .expect_err("injected replace failure surfaces");
        assert!(format!("{err:#}").contains("atomically replace stored reset snapshot"));
        assert!(guard.released.load(Ordering::SeqCst));
        assert!(!guard.healthy.load(Ordering::SeqCst));
        assert_eq!(store.clears.load(Ordering::SeqCst), 0);
        assert_eq!(store.saves.load(Ordering::SeqCst), 0);
        assert_eq!(store.replaces.load(Ordering::SeqCst), 1);
        let stored = store
            .inner
            .peek()
            .await
            .expect("old snapshot must remain intact");
        assert_eq!(stored.revision, 5);
        assert_eq!(stored, snapshot(5));
    }

    #[tokio::test]
    async fn reset_success_uses_atomic_replace_and_releases_lock() {
        let store = FailingReplaceStore::new(Some(snapshot(5)), false);
        let guard = FakeGuard::new();
        write_reset_snapshot(&store, &guard, snapshot(1))
            .await
            .expect("reset writes atomically");
        assert!(guard.released.load(Ordering::SeqCst));
        assert_eq!(store.replaces.load(Ordering::SeqCst), 1);
        assert_eq!(store.clears.load(Ordering::SeqCst), 0);
        assert_eq!(store.saves.load(Ordering::SeqCst), 0);
        assert_eq!(
            store
                .inner
                .peek()
                .await
                .expect("replaced snapshot")
                .revision,
            1
        );
    }

    #[tokio::test]
    async fn reset_failure_before_replace_still_releases_lock() {
        let store = FailingReplaceStore::new(Some(snapshot(5)), false);
        let guard = FakeGuard::new();
        guard.healthy.store(false, Ordering::SeqCst);
        let err = write_reset_snapshot(&store, &guard, snapshot(1))
            .await
            .expect_err("lost healthy guard aborts before write");
        assert!(
            format!("{err:#}").contains("verify exclusive PostgreSQL writer lock before reset")
        );
        assert!(guard.released.load(Ordering::SeqCst));
        assert_eq!(store.replaces.load(Ordering::SeqCst), 0);
        assert_eq!(store.inner.peek().await.expect("old snapshot").revision, 5);
    }

    #[tokio::test]
    async fn reset_reports_release_failure_after_successful_replace() {
        let store = FailingReplaceStore::new(Some(snapshot(5)), false);
        let guard = FakeGuard {
            release_error: true,
            ..FakeGuard::new()
        };
        let err = write_reset_snapshot(&store, &guard, snapshot(1))
            .await
            .expect_err("release failure must be surfaced");
        assert!(format!("{err:#}").contains("release PostgreSQL writer lock"));
        assert!(guard.released.load(Ordering::SeqCst));
        assert_eq!(store.inner.peek().await.expect("new snapshot").revision, 1);
    }
}
