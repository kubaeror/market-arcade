//! PostgreSQL session-level advisory writer lock.
//!
//! The API server holds one dedicated pooled connection with a fixed
//! application advisory lock for its whole lifetime. PostgreSQL advisory
//! locks are scoped to the current database (not to a schema) and session
//! locks are released when the holding session ends, so the guard must keep
//! its checked-out connection alive and close it on release or drop.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres};
use tokio::sync::Mutex;

use crate::error::StoreError;

/// Fixed application advisory-lock key shared by `serve` and `reset`.
///
/// The value is the big-endian ASCII tag `VAULT730` interpreted as a positive
/// `i64` (`0x5641_554c_5437_3330`). Using one fixed key makes every API writer
/// and maintenance reset contend for the same database-scoped lock while
/// leaving unrelated PostgreSQL advisory locks untouched.
pub const WRITER_ADVISORY_LOCK_KEY: i64 = 0x5641_554C_5437_3330;

/// Maximum time allowed for acquiring, unlocking or probing the lock
/// connection.
const LOCK_OP_TIMEOUT: Duration = Duration::from_secs(5);

/// Bounded timeout for readiness and keepalive health probes.
pub const WRITER_HEALTH_TIMEOUT: Duration = Duration::from_secs(2);

/// Query verifying that the checked-out session still owns the advisory lock
/// (the `pg_locks` bigint layout is `classid << 32 | objid` with
/// `objsubid = 1`).
const LOCK_HELD_SQL: &str = "SELECT EXISTS (\
    SELECT 1 FROM pg_locks \
    WHERE pid = pg_backend_pid() \
      AND locktype = 'advisory' \
      AND objsubid = 1 \
      AND granted \
      AND (classid::bigint << 32) + objid::bigint = $1\
)";

/// Exclusive writer guard held by the server for its whole process lifetime.
#[async_trait]
pub trait WriterGuard: Send + Sync {
    /// Last observed health of the guard; `false` once lost or released.
    fn is_healthy(&self) -> bool;

    /// Probes whether this process still owns the writer lock and updates
    /// [`Self::is_healthy`] with the result.
    async fn check_health(&self) -> Result<(), StoreError>;

    /// Releases the writer lock and closes its connection. Idempotent.
    async fn release(&self) -> Result<(), StoreError>;
}

/// PostgreSQL advisory-lock guard backed by one checked-out pooled
/// connection.
pub struct PgWriterLock {
    key: i64,
    connection: Mutex<Option<PoolConnection<Postgres>>>,
    healthy: AtomicBool,
}

impl fmt::Debug for PgWriterLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PgWriterLock")
            .field("key", &self.key)
            .field("healthy", &self.is_healthy())
            .finish_non_exhaustive()
    }
}

impl PgWriterLock {
    /// Acquires the fixed application writer lock on a dedicated connection.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::WriterLockHeld`] when another session already
    /// holds the application lock, or a database/lock-lost error when the
    /// connection or lock query fails.
    pub async fn acquire(pool: &PgPool) -> Result<Self, StoreError> {
        Self::acquire_with_key(pool, WRITER_ADVISORY_LOCK_KEY).await
    }

    /// Acquires an explicit advisory key (used by tests and maintenance
    /// helpers needing an isolated lock domain).
    ///
    /// # Errors
    ///
    /// Same as [`Self::acquire`].
    pub async fn acquire_with_key(pool: &PgPool, key: i64) -> Result<Self, StoreError> {
        let mut connection = tokio::time::timeout(LOCK_OP_TIMEOUT, pool.acquire())
            .await
            .map_err(|_| {
                StoreError::WriterLockLost(
                    "timed out checking out the PostgreSQL writer-lock connection".into(),
                )
            })??;
        let acquired = tokio::time::timeout(
            LOCK_OP_TIMEOUT,
            sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_lock($1)")
                .bind(key)
                .fetch_one(&mut *connection),
        )
        .await;
        match acquired {
            Ok(Ok(true)) => Ok(Self {
                key,
                connection: Mutex::new(Some(connection)),
                healthy: AtomicBool::new(true),
            }),
            Ok(Ok(false)) => {
                close_connection(connection);
                Err(StoreError::WriterLockHeld { key })
            }
            Ok(Err(err)) => {
                close_connection(connection);
                Err(err.into())
            }
            Err(_) => {
                close_connection(connection);
                Err(StoreError::WriterLockLost(
                    "timed out acquiring the PostgreSQL writer advisory lock".into(),
                ))
            }
        }
    }

