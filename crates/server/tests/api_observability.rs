//! Observability endpoint/log regression tests: request IDs, access-log
//! redaction, bounded metrics and sanitized client error reporting.

mod common;

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::{create_profile, send_json, send_raw, test_app, test_config};
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::trace::is_valid_request_id;

/// Serializes this binary's tests: `tracing` uses a process-wide callsite
/// interest cache while each test installs its own thread-scoped subscriber.
static TRACING_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl LogBuffer {
    fn text(&self) -> String {
        let bytes = self.0.lock().expect("log buffer").clone();
        String::from_utf8(bytes).expect("logs are utf8")
    }
}

struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("log buffer").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogWriter(Arc::clone(&self.0))
    }
}

fn response_header<'a>(response: &'a common::TestResponse, name: &str) -> &'a str {
    response
        .headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

#[tokio::test]
async fn request_id_is_generated_accepted_and_invalid_values_are_replaced() {
    let _serial = TRACING_TEST_LOCK.lock().await;
    let (app, _state) = test_app(100).await;
    let first = send_json(&app, Method::GET, "/api/health", &[], None).await;
    assert_eq!(first.status, StatusCode::OK);
    let generated = response_header(&first, "x-request-id");
    assert!(is_valid_request_id(generated), "generated id {generated:?}");

    let accepted = send_json(
        &app,
        Method::GET,
        "/api/health",
        &[("x-request-id", "client-req_123.abc")],
        None,
    )
    .await;
    assert_eq!(accepted.status, StatusCode::OK);
    assert_eq!(
        response_header(&accepted, "x-request-id"),
        "client-req_123.abc"
    );

    for invalid in [
        "bad id".to_string(),
        "bad/id".to_string(),
        "bad$id".to_string(),
        "a".repeat(65),
    ] {
        let response = send_json(
            &app,
            Method::GET,
            "/api/health",
            &[("x-request-id", invalid.as_str())],
            None,
        )
        .await;
        assert_eq!(response.status, StatusCode::OK);
        let returned = response_header(&response, "x-request-id");
        assert!(is_valid_request_id(returned));
        assert_ne!(returned, invalid);
    }
}

#[tokio::test]
async fn access_log_has_request_id_fields_and_never_logs_secrets() {
    let _serial = TRACING_TEST_LOCK.lock().await;
    let (app, _state) = test_app(101).await;
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_target(false)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    tracing::callsite::rebuild_interest_cache();

    let health = send_json(
        &app,
        Method::GET,
        "/api/health?token=QUERY_SECRET&code=VOUCHER_SECRET",
        &[
            ("x-request-id", "trace-req-42"),
            ("cookie", "vault_session=SESSION_COOKIE_SECRET"),
            ("authorization", "Bearer OPERATOR_SECRET"),
        ],
        None,
    )
    .await;
    assert_eq!(health.status, StatusCode::OK);
    let revoke = send_json(
        &app,
        Method::POST,
        "/api/operator/codes/VOUCHER_PATH_SECRET/revoke",
        &[
            ("x-request-id", "trace-req-43"),
            ("authorization", "Bearer OPERATOR_SECRET"),
        ],
        None,
    )
    .await;
    assert_eq!(revoke.status, StatusCode::FORBIDDEN);
    let unmatched = send_json(
        &app,
        Method::GET,
        "/api/codes/VOUCHER_UNMATCHED_SECRET?token=QUERY_SECRET_2",
        &[("x-request-id", "trace-req-44")],
        None,
    )
    .await;
    assert_eq!(unmatched.status, StatusCode::NOT_FOUND);

    drop(guard);
    let logs = buffer.text();
    assert!(logs.contains("request_id=trace-req-42"), "logs: {logs}");
    assert!(logs.contains("path=/api/health"), "logs: {logs}");
    assert!(logs.contains("method=GET"), "logs: {logs}");
    assert!(logs.contains("status=200"), "logs: {logs}");
    assert!(logs.contains("latency_ms="), "logs: {logs}");
    assert!(
        logs.contains("/api/operator/codes/{code}/revoke")
            || logs.contains("/api/operator/codes/<redacted>/revoke"),
        "logs: {logs}"
    );
    assert!(logs.contains("/api/codes/<redacted>"), "logs: {logs}");
    for secret in [
        "QUERY_SECRET",
        "VOUCHER_SECRET",
        "SESSION_COOKIE_SECRET",
        "OPERATOR_SECRET",
        "VOUCHER_PATH_SECRET",
        "VOUCHER_UNMATCHED_SECRET",
        "QUERY_SECRET_2",
    ] {
        assert!(!logs.contains(secret), "log leaked {secret}: {logs}");
    }
}

