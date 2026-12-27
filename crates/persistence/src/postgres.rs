//! PostgreSQL snapshot store and migrations.

use async_trait::async_trait;
use sqlx::PgPool;

use crate::delta::{StoredDelta, apply_delta_to_value, inspect_delta};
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

fn i64_revision(revision: u64) -> Result<i64, StoreError> {
    i64::try_from(revision).map_err(|_| StoreError::InvalidSnapshot("revision out of range".into()))
}

fn u64_revision(revision: i64, context: &str) -> Result<u64, StoreError> {
    u64::try_from(revision).map_err(|_| StoreError::Journal(format!("negative {context} revision")))
}

async fn latest_revision_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<Option<i64>, StoreError> {
    let checkpoint: Option<i64> =
        sqlx::query_scalar("SELECT revision FROM world_state WHERE id = 1 FOR UPDATE")
            .fetch_optional(&mut **tx)
            .await?;
    let journal: Option<i64> = sqlx::query_scalar("SELECT MAX(revision) FROM world_journal")
        .fetch_one(&mut **tx)
        .await?;
    Ok(match (checkpoint, journal) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (Some(only), None) | (None, Some(only)) => Some(only),
        (None, None) => None,
    })
}

async fn prune_journal_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    revision: i64,
) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM world_journal WHERE revision <= $1")
        .bind(revision)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[async_trait]
