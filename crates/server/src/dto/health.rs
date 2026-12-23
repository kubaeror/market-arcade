//! Health DTOs.

use serde::Serialize;

/// Database reachability as reported by [`HealthResponse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseStatus {
    /// The last liveness probe succeeded.
    Ok,
    /// No database is configured, or the last probe failed.
    Unavailable,
}

/// Response body for `GET /api/health`.
#[derive(Debug, Serialize)]
pub struct HealthResponse {
    /// Always `"ok"` while the API process serves requests.
    pub status: &'static str,
    /// The running server crate version.
    pub version: &'static str,
    /// Whether PostgreSQL answered the last probe.
    pub database: DatabaseStatus,
    /// Loaded catalog semantic version.
    pub catalog_version: String,
    /// Loaded content semantic version.
    pub content_version: String,
    /// Loaded catalog entity counts.
    pub catalog_counts: domain::catalog::CatalogCounts,
    /// Loaded content entity counts.
    pub content_counts: domain::content::ContentCounts,
}

/// Database status reported by `GET /api/ready` (distinguishes an
/// unconfigured memory-store deployment from a configured-but-down database).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadyDatabaseStatus {
    /// The configured PostgreSQL database answered the probe.
    Ok,
    /// No database is configured (explicit in-memory dev/test mode).
    NotConfigured,
    /// A database is configured but the probe failed.
    Unavailable,
}

/// Last snapshot persistence outcome reported by `GET /api/ready`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PersistenceStatus {
    /// No failed save is pending.
    Ok,
    /// The most recent snapshot save failed.
    Failed,
}

/// Exclusive PostgreSQL writer-lock state reported by `GET /api/ready`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WriterLockStatus {
    /// This process holds the advisory writer lock and its connection is healthy.
    Ok,
    /// The lock connection was lost or this process no longer owns the lock.
    Lost,
    /// The active store has no cross-process lock (in-memory dev/test mode).
    NotApplicable,
}

/// Response body for `GET /api/ready`.
#[derive(Debug, Serialize)]
pub struct ReadyResponse {
    /// `"ready"` (HTTP 200) or `"not_ready"` (HTTP 503).
    pub status: &'static str,
    /// Whether the API can serve durable reads/writes right now.
    pub ready: bool,
    /// The running server crate version.
    pub version: &'static str,
    /// Active persistence backend: `"postgres"` or `"memory"`.
    pub store: &'static str,
    /// Whether PostgreSQL answered the readiness probe.
    pub database: ReadyDatabaseStatus,
    /// Whether the last snapshot save succeeded.
    pub persistence: PersistenceStatus,
    /// Whether this process still holds the exclusive PostgreSQL writer lock
    /// (`not_applicable` for the in-memory store).
    pub writer_lock: WriterLockStatus,
    /// Machine-readable failure reasons, omitted when ready.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{DatabaseStatus, HealthResponse};

    #[test]
    fn health_dto_serializes_exact_contract() {
        let response = HealthResponse {
            status: "ok",
            version: "0.1.0",
            database: DatabaseStatus::Ok,
            catalog_version: "1.0.0".to_string(),
            content_version: "1.0.0".to_string(),
            catalog_counts: domain::catalog::CatalogCounts {
                categories: 17,
                rarities: 19,
                collections: 110,
                base_items: 17_985,
                skus: 38_346,
                containers: 482,
            },
            content_counts: domain::content::ContentCounts::default(),
        };
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["version"], "0.1.0");
        assert_eq!(json["database"], "ok");
        assert_eq!(json["catalog_version"], "1.0.0");
        assert_eq!(json["content_version"], "1.0.0");
        assert_eq!(json["catalog_counts"]["base_items"], 17_985);
        let unavailable = HealthResponse {
            status: "ok",
            version: "0.1.0",
            database: DatabaseStatus::Unavailable,
            catalog_version: "1.0.0".to_string(),
            content_version: "1.0.0".to_string(),
            catalog_counts: domain::catalog::CatalogCounts {
                categories: 0,
                rarities: 0,
                collections: 0,
                base_items: 0,
                skus: 0,
                containers: 0,
            },
            content_counts: domain::content::ContentCounts::default(),
        };
        assert_eq!(
            serde_json::to_value(&unavailable).unwrap()["database"],
            "unavailable"
        );
    }

    #[test]
    fn ready_dto_serializes_status_and_reasons() {
        let ready = super::ReadyResponse {
            status: "ready",
            ready: true,
            version: "0.1.0",
            store: "postgres",
            database: super::ReadyDatabaseStatus::Ok,
            persistence: super::PersistenceStatus::Ok,
            writer_lock: super::WriterLockStatus::Ok,
            reason: None,
        };
        let json = serde_json::to_value(&ready).unwrap();
        assert_eq!(json["status"], "ready");
        assert_eq!(json["ready"], true);
        assert_eq!(json["store"], "postgres");
        assert_eq!(json["database"], "ok");
        assert_eq!(json["persistence"], "ok");
        assert_eq!(json["writer_lock"], "ok");
        assert!(json.get("reason").is_none());

        let not_ready = super::ReadyResponse {
            status: "not_ready",
            ready: false,
            version: "0.1.0",
            store: "postgres",
            database: super::ReadyDatabaseStatus::Unavailable,
            persistence: super::PersistenceStatus::Failed,
            writer_lock: super::WriterLockStatus::Lost,
            reason: Some("database_unavailable,persistence_failed,writer_lock_lost".to_string()),
        };
        let json = serde_json::to_value(&not_ready).unwrap();
        assert_eq!(json["status"], "not_ready");
        assert_eq!(json["ready"], false);
        assert_eq!(json["database"], "unavailable");
        assert_eq!(json["persistence"], "failed");
        assert_eq!(json["writer_lock"], "lost");
        assert_eq!(
            json["reason"],
            "database_unavailable,persistence_failed,writer_lock_lost"
        );
    }
}