#[tokio::test]
async fn json_log_format_emits_structured_records_with_request_id() {
    let _serial = TRACING_TEST_LOCK.lock().await;
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_target(false)
        .with_current_span(true)
        .with_span_list(false)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    tracing::callsite::rebuild_interest_cache();
    {
        let span = tracing::info_span!(
            "request",
            request_id = %"req-json-1",
            method = %"GET",
            path = %"/api/health"
        );
        let _entered = span.enter();
        tracing::info!(
            request_id = %"req-json-1",
            method = %"GET",
            path = %"/api/health",
            status = 200_u16,
            latency_ms = 3_u64,
            "http request"
        );
    }
    drop(guard);
    let raw = buffer.text();
    let value: Value = serde_json::from_str(raw.trim()).expect("valid json log line");
    assert_eq!(value["fields"]["request_id"], "req-json-1");
    assert_eq!(value["fields"]["status"], 200);
    assert_eq!(value["fields"]["message"], "http request");
    assert!(value["level"].as_str().is_some());
    assert!(value["timestamp"].as_str().is_some());
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn metrics_is_public_bounded_and_counts_requests_world_and_sse() {
    let _serial = TRACING_TEST_LOCK.lock().await;
    let (app, state) = test_app(102).await;
    let profile_id = create_profile(&app, "Private Metrics Name", "standard").await;

    let first = send_json(&app, Method::GET, "/api/metrics", &[], None).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(response_header(&first, "content-type"), "application/json");
    let body = serde_json::to_string(&first.json).expect("body string");
    assert_eq!(first.json["status"], "ok");
    assert_eq!(first.json["version"], "0.1.0");
    assert!(
        first.json["started_at_ms"]
            .as_i64()
            .is_some_and(|value| value > 0)
    );
    assert!(first.json["uptime_ms"].as_u64().is_some());
    assert_eq!(first.json["world"]["active_profiles"], 1);
    assert_eq!(first.json["world"]["active_session"], false);
    assert_eq!(first.json["world"]["speed"], 1);
    assert_eq!(first.json["world"]["catching_up"], false);
    assert!(
        first.json["world"]["revision"]
            .as_u64()
            .is_some_and(|value| value >= 2)
    );
    assert!(first.json["world"]["world_time_ms"].as_i64().is_some());
    assert!(first.json["world"]["ticks_processed"].as_u64().is_some());
    for key in ["active_booms", "active_campaigns", "active_promos", "bots"] {
        assert!(
            first.json["world"][key].as_u64().is_some(),
            "missing world.{key}"
        );
    }
    assert_eq!(first.json["persistence"]["store"], "memory");
    assert!(
        first.json["persistence"]["last_saved_revision"]
            .as_u64()
            .is_some_and(|value| value >= 2)
    );
    assert!(
        first.json["persistence"]["save_success_total"]
            .as_u64()
            .is_some_and(|value| value >= 1)
    );
    assert_eq!(first.json["persistence"]["save_failure_total"], 0);
    assert!(
        first.json["persistence"]["last_save_duration_ms"]
            .as_u64()
            .is_some()
    );
    assert!(
        first.json["persistence"]["last_save_success_ms"]
            .as_i64()
            .is_some()
    );
    assert!(first.json["persistence"]["last_save_failure_ms"].is_null());
    assert!(
        first.json["persistence"]["world_lock_wait_ms_last"]
            .as_u64()
            .is_some()
    );
    assert!(
        first.json["persistence"]["world_lock_wait_ms_max"]
            .as_u64()
            .is_some()
    );
    assert!(
        first.json["http"]["requests_total"]
            .as_u64()
            .is_some_and(|value| value >= 2)
    );
    assert_eq!(first.json["http"]["responses_4xx_total"], 0);
    assert_eq!(first.json["http"]["responses_5xx_total"], 0);
    assert!(
        first.json["http"]["in_flight"]
            .as_u64()
            .is_some_and(|value| value >= 1)
    );
    assert!(first.json["http"]["latency_ms_sum"].as_u64().is_some());
    assert!(first.json["http"]["latency_ms_max"].as_u64().is_some());
    assert_eq!(first.json["sse"]["subscribers"], 0);
    assert_eq!(first.json["sse"]["connections_total"], 0);
    assert_eq!(first.json["sse"]["resyncs_total"], 0);
    assert_eq!(first.json["sse"]["replayed_events_total"], 0);
    assert_eq!(first.json["read_model_builds"], 0);
    let events_before = first.json["sse"]["events_broadcast_total"]
        .as_u64()
        .expect("events broadcast counter");
    assert_eq!(first.json["client_errors"]["accepted_total"], 0);
    assert_eq!(first.json["client_errors"]["rate_limited_total"], 0);
    assert!(!body.contains("Private Metrics Name"));
    assert!(!body.contains(&profile_id));
    assert!(!body.contains("test-operator-key"));
    assert!(!body.contains("test-session-secret"));

    let missing = send_json(&app, Method::GET, "/api/does-not-exist", &[], None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let (_receiver, _) = state.event_hub.subscribe_live();
    state.broadcast(json!({ "type": "test_event" }));

    let second = send_json(&app, Method::GET, "/api/metrics", &[], None).await;
    assert_eq!(second.status, StatusCode::OK);
    assert!(
        second.json["http"]["requests_total"]
            .as_u64()
            .is_some_and(|value| value >= 4)
    );
    assert!(
        second.json["http"]["responses_4xx_total"]
            .as_u64()
            .is_some_and(|value| value >= 1)
    );
    assert_eq!(second.json["sse"]["subscribers"], 1);
    assert_eq!(
        second.json["sse"]["events_broadcast_total"].as_u64(),
        Some(events_before + 1)
    );
}

struct ToggleFailStore {
    inner: MemoryWorldStore,
    fail: Arc<AtomicBool>,
}

#[async_trait]
impl WorldStore for ToggleFailStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot("injected failure".into()));
        }
        self.inner.save(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }
}

