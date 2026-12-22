//! Sanitized client error reporting at `POST /api/client-errors`.

use axum::extract::State;
use axum::http::StatusCode;
use tracing::warn;

use crate::dto::ClientErrorReport;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::observability::sanitize_client_error;
use crate::state::{AppState, now_ms};

/// Maximum JSON body accepted by `POST /api/client-errors` (16 KiB).
pub const CLIENT_ERROR_MAX_BODY_BYTES: usize = 16 * 1024;
/// Accepted client error reports per fixed rate-limit window (process-wide).
pub const CLIENT_ERROR_RATE_LIMIT: u32 = 10;
/// Fixed rate-limit window duration in milliseconds.
pub const CLIENT_ERROR_RATE_WINDOW_MS: i64 = 60_000;

/// `POST /api/client-errors` — best-effort client crash reporting.
///
/// The body is validated and sanitized (message required, control characters
/// stripped, message/stack truncated, path query/fragment removed and code
/// segments redacted), rate limited to [`CLIENT_ERROR_RATE_LIMIT`] reports per
/// minute per process, logged at `warn` (never stored or echoed) and answered
/// with `204 No Content`. Cookies are not required and never logged.
///
/// # Errors
///
/// Returns `400 invalid_request` for an empty message, `429 rate_limited`
/// when the fixed-window limit is exceeded, or the standard extractor errors.
pub async fn report_client_error(
    State(state): State<AppState>,
    ApiJson(report): ApiJson<ClientErrorReport>,
) -> Result<StatusCode, ApiError> {
    let sanitized = sanitize_client_error(&report)
        .map_err(|message| ApiError::bad_request("invalid_request", message))?;
    let now = now_ms();
    let observability = &state.observability;
    if !observability.allow_client_error(now, CLIENT_ERROR_RATE_LIMIT, CLIENT_ERROR_RATE_WINDOW_MS)
    {
        observability.metrics().record_client_error_rate_limited();
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Too many client error reports; retry later",
        ));
    }
    observability.metrics().record_client_error();
    warn!(
        message = %sanitized.message,
        stack = sanitized.stack.as_deref().unwrap_or(""),
        component_stack = sanitized.component_stack.as_deref().unwrap_or(""),
        path = sanitized.path.as_deref().unwrap_or(""),
        "client error reported"
    );
    Ok(StatusCode::NO_CONTENT)
}
