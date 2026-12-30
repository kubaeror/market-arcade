//! PostgreSQL snapshot store and migrations.

use async_trait::async_trait;
use sqlx::PgPool;

use crate::codec::{CodecError, inspect_snapshot_header_structural};
use crate::delta::{StoredDelta, apply_delta_value, decode_delta_envelope, inspect_delta};
use crate::error::StoreError;
use crate::store::{StoredWorld, WorldStore};
use crate::writer_lock::{PgWriterLock, WriterGuard};

/// Transaction-scoped advisory lock serializing every snapshot/journal store
/// operation on this database, including operations on an empty `world_state`
/// table where row-level `FOR UPDATE` would lock nothing. Distinct from the
/// session-level API writer guard key.
pub const STORE_TX_LOCK_KEY: i64 = 0x5641_554C_5437_3331;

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

async fn lock_store_tx(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<(), StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(STORE_TX_LOCK_KEY)
        .execute(&mut **tx)
        .await?;
    Ok(())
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

async fn checkpoint_schema_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<Option<u32>, StoreError> {
    let header: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT substring(state from 1 for 52) FROM world_state WHERE id = 1")
            .fetch_optional(&mut **tx)
            .await?;
    header
        .map(|bytes| inspect_snapshot_header_structural(&bytes).map(|meta| meta.schema_version))
        .transpose()
}

/// Upserts the single row. `allow_equal` = `Some(true)` permits overwriting an
/// equal revision (checkpoint semantics), `Some(false)` requires a strictly
/// newer revision, and `None` replaces unconditionally (operator reset).
async fn upsert_state_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    revision: i64,
    saved_at_ms: i64,
    state: Vec<u8>,
    allow_equal: Option<bool>,
) -> Result<bool, StoreError> {
    let sql = match allow_equal {
        Some(true) => {
            "INSERT INTO world_state (id, revision, saved_at, state) \
             VALUES (1, $1, to_timestamp($2::DOUBLE PRECISION / 1000.0), $3) \
             ON CONFLICT (id) DO UPDATE \
             SET revision = EXCLUDED.revision, \
                 saved_at = EXCLUDED.saved_at, \
                 state = EXCLUDED.state \
             WHERE world_state.revision <= EXCLUDED.revision \
             RETURNING revision"
        }
        Some(false) => {
            "INSERT INTO world_state (id, revision, saved_at, state) \
             VALUES (1, $1, to_timestamp($2::DOUBLE PRECISION / 1000.0), $3) \
             ON CONFLICT (id) DO UPDATE \
             SET revision = EXCLUDED.revision, \
                 saved_at = EXCLUDED.saved_at, \
                 state = EXCLUDED.state \
             WHERE world_state.revision < EXCLUDED.revision \
             RETURNING revision"
        }
        None => {
            "INSERT INTO world_state (id, revision, saved_at, state) \
             VALUES (1, $1, to_timestamp($2::DOUBLE PRECISION / 1000.0), $3) \
             ON CONFLICT (id) DO UPDATE \
             SET revision = EXCLUDED.revision, \
                 saved_at = EXCLUDED.saved_at, \
                 state = EXCLUDED.state \
             RETURNING revision"
        }
    };
    let saved: Option<i64> = sqlx::query_scalar(sql)
        .bind(revision)
        .bind(saved_at_ms)
        .bind(state)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(saved.is_some())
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

    #[allow(clippy::too_many_lines)]
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        let mut tx = self.pool.begin().await?;
        lock_store_tx(&mut tx).await?;
        let row = sqlx::query_as::<_, (i64, i64, Vec<u8>)>(
            "SELECT revision, ((EXTRACT(EPOCH FROM saved_at) * 1000)::BIGINT), state \
             FROM world_state WHERE id = 1",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some((revision, saved_at_ms, state)) = row else {
            let journal_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM world_journal")
                .fetch_one(&mut *tx)
                .await?;
            tx.commit().await?;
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
        .fetch_all(&mut *tx)
        .await?;
        if journal.is_empty() {
            tx.commit().await?;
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
            if row.schema_version != stored.schema_version {
                return Err(CodecError::SchemaMismatch {
                    header: stored.schema_version,
                    payload: row.schema_version,
                }
                .into());
            }
            let delta = decode_delta_envelope(&row.state)?;
            if delta.base_revision != current_revision {
                return Err(StoreError::Journal(format!(
                    "journal chain gap: expected base revision {current_revision}, row {} has base {}",
                    delta.revision, delta.base_revision
                )));
            }
            apply_delta_value(&mut value, &delta)?;
            let row_schema = value
                .get("schema_version")
                .and_then(serde_json::Value::as_u64);
            if row_schema != Some(u64::from(stored.schema_version)) {
                return Err(CodecError::SchemaMismatch {
                    header: stored.schema_version,
                    payload: row_schema
                        .and_then(|schema| u32::try_from(schema).ok())
                        .unwrap_or(0),
                }
                .into());
            }
            current_revision = delta.revision;
            saved_at = row_saved_at;
        }
        let materialized = StoredWorld::from_raw_value(value, saved_at, stored.schema_version)?;
        if materialized.revision != current_revision {
            return Err(StoreError::Journal(format!(
                "materialized revision {} disagrees with chain revision {current_revision}",
                materialized.revision
            )));
        }
        if materialized.schema_version != stored.schema_version {
            return Err(CodecError::SchemaMismatch {
                header: stored.schema_version,
                payload: materialized.schema_version,
            }
            .into());
        }
        tx.commit().await?;
        Ok(Some(materialized))
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let attempted_revision = snapshot.revision;
        let revision = i64_revision(snapshot.revision)?;
        let mut tx = self.pool.begin().await?;
        lock_store_tx(&mut tx).await?;
        let latest = latest_revision_tx(&mut tx).await?;
        if let Some(latest) = latest
            && u64_revision(latest, "stored")? >= snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(u64_revision(latest, "stored")?),
                attempted: attempted_revision,
            });
        }
        let saved = upsert_state_tx(
            &mut tx,
            revision,
            snapshot.saved_at_ms,
            snapshot.state,
            Some(false),
        )
        .await?;
        if !saved {
            let stored: Option<i64> =
                sqlx::query_scalar("SELECT revision FROM world_state WHERE id = 1")
                    .fetch_optional(&mut *tx)
                    .await?;
            return Err(StoreError::RevisionConflict {
                stored: stored.and_then(|value| u64::try_from(value).ok()),
                attempted: attempted_revision,
            });
        }
        prune_journal_tx(&mut tx, revision).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let revision = i64_revision(snapshot.revision)?;
        let attempted_revision = snapshot.revision;
        let mut tx = self.pool.begin().await?;
        lock_store_tx(&mut tx).await?;
        let latest = latest_revision_tx(&mut tx).await?;
        if let Some(latest) = latest
            && u64_revision(latest, "stored")? > snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(u64_revision(latest, "stored")?),
                attempted: attempted_revision,
            });
        }
        let saved = upsert_state_tx(
            &mut tx,
            revision,
            snapshot.saved_at_ms,
            snapshot.state,
            Some(true),
        )
        .await?;
        if !saved {
            let stored: Option<i64> =
                sqlx::query_scalar("SELECT revision FROM world_state WHERE id = 1")
                    .fetch_optional(&mut *tx)
                    .await?;
            return Err(StoreError::RevisionConflict {
                stored: stored.and_then(|value| u64::try_from(value).ok()),
                attempted: attempted_revision,
            });
        }
        prune_journal_tx(&mut tx, revision).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let revision = i64_revision(snapshot.revision)?;
        let mut tx = self.pool.begin().await?;
        lock_store_tx(&mut tx).await?;
        let _ = upsert_state_tx(
            &mut tx,
            revision,
            snapshot.saved_at_ms,
            snapshot.state,
            None,
        )
        .await?;
        sqlx::query("DELETE FROM world_journal")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn clear(&self) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        lock_store_tx(&mut tx).await?;
        sqlx::query("DELETE FROM world_state WHERE id = 1")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM world_journal")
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
        if meta.schema_version != delta.schema_version {
            return Err(CodecError::SchemaMismatch {
                header: meta.schema_version,
                payload: delta.schema_version,
            }
            .into());
        }
        let revision = i64_revision(delta.revision)?;
        let base_revision = i64_revision(delta.base_revision)?;
        let mut tx = self.pool.begin().await?;
        lock_store_tx(&mut tx).await?;
        let Some(expected_schema) = checkpoint_schema_tx(&mut tx).await? else {
            return Err(StoreError::Journal(
                "cannot append a delta before the baseline snapshot exists".to_string(),
            ));
        };
        if delta.schema_version != expected_schema {
            return Err(CodecError::SchemaMismatch {
                header: expected_schema,
                payload: delta.schema_version,
            }
            .into());
        }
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
