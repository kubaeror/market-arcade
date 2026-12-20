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
        };
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["version"], "0.1.0");
        assert_eq!(json["database"], "ok");
        let unavailable = HealthResponse {
            status: "ok",
            version: "0.1.0",
            database: DatabaseStatus::Unavailable,
        };
        assert_eq!(
            serde_json::to_value(&unavailable).unwrap()["database"],
            "unavailable"
        );
    }
}
