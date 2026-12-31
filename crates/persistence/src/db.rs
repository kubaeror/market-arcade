//! PostgreSQL connection bootstrap and liveness probing.

use std::time::Duration;

use sqlx::PgPool;

/// Builds a pooled connection to the Postgres instance at `url`.
///
/// # Errors
///
/// Returns the underlying [`sqlx::Error`] when the URL is invalid or the
/// database cannot be reached within the acquire timeout.
pub(crate) async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(5))
        .connect(url)
        .await
}

/// Probes the database with a bounded `SELECT 1`.
///
/// Returns `true` only when the round trip completes within the timeout;
/// a dead or unreachable database therefore flips `/api/health` to
/// `database: "unavailable"` rather than hanging the request.
#[must_use]
pub(crate) async fn is_healthy(pool: &PgPool) -> bool {
    let probe = async {
        sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(pool)
            .await
    };
    matches!(
        tokio::time::timeout(Duration::from_secs(2), probe).await,
        Ok(Ok(1))
    )
}