#[tokio::test]
async fn metrics_records_persistence_failures() {
    let _serial = TRACING_TEST_LOCK.lock().await;
    let fail = Arc::new(AtomicBool::new(false));
    let store: Arc<dyn WorldStore> = Arc::new(ToggleFailStore {
        inner: MemoryWorldStore::new(),
        fail: Arc::clone(&fail),
    });
    let state = bootstrap_with_store(test_config(105), store)
        .await
        .expect("bootstrap");
    let app = build_router(state.clone());
    let before = send_json(&app, Method::GET, "/api/metrics", &[], None).await;
    assert_eq!(before.json["persistence"]["save_failure_total"], 0);

    fail.store(true, Ordering::SeqCst);
    let failed = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({ "name": "Fail Save", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");

    let after = send_json(&app, Method::GET, "/api/metrics", &[], None).await;
    assert!(
        after.json["persistence"]["save_failure_total"]
            .as_u64()
            .is_some_and(|value| value >= 1)
    );
    assert!(
        after.json["persistence"]["last_save_failure_ms"]
            .as_i64()
            .is_some()
    );
    assert!(
        after.json["persistence"]["last_save_duration_ms"]
            .as_u64()
            .is_some()
    );
    assert_eq!(after.json["persistence"]["save_success_total"], 0);
}

#[tokio::test]
async fn client_errors_validate_sanitize_and_never_log_secrets() {
    let _serial = TRACING_TEST_LOCK.lock().await;
    let (app, _state) = test_app(103).await;
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_target(false)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    tracing::callsite::rebuild_interest_cache();

    let long_message = format!("boom {}MESSAGE_TAIL_SECRET", "m".repeat(600));
    let long_stack = format!("stack {}STACK_TAIL_SECRET", "s".repeat(2100));
    let response = send_json(
        &app,
        Method::POST,
        "/api/client-errors",
        &[("cookie", "vault_session=COOKIE_SECRET")],
        Some(json!({
            "message": long_message,
            "stack": long_stack,
            "component_stack": "at Component",
            "path": "/market?token=QUERY_TOKEN_SECRET#frag",
        })),
    )
    .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);

    let empty = send_json(
        &app,
        Method::POST,
        "/api/client-errors",
        &[],
        Some(json!({ "message": "   " })),
    )
    .await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty.json["error"]["code"], "invalid_request");

    let missing = send_json(
        &app,
        Method::POST,
        "/api/client-errors",
        &[],
        Some(json!({ "stack": "no message" })),
    )
    .await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing.json["error"]["code"], "invalid_request");

    let wrong_type = send_raw(
        &app,
        Method::POST,
        "/api/client-errors",
        Some("text/plain"),
        "boom".to_string(),
    )
    .await;
    assert_eq!(wrong_type.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(wrong_type.json["error"]["code"], "unsupported_media_type");

    let oversized_body = format!("{{\"message\":\"{}\"}}", "a".repeat(17 * 1024));
    let oversized = send_raw(
        &app,
        Method::POST,
        "/api/client-errors",
        Some("application/json"),
        oversized_body,
    )
    .await;
    assert_eq!(oversized.status, StatusCode::PAYLOAD_TOO_LARGE);

    drop(guard);
    let logs = buffer.text();
    assert!(logs.contains("client error reported"), "logs: {logs}");
    assert!(
        logs.contains("path=\"/market\"") || logs.contains("path=/market"),
        "logs: {logs}"
    );
    for secret in [
        "COOKIE_SECRET",
        "QUERY_TOKEN_SECRET",
        "MESSAGE_TAIL_SECRET",
        "STACK_TAIL_SECRET",
        "test-operator-key",
    ] {
        assert!(!logs.contains(secret), "log leaked {secret}: {logs}");
    }
}

#[tokio::test]
async fn client_errors_are_rate_limited_per_process() {
    let _serial = TRACING_TEST_LOCK.lock().await;
    let (app, _state) = test_app(104).await;
    for index in 0..10 {
        let response = send_json(
            &app,
            Method::POST,
            "/api/client-errors",
            &[],
            Some(json!({ "message": format!("client error {index}") })),
        )
        .await;
        assert_eq!(response.status, StatusCode::NO_CONTENT);
    }
    let limited = send_json(
        &app,
        Method::POST,
        "/api/client-errors",
        &[],
        Some(json!({ "message": "one too many" })),
    )
    .await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.json["error"]["code"], "rate_limited");

    let metrics = send_json(&app, Method::GET, "/api/metrics", &[], None).await;
    assert_eq!(metrics.json["client_errors"]["accepted_total"], 10);
    assert_eq!(metrics.json["client_errors"]["rate_limited_total"], 1);
}
