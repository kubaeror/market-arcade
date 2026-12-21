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
                categories: 16,
                rarities: 17,
                collections: 42,
                base_items: 550,
                skus: 4108,
                containers: 29,
            },
            content_counts: domain::content::ContentCounts::default(),
        };
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["version"], "0.1.0");
        assert_eq!(json["database"], "ok");
        assert_eq!(json["catalog_version"], "1.0.0");
        assert_eq!(json["content_version"], "1.0.0");
        assert_eq!(json["catalog_counts"]["base_items"], 550);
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
}
