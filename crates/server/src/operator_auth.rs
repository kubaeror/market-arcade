//! Constant-time operator bearer-token middleware.

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::ApiError;
use crate::state::AppState;

/// Requires `Authorization: Bearer <OPERATOR_KEY>` compared in constant time
/// (fixed-length SHA-256 digests). Missing/malformed headers get `401
/// unauthorized`; a wrong token gets `403 forbidden`.
///
/// # Errors
///
/// Returns `401 unauthorized` or `403 forbidden` structured API errors.
pub async fn require_operator(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let raw = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| ApiError::unauthorized("Operator bearer token is required"))?;
    let token = raw
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| ApiError::unauthorized("Operator bearer token is required"))?;
    let expected = Sha256::digest(state.operator_key.as_bytes());
    let provided = Sha256::digest(token.as_bytes());
    if !bool::from(expected.as_slice().ct_eq(provided.as_slice())) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Invalid operator key",
        ));
    }
    Ok(next.run(request).await)
}
