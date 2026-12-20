//! Router, application state and handlers.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;
use sqlx::PgPool;

use crate::dto::{DatabaseStatus, HealthResponse};
use crate::error::ApiError;

/// Shared application state, cheap to clone into every request.
#[derive(Clone)]
pub struct AppState {
    /// Optional PostgreSQL pool; `None` when `DATABASE_URL` is not set or
    /// the initial connection failed.
    pub db: Option<PgPool>,
    /// Server version reported by `/api/health`.
    pub version: &'static str,
}

/// Builds the full router for the API.
///
/// Unknown routes under `/api/*` fall through to a structured JSON 404 so the
/// frontend can rely on the error envelope everywhere.
pub fn build_router(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .fallback(api_not_found);

    Router::new().nest("/api", api).with_state(state)
}

/// `GET /api/health` — process liveness plus database reachability.
async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let database = match &state.db {
        Some(pool) if persistence::db::is_healthy(pool).await => DatabaseStatus::Ok,
        _ => DatabaseStatus::Unavailable,
    };
    Json(HealthResponse {
        status: "ok",
        version: state.version,
        database,
    })
}

/// Structured 404 for unknown routes under `/api/*`.
async fn api_not_found() -> ApiError {
    ApiError::not_found()
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::{AppState, build_router};

    fn app() -> axum::Router {
        build_router(AppState {
            db: None,
            version: "0.1.0",
        })
    }

    async fn get_json(uri: &str) -> (StatusCode, Value) {
        let response = app()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("router responds");
        let status = response.status();
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body collects")
            .to_bytes();
        (status, serde_json::from_slice(&body).expect("JSON body"))
    }

    #[tokio::test]
    async fn health_without_database_reports_unavailable() {
        let (status, json) = get_json("/api/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["status"], "ok");
        assert_eq!(json["version"], "0.1.0");
        assert_eq!(json["database"], "unavailable");
    }

    #[tokio::test]
    async fn unknown_api_route_returns_structured_json_404() {
        let (status, json) = get_json("/api/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["error"]["code"], "not_found");
        assert!(json["error"]["message"].is_string());
    }
}
