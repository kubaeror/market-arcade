//! Custom extractors mapping rejections to the structured error envelope.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use crate::error::ApiError;

/// `Json<T>` whose rejection is an [`ApiError`] instead of plain text.
pub struct ApiJson<T>(pub T);

impl<T, S> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(map_rejection(&rejection)),
        }
    }
}

fn map_rejection(rejection: &JsonRejection) -> ApiError {
    let status = rejection.status();
    let message = rejection.body_text();
    ApiError::from_json_status(status, message)
}

/// `Query<T>` whose rejection is an [`ApiError`] instead of plain text.
pub struct ApiQuery<T>(pub T);

impl<T, S> FromRequestParts<S> for ApiQuery<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(value)) => Ok(Self(value)),
            Err(rejection) => Err(map_query_rejection(&rejection)),
        }
    }
}

fn map_query_rejection(rejection: &QueryRejection) -> ApiError {
    let status = rejection.status();
    let message = rejection.body_text();
    ApiError::from_json_status(status, message)
}

/// `Path<T>` whose rejection is an [`ApiError`] instead of plain text.
pub struct ApiPath<T>(pub T);

impl<T, S> FromRequestParts<S> for ApiPath<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(Self(value)),
            Err(rejection) => Err(map_path_rejection(&rejection)),
        }
    }
}

fn map_path_rejection(rejection: &PathRejection) -> ApiError {
    let status = rejection.status();
    let message = rejection.body_text();
    ApiError::from_json_status(status, message)
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use serde::Deserialize;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::{ApiPath, ApiQuery};

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct TestQuery {
        #[serde(default)]
        limit: Option<String>,
        #[serde(default)]
        search: Option<String>,
    }

    async fn query_handler(ApiQuery(query): ApiQuery<TestQuery>) -> axum::Json<Value> {
        axum::Json(serde_json::json!({
            "limit": query.limit,
            "search": query.search,
        }))
    }

    async fn path_handler(ApiPath(id): ApiPath<u64>) -> String {
        id.to_string()
    }

    fn test_router() -> Router {
        Router::new()
            .route("/query", get(query_handler))
            .route("/items/{id}", get(path_handler))
    }

    async fn response_json(response: axum::response::Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        serde_json::from_slice(&bytes).expect("json body")
    }

    #[tokio::test]
    async fn api_query_parses_typed_query_and_ignores_unknown_params() {
        let response = test_router()
            .oneshot(
                Request::builder()
                    .uri("/query?limit=10&search=needle&unknown=ignored")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response_json(response).await,
            serde_json::json!({"limit": "10", "search": "needle"})
        );
    }

    #[tokio::test]
    async fn api_query_rejection_uses_structured_error_envelope() {
        let response = test_router()
            .oneshot(
                Request::builder()
                    .uri("/query?limit=1&limit=2")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = response_json(response).await;
        assert_eq!(body["error"]["code"], "invalid_request");
        assert!(
            body["error"]["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
    }

    #[tokio::test]
    async fn api_path_parses_and_maps_rejections_to_structured_envelope() {
        let response = test_router()
            .oneshot(
                Request::builder()
                    .uri("/items/42")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        assert_eq!(&bytes[..], b"42");

        let response = test_router()
            .oneshot(
                Request::builder()
                    .uri("/items/not-a-number")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = response_json(response).await;
        assert_eq!(body["error"]["code"], "invalid_request");
        assert!(
            body["error"]["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
    }
}
