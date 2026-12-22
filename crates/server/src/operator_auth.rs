//! Constant-time operator bearer-token middleware with bounded failure
//! throttling and audit logging (never logging the provided or expected key).

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tracing::warn;

use crate::error::ApiError;
use crate::hardening::{OperatorFailureOutcome, client_key};
use crate::state::{AppState, now_ms};

fn bearer_token(headers: &HeaderMap) -> Result<&str, &'static str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or("missing_bearer")?;
    raw.strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .ok_or("malformed_bearer")
}

fn log_operator_failure(client: &str, reason: &str) {
    warn!(client = %client, reason = %reason, "operator authentication failed");
}

fn log_operator_failure_outcome(client: &str, reason: &str, outcome: OperatorFailureOutcome) {
    if outcome.decision.allowed {
        log_operator_failure(client, reason);
    } else if outcome.newly_throttled {
        warn!(
            client = %client,
            reason = %reason,
            retry_after_secs = outcome.decision.retry_after_secs,
            "operator authentication throttled"
        );
    } else {
        tracing::debug!(
            client = %client,
            reason = %reason,
            "operator authentication rejected while already throttled"
        );
    }
}

fn reject_operator_attempt(
    state: &AppState,
    client: &str,
    reason: &str,
    error: ApiError,
) -> Response {
    let outcome = state
        .hardening
        .record_operator_failure_outcome(client, now_ms());
    log_operator_failure_outcome(client, reason, outcome);
    if outcome.decision.allowed {
        return error.into_response();
    }
    let mut response = ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        "Too many failed operator authentication attempts; retry later",
    )
    .into_response();
    if let Ok(value) = HeaderValue::from_str(&outcome.decision.retry_after_secs.max(1).to_string())
    {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// Requires `Authorization: Bearer <OPERATOR_KEY>` compared in constant time
/// (fixed-length SHA-256 digests). Missing/malformed headers get `401
/// unauthorized`; a wrong token gets `403 forbidden`. Failed attempts are
/// throttled per client and globally with `429 rate_limited` + `Retry-After`;
/// a valid key always succeeds and resets that client's failure count.
pub async fn require_operator(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let client = client_key(
        state.hardening.config.trust_proxy_headers,
        request.headers(),
        request.extensions(),
    );
    let token = match bearer_token(request.headers()) {
        Ok(token) => token,
        Err(reason) => {
            return reject_operator_attempt(
                &state,
                &client,
                reason,
                ApiError::unauthorized("Operator bearer token is required"),
            );
        }
    };
    let expected = Sha256::digest(state.operator_key.as_bytes());
    let provided = Sha256::digest(token.as_bytes());
    if !bool::from(expected.as_slice().ct_eq(provided.as_slice())) {
        return reject_operator_attempt(
            &state,
            &client,
            "invalid_key",
            ApiError::new(StatusCode::FORBIDDEN, "forbidden", "Invalid operator key"),
        );
    }
    state.hardening.reset_operator_failures(&client);
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use crate::hardening::{LimitDecision, OperatorFailureOutcome};

    use super::{log_operator_failure, log_operator_failure_outcome};

    #[derive(Clone)]
    struct BufferWriter(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for BufferWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for BufferWriter {
        type Writer = BufferWriter;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn audit_failure_log_includes_reason_and_never_logs_tokens() {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(BufferWriter(Arc::clone(&buffer)))
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            log_operator_failure("203.0.113.7", "invalid_key");
        });
        let output = String::from_utf8(
            buffer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        )
        .expect("utf8 log");
        assert!(
            output.contains("operator authentication failed"),
            "{output}"
        );
        assert!(output.contains("invalid_key"), "{output}");
        assert!(output.contains("203.0.113.7"), "{output}");
        assert!(!output.contains("Bearer"), "{output}");
        assert!(!output.contains("OPERATOR_KEY"), "{output}");
    }

    #[test]
    fn repeated_throttled_attempts_emit_one_warn_and_debug_afterwards() {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(BufferWriter(Arc::clone(&buffer)))
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .finish();
        let allowed = OperatorFailureOutcome {
            decision: LimitDecision::allowed(),
            newly_throttled: false,
        };
        let first_denied = OperatorFailureOutcome {
            decision: LimitDecision::denied(42),
            newly_throttled: true,
        };
        let repeat_denied = OperatorFailureOutcome {
            decision: LimitDecision::denied(41),
            newly_throttled: false,
        };
        tracing::subscriber::with_default(subscriber, || {
            log_operator_failure_outcome("203.0.113.7", "invalid_key", allowed);
            log_operator_failure_outcome("203.0.113.7", "invalid_key", first_denied);
            log_operator_failure_outcome("203.0.113.7", "invalid_key", repeat_denied);
            log_operator_failure_outcome("203.0.113.7", "invalid_key", repeat_denied);
        });
        let output = String::from_utf8(
            buffer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        )
        .expect("utf8 log");
        assert_eq!(output.matches("operator authentication failed").count(), 1);
        assert_eq!(
            output.matches("operator authentication throttled").count(),
            1
        );
        assert_eq!(
            output.matches("rejected while already throttled").count(),
            2
        );
        assert_eq!(output.matches("WARN").count(), 2, "{output}");
        assert_eq!(output.matches("DEBUG").count(), 2, "{output}");
        assert!(!output.contains("Bearer"), "{output}");
    }
}