    /// The advisory key held by this guard.
    #[must_use]
    pub const fn key(&self) -> i64 {
        self.key
    }

    /// Probes the held connection and confirms the advisory lock is still
    /// granted to this session; marks the guard unhealthy on any failure.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::WriterLockLost`] when the guard was released,
    /// the connection probe fails/times out or the session no longer owns the
    /// lock.
    pub async fn check_health(&self) -> Result<(), StoreError> {
        let mut guard = self.connection.lock().await;
        let Some(connection) = guard.as_mut() else {
            self.healthy.store(false, Ordering::SeqCst);
            return Err(StoreError::WriterLockLost(
                "writer lock is no longer held (released or connection lost)".into(),
            ));
        };
        let probe = sqlx::query_scalar::<_, bool>(LOCK_HELD_SQL)
            .bind(self.key)
            .fetch_one(&mut **connection);
        match tokio::time::timeout(WRITER_HEALTH_TIMEOUT, probe).await {
            Ok(Ok(true)) => {
                self.healthy.store(true, Ordering::SeqCst);
                Ok(())
            }
            Ok(Ok(false)) => {
                self.healthy.store(false, Ordering::SeqCst);
                Err(StoreError::WriterLockLost(
                    "PostgreSQL session no longer owns the writer advisory lock".into(),
                ))
            }
            Ok(Err(err)) => {
                self.healthy.store(false, Ordering::SeqCst);
                Err(StoreError::WriterLockLost(format!(
                    "writer-lock connection probe failed: {err}"
                )))
            }
            Err(_) => {
                self.healthy.store(false, Ordering::SeqCst);
                Err(StoreError::WriterLockLost(
                    "writer-lock connection probe timed out".into(),
                ))
            }
        }
    }

    /// Unlocks the advisory lock and closes the dedicated connection.
    ///
    /// The connection is always closed even when the unlock query fails or
    /// times out, so a returning pooled connection can never keep a stale
    /// session-level lock. Calling this more than once is a no-op.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::WriterLockLost`] when the unlock query fails,
    /// times out or reports that the lock was not held.
    pub async fn release(&self) -> Result<(), StoreError> {
        let mut guard = self.connection.lock().await;
        let Some(mut connection) = guard.take() else {
            self.healthy.store(false, Ordering::SeqCst);
            return Ok(());
        };
        let unlocked = tokio::time::timeout(
            LOCK_OP_TIMEOUT,
            sqlx::query_scalar::<_, bool>("SELECT pg_advisory_unlock($1)")
                .bind(self.key)
                .fetch_one(&mut *connection),
        )
        .await;
        close_connection(connection);
        self.healthy.store(false, Ordering::SeqCst);
        match unlocked {
            Ok(Ok(true)) => Ok(()),
            Ok(Ok(false)) => Err(StoreError::WriterLockLost(
                "writer advisory lock was not held at release".into(),
            )),
            Ok(Err(err)) => Err(StoreError::WriterLockLost(format!(
                "failed to unlock writer advisory lock: {err}"
            ))),
            Err(_) => Err(StoreError::WriterLockLost(
                "timed out unlocking writer advisory lock".into(),
            )),
        }
    }
}

fn close_connection(mut connection: PoolConnection<Postgres>) {
    connection.close_on_drop();
    drop(connection);
}

impl Drop for PgWriterLock {
    fn drop(&mut self) {
        self.healthy.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.connection.try_lock()
            && let Some(connection) = guard.take()
        {
            close_connection(connection);
        }
    }
}

#[async_trait]
impl WriterGuard for PgWriterLock {
    fn is_healthy(&self) -> bool {
        self.healthy.load(Ordering::SeqCst)
    }

    async fn check_health(&self) -> Result<(), StoreError> {
        Self::check_health(self).await
    }

    async fn release(&self) -> Result<(), StoreError> {
        Self::release(self).await
    }
}
