//! Opaque PostgreSQL database handle used by higher layers.
//!
//! Wraps a connection pool without exposing `sqlx`/`PgPool` types in its public
//! API, so server code depends on this handle and the [`crate::WorldStore`]
//! trait instead of raw connection objects.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;

use crate::db;
use crate::error::StoreError;
use crate::postgres::{PgWorldStore, run_migrations as run_postgres_migrations};
use crate::store::WorldStore;
use crate::writer_lock::PgWriterLock;

const CONNECT_MAX_CONNECTIONS: u32 = 5;
const CONNECT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

const INVALID_URL_MESSAGE: &str = "must be a valid postgres:// or postgresql:// URL";
const UNSUPPORTED_QUERY_PARAMETER_MESSAGE: &str = "contains an unsupported query parameter";

/// Error returned when a configured database URL fails validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseUrlError {
    /// Human-readable reason (never includes the URL or any secret value).
    pub message: String,
}

impl fmt::Display for DatabaseUrlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for DatabaseUrlError {}

impl DatabaseUrlError {
    fn invalid_url() -> Self {
        Self {
            message: INVALID_URL_MESSAGE.to_string(),
        }
    }

    fn unsupported_query_parameter() -> Self {
        Self {
            message: UNSUPPORTED_QUERY_PARAMETER_MESSAGE.to_string(),
        }
    }
}

/// Opaque handle to a PostgreSQL database pool.
pub struct Database {
    pool: PgPool,
}

impl fmt::Debug for Database {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Database").finish_non_exhaustive()
    }
}

impl Database {
    /// Connects a pooled database handle to the Postgres instance at `url`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] when the URL is invalid or the
    /// database cannot be reached within the acquire timeout.
    pub async fn connect(url: &str) -> Result<Self, StoreError> {
        let pool = db::connect(url).await?;
        Ok(Self { pool })
    }

    /// Builds a lazy pooled handle for the Postgres instance at `url`.
    ///
    /// No connection is attempted until the first query; useful for tests or
    /// configured-but-unreachable health probes.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] when the URL cannot be parsed.
    pub fn connect_lazy(url: &str) -> Result<Self, StoreError> {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(CONNECT_MAX_CONNECTIONS)
            .acquire_timeout(CONNECT_ACQUIRE_TIMEOUT)
            .connect_lazy(url)?;
        Ok(Self { pool })
    }

    /// Validates and normalizes a raw `DATABASE_URL` value.
    ///
    /// Rejects query-string keys that `SQLx`'s URL parser would only log and
    /// ignore (potentially logging values such as mistyped credentials). Keeps
    /// the allowlist in sync with `sqlx-postgres`
    /// `PgConnectOptions::parse_from_url`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseUrlError`] with a message that never includes the URL
    /// or any secret value.
    pub fn validate_url(raw: Option<&str>) -> Result<Option<String>, DatabaseUrlError> {
        let Some(value) = raw
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
        else {
            return Ok(None);
        };
        let rest = value
            .strip_prefix("postgres://")
            .or_else(|| value.strip_prefix("postgresql://"))
            .ok_or_else(DatabaseUrlError::invalid_url)?;
        if rest.trim().is_empty() {
            return Err(DatabaseUrlError::invalid_url());
        }
        validate_query_keys(&value)?;
        if value.parse::<sqlx::postgres::PgConnectOptions>().is_err() {
            return Err(DatabaseUrlError::invalid_url());
        }
        Ok(Some(value))
    }

    /// Runs the embedded migrations against this database.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Migration`] when a migration fails.
    pub async fn run_migrations(&self) -> Result<(), StoreError> {
        run_postgres_migrations(&self.pool).await
    }

    /// Bounded 2 s `SELECT 1` liveness probe.
    pub async fn is_healthy(&self) -> bool {
        db::is_healthy(&self.pool).await
    }

    /// Opens the PostgreSQL world snapshot store as an opaque trait object.
    ///
    /// Run [`Self::run_migrations`] before first use.
    #[must_use]
    pub fn open_store(&self) -> Arc<dyn WorldStore> {
        Arc::new(PgWorldStore::new(self.pool.clone()))
    }

    /// Acquires the fixed application writer lock on a dedicated pooled
    /// connection.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::WriterLockHeld`] when another session already
    /// holds the application lock, or a database/lock-lost error when the
    /// connection or lock query fails.
    pub async fn acquire_writer_lock(&self) -> Result<PgWriterLock, StoreError> {
        PgWriterLock::acquire(&self.pool).await
    }
}

