//! PostgreSQL snapshot store and migrations.

use async_trait::async_trait;
use sqlx::PgPool;

use crate::error::StoreError;
use crate::store::{StoredWorld, WorldStore};
use crate::writer_lock::{PgWriterLock, WriterGuard};

/// Runs the embedded `SQLx` migrations against `pool`.
///
/// # Errors
///
/// Returns [`StoreError::Migration`] when a migration fails.
pub async fn run_migrations(pool: &PgPool) -> Result<(), StoreError> {
    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

/// PostgreSQL-backed world snapshot store (`world_state` single row).
#[derive(Debug, Clone)]
pub struct PgWorldStore {
    pool: PgPool,
}

impl PgWorldStore {
    /// Wraps an existing pool. Run [`run_migrations`] before first use.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Access to the underlying pool.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

#[async_trait]
impl WorldStore for PgWorldStore {
    async fn acquire_writer_guard(&self) -> Result<Option<Box<dyn WriterGuard>>, StoreError> {
        let lock = PgWriterLock::acquire(&self.pool).await?;
        Ok(Some(Box::new(lock)))
    }

    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        let row = sqlx::query_as::<_, (i64, i64, Vec<u8>)>(
            "SELECT revision, ((EXTRACT(EPOCH FROM saved_at) * 1000)::BIGINT), state \
             FROM world_state WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        let Some((revision, saved_at_ms, state)) = row else {
            return Ok(None);
        };
        let row_revision = u64::try_from(revision)
            .map_err(|_| StoreError::InvalidSnapshot("negative revision".into()))?;
        let stored = StoredWorld::from_encoded(state, saved_at_ms)?;
        if stored.revision != row_revision {
            return Err(StoreError::InvalidSnapshot(format!(
                "stored row revision {row_revision} does not match snapshot revision {}",
                stored.revision
            )));
        }
        Ok(Some(stored))
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let attempted_revision = snapshot.revision;
        let revision = i64::try_from(snapshot.revision)
            .map_err(|_| StoreError::InvalidSnapshot("revision out of range".into()))?;
        let saved = sqlx::query_scalar::<_, i64>(
            "INSERT INTO world_state (id, revision, saved_at, state) \
             VALUES (1, $1, to_timestamp($2::DOUBLE PRECISION / 1000.0), $3) \
             ON CONFLICT (id) DO UPDATE \
             SET revision = EXCLUDED.revision, \
                 saved_at = EXCLUDED.saved_at, \
                 state = EXCLUDED.state \
             WHERE world_state.revision < EXCLUDED.revision \
             RETURNING revision",
        )
        .bind(revision)
        .bind(snapshot.saved_at_ms)
        .bind(snapshot.state)
        .fetch_optional(&self.pool)
        .await?;
        if saved.is_some() {
            return Ok(());
        }
        let stored = sqlx::query_scalar::<_, i64>("SELECT revision FROM world_state WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        Err(StoreError::RevisionConflict {
            stored: stored.and_then(|value| u64::try_from(value).ok()),
            attempted: attempted_revision,
        })
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let revision = i64::try_from(snapshot.revision)
            .map_err(|_| StoreError::InvalidSnapshot("revision out of range".into()))?;
        let attempted_revision = snapshot.revision;
        let saved = sqlx::query_scalar::<_, i64>(
            "INSERT INTO world_state (id, revision, saved_at, state) \
             VALUES (1, $1, to_timestamp($2::DOUBLE PRECISION / 1000.0), $3) \
             ON CONFLICT (id) DO UPDATE \
             SET revision = EXCLUDED.revision, \
                 saved_at = EXCLUDED.saved_at, \
                 state = EXCLUDED.state \
             WHERE world_state.revision <= EXCLUDED.revision \
             RETURNING revision",
        )
        .bind(revision)
        .bind(snapshot.saved_at_ms)
        .bind(snapshot.state)
        .fetch_optional(&self.pool)
        .await?;
        if saved.is_some() {
            return Ok(());
        }
        let stored = sqlx::query_scalar::<_, i64>("SELECT revision FROM world_state WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        Err(StoreError::RevisionConflict {
            stored: stored.and_then(|value| u64::try_from(value).ok()),
            attempted: attempted_revision,
        })
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let revision = i64::try_from(snapshot.revision)
            .map_err(|_| StoreError::InvalidSnapshot("revision out of range".into()))?;
        sqlx::query(
            "INSERT INTO world_state (id, revision, saved_at, state) \
             VALUES (1, $1, to_timestamp($2::DOUBLE PRECISION / 1000.0), $3) \
             ON CONFLICT (id) DO UPDATE \
             SET revision = EXCLUDED.revision, \
                 saved_at = EXCLUDED.saved_at, \
                 state = EXCLUDED.state",
        )
        .bind(revision)
        .bind(snapshot.saved_at_ms)
        .bind(snapshot.state)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn clear(&self) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM world_state WHERE id = 1")
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