impl WorldStore for PgWorldStore {
    fn supports_journal(&self) -> bool {
        true
    }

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
            let journal_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM world_journal")
                .fetch_one(&self.pool)
                .await?;
            if journal_rows > 0 {
                return Err(StoreError::Journal(
                    "world journal has rows without a baseline snapshot".to_string(),
                ));
            }
            return Ok(None);
        };
        let row_revision = u64_revision(revision, "snapshot")?;
        let stored = StoredWorld::from_encoded(state, saved_at_ms)?;
        if stored.revision != row_revision {
            return Err(StoreError::InvalidSnapshot(format!(
                "stored row revision {row_revision} does not match snapshot revision {}",
                stored.revision
            )));
        }
        let journal = sqlx::query_as::<_, (i64, i64, Vec<u8>, i64)>(
            "SELECT revision, base_revision, state, \
                    ((EXTRACT(EPOCH FROM saved_at) * 1000)::BIGINT) \
             FROM world_journal WHERE revision > $1 ORDER BY revision ASC",
        )
        .bind(revision)
        .fetch_all(&self.pool)
        .await?;
        if journal.is_empty() {
            return Ok(Some(stored));
        }
        let mut value = stored.decoded_value()?;
        let mut current_revision = row_revision;
        let mut saved_at = saved_at_ms;
        for (row_revision, row_base, state, row_saved_at) in journal {
            let row_revision = u64_revision(row_revision, "journal")?;
            let row_base = u64_revision(row_base, "journal base")?;
            let row = StoredDelta::from_encoded(state, row_saved_at, None)?;
            if row.revision != row_revision || row.base_revision != row_base {
                return Err(StoreError::Journal(format!(
                    "journal row revision {row_revision} disagrees with envelope ({}/{})",
                    row.base_revision, row.revision
                )));
            }
            let delta = row.decoded_delta()?;
            if delta.base_revision != current_revision {
                return Err(StoreError::Journal(format!(
                    "journal chain gap: expected base revision {current_revision}, row {} has base {}",
                    delta.revision, delta.base_revision
                )));
            }
            apply_delta_to_value(&mut value, &delta)?;
            current_revision = delta.revision;
            saved_at = row_saved_at;
        }
        let materialized = StoredWorld::from_world_value(value, saved_at)?;
        if materialized.revision != current_revision {
            return Err(StoreError::Journal(format!(
                "materialized revision {} disagrees with chain revision {current_revision}",
                materialized.revision
            )));
        }
        Ok(Some(materialized))
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let attempted_revision = snapshot.revision;
        let revision = i64_revision(snapshot.revision)?;
        let mut tx = self.pool.begin().await?;
        let latest = latest_revision_tx(&mut tx).await?;
        if let Some(latest) = latest
            && u64_revision(latest, "stored")? >= snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(u64_revision(latest, "stored")?),
                attempted: attempted_revision,
            });
        }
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
        .execute(&mut *tx)
        .await?;
        prune_journal_tx(&mut tx, revision).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let revision = i64_revision(snapshot.revision)?;
        let attempted_revision = snapshot.revision;
        let mut tx = self.pool.begin().await?;
        let latest = latest_revision_tx(&mut tx).await?;
        if let Some(latest) = latest
            && u64_revision(latest, "stored")? > snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(u64_revision(latest, "stored")?),
                attempted: attempted_revision,
            });
        }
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
        .execute(&mut *tx)
        .await?;
        prune_journal_tx(&mut tx, revision).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let revision = i64_revision(snapshot.revision)?;
        let mut tx = self.pool.begin().await?;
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
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM world_journal")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn clear(&self) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM world_journal")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM world_state WHERE id = 1")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn append_delta(&self, delta: StoredDelta) -> Result<(), StoreError> {
        let meta = inspect_delta(&delta.state)?;
        if meta.revision != delta.revision || meta.base_revision != delta.base_revision {
            return Err(StoreError::RevisionConflict {
                stored: Some(meta.revision),
                attempted: delta.revision,
            });
        }
        let revision = i64_revision(delta.revision)?;
        let base_revision = i64_revision(delta.base_revision)?;
        let mut tx = self.pool.begin().await?;
        let Some(latest) = latest_revision_tx(&mut tx).await? else {
            return Err(StoreError::Journal(
                "cannot append a delta before the baseline snapshot exists".to_string(),
            ));
        };
        let latest_u64 = u64_revision(latest, "stored")?;
        if delta.base_revision != latest_u64 || delta.revision <= latest_u64 {
            return Err(StoreError::RevisionConflict {
                stored: Some(latest_u64),
                attempted: delta.revision,
            });
        }
        let inserted = sqlx::query(
            "INSERT INTO world_journal (revision, base_revision, saved_at, state) \
             VALUES ($1, $2, to_timestamp($3::DOUBLE PRECISION / 1000.0), $4) \
             ON CONFLICT (revision) DO NOTHING",
        )
        .bind(revision)
        .bind(base_revision)
        .bind(delta.saved_at_ms)
        .bind(delta.state)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() != 1 {
            return Err(StoreError::RevisionConflict {
                stored: Some(latest_u64),
                attempted: delta.revision,
            });
        }
        tx.commit().await?;
        Ok(())
    }

    async fn load_journal(&self) -> Result<Vec<StoredDelta>, StoreError> {
        let rows = sqlx::query_as::<_, (i64, i64, Vec<u8>, i64)>(
            "SELECT revision, base_revision, state, \
                    ((EXTRACT(EPOCH FROM saved_at) * 1000)::BIGINT) \
             FROM world_journal ORDER BY revision ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for (revision, base_revision, state, saved_at) in rows {
            let stored = StoredDelta::from_encoded(state, saved_at, None)?;
            let row_revision = u64_revision(revision, "journal")?;
            let row_base = u64_revision(base_revision, "journal base")?;
            if stored.revision != row_revision || stored.base_revision != row_base {
                return Err(StoreError::Journal(format!(
                    "journal row revision {row_revision} disagrees with envelope ({}/{})",
                    stored.base_revision, stored.revision
                )));
            }
            out.push(stored);
        }
        Ok(out)
    }

    async fn journal_len(&self) -> Result<usize, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM world_journal")
            .fetch_one(&self.pool)
            .await?;
        usize::try_from(count)
            .map_err(|_| StoreError::Journal(format!("invalid journal row count {count}")))
    }
}