fn validate_query_keys(value: &str) -> Result<(), DatabaseUrlError> {
    let Some((_, after_question)) = value.split_once('?') else {
        return Ok(());
    };
    let query = after_question.split('#').next().unwrap_or("");
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let key = pair.split_once('=').map_or(pair, |(key, _)| key).trim();
        let allowed = matches!(
            key,
            "sslmode"
                | "ssl-mode"
                | "sslrootcert"
                | "ssl-root-cert"
                | "ssl-ca"
                | "sslcert"
                | "ssl-cert"
                | "sslkey"
                | "ssl-key"
                | "statement-cache-capacity"
                | "host"
                | "hostaddr"
                | "port"
                | "dbname"
                | "user"
                | "password"
                | "application_name"
                | "options"
        ) || key
            .strip_prefix("options[")
            .and_then(|rest| rest.strip_suffix(']'))
            .is_some_and(|inner| !inner.is_empty());
        if !allowed {
            return Err(DatabaseUrlError::unsupported_query_parameter());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Database, DatabaseUrlError};

    fn invalid() -> DatabaseUrlError {
        DatabaseUrlError {
            message: "must be a valid postgres:// or postgresql:// URL".to_string(),
        }
    }

    fn unsupported() -> DatabaseUrlError {
        DatabaseUrlError {
            message: "contains an unsupported query parameter".to_string(),
        }
    }

    #[test]
    fn none_empty_and_whitespace_are_unconfigured() {
        assert_eq!(Database::validate_url(None), Ok(None));
        assert_eq!(Database::validate_url(Some("")), Ok(None));
        assert_eq!(Database::validate_url(Some("   ")), Ok(None));
        assert_eq!(Database::validate_url(Some("\t\n ")), Ok(None));
    }

    #[test]
    fn valid_postgres_and_postgresql_urls_are_trimmed_and_returned() {
        for raw in [
            "postgres://vault:vault@db:5432/vault",
            "postgresql://u:p@localhost:5432/db",
            "postgres:///vault?host=/var/run/postgresql",
            "postgres://?host=/var/run/postgresql&dbname=vault",
            "postgres://u:p@localhost/vault?sslmode=disable",
            "postgres://u:p@[::1]:5432/db",
            "postgres:///vault?options[search_path]=public",
            "postgres://u:p@localhost/vault?sslmode=require&application_name=api",
            "postgres:///vault?hostaddr=127.0.0.1&port=5433&dbname=vault",
        ] {
            assert_eq!(
                Database::validate_url(Some(raw)),
                Ok(Some(raw.to_string())),
                "{raw}"
            );
        }
        assert_eq!(
            Database::validate_url(Some("  postgres://u:p@localhost/vault  ")),
            Ok(Some("postgres://u:p@localhost/vault".to_string()))
        );
    }

    #[test]
    fn bad_prefix_and_empty_rest_are_rejected_with_exact_message() {
        for raw in [
            "not-a-url",
            "mysql://u:p@localhost/db",
            "http://localhost/db",
            "postgres:/u:p@localhost/db",
            "postgres://",
            "postgresql://",
            "postgres://   ",
            "postgresql://\t",
            "postgres://u:p@localhost:notaport/db",
            "postgres://u:p@[::1/db",
        ] {
            let err = Database::validate_url(Some(raw)).expect_err(raw);
            assert_eq!(err, invalid(), "{raw}");
            assert_eq!(
                err.message,
                "must be a valid postgres:// or postgresql:// URL"
            );
            assert_eq!(err.to_string(), err.message);
        }
    }

    #[test]
    fn unsupported_query_keys_are_rejected_without_echoing_values() {
        let leaked = "super-secret-mistyped-param";
        for raw in [
            format!("postgres:///vault?pass={leaked}"),
            format!("postgres:///vault?unknown_key={leaked}"),
            format!("postgres:///vault?options[]={leaked}"),
        ] {
            let err = Database::validate_url(Some(&raw)).expect_err(&raw);
            assert_eq!(err, unsupported(), "{raw}");
            assert_eq!(err.message, "contains an unsupported query parameter");
            assert_eq!(err.to_string(), err.message);
            assert!(!err.to_string().contains(leaked));
        }
    }

    #[test]
    fn options_query_key_requires_non_empty_bracketed_name() {
        assert!(
            Database::validate_url(Some("postgres:///vault?options[search_path]=public")).is_ok()
        );
        assert_eq!(
            Database::validate_url(Some("postgres:///vault?options[]=public")),
            Err(unsupported())
        );
    }
}
