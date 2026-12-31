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
    pub(crate) async fn acquire(pool: &PgPool) -> Result<Self, StoreError> {
        Self::acquire_with_key(pool, WRITER_ADVISORY_LOCK_KEY).await
    }

    /// Acquires an explicit advisory key (used by tests and maintenance
    /// helpers needing an isolated lock domain).
    ///
    /// # Errors
    ///
    /// Same as [`Self::acquire`].
    pub(crate) async fn acquire_with_key(pool: &PgPool, key: i64) -> Result<Self, StoreError> {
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

    /// Last observed health of the guard; latches `false` permanently after
    /// loss or release.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.healthy.load(Ordering::SeqCst)
    }

    /// Probes the held connection and confirms the advisory lock is still
    /// granted to this session. A failed probe latches the guard unhealthy
    /// permanently (a loss is sticky and never silently recovers; the process
    /// must restart after confirming no other writer owns the lock).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::WriterLockLost`] when the guard was already
    /// lost/released, the probe lock wait or query times out, the connection
    /// fails or the session no longer owns the lock.
    pub async fn check_health(&self) -> Result<(), StoreError> {
        if !self.healthy.load(Ordering::SeqCst) {
            return Err(StoreError::WriterLockLost(
                "writer lock was already lost or released; restart required".into(),
            ));
        }
        let Ok(mut guard) =
            tokio::time::timeout(WRITER_HEALTH_TIMEOUT, self.connection.lock()).await
        else {
            self.healthy.store(false, Ordering::SeqCst);
            return Err(StoreError::WriterLockLost(
                "timed out waiting to probe writer-lock connection".into(),
            ));
        };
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
            Ok(Ok(true)) => Ok(()),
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
        let Ok(mut guard) = tokio::time::timeout(LOCK_OP_TIMEOUT, self.connection.lock()).await
        else {
            self.healthy.store(false, Ordering::SeqCst);
            return Err(StoreError::WriterLockLost(
                "timed out waiting to release writer advisory lock".into(),
            ));
        };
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
        // `Drop` has exclusive ownership, so taking directly from the mutex is
        // always safe and guarantees the checked-out connection is closed
        // rather than returned to the pool while it may still hold the lock.
        if let Some(connection) = self.connection.get_mut().take() {
            close_connection(connection);
        }
    }
}

#[async_trait]
impl WriterGuard for PgWriterLock {
    fn is_healthy(&self) -> bool {
        Self::is_healthy(self)
    }

    async fn check_health(&self) -> Result<(), StoreError> {
        Self::check_health(self).await
    }

    async fn release(&self) -> Result<(), StoreError> {
        Self::release(self).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::{PgWriterLock, WRITER_ADVISORY_LOCK_KEY};
    use crate::error::StoreError;

    #[tokio::test]
    async fn lost_or_released_guard_never_becomes_healthy_again() {
        let guard = PgWriterLock {
            key: WRITER_ADVISORY_LOCK_KEY,
            connection: tokio::sync::Mutex::new(None),
            healthy: AtomicBool::new(false),
        };
        assert!(!guard.is_healthy());
        for _ in 0..2 {
            assert!(matches!(
                guard.check_health().await,
                Err(StoreError::WriterLockLost(_))
            ));
            assert!(!guard.is_healthy(), "loss must be sticky");
        }
        guard
            .release()
            .await
            .expect("release is idempotent after loss");
        assert!(!guard.is_healthy());
    }
}
