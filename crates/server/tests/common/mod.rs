#![allow(dead_code)]
//! Shared integration-test helpers.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap_with_store};
use server::hardening::HardeningConfig;
use server::state::AppState;
use tower::ServiceExt;

/// Test operator key.
pub const OPERATOR_KEY: &str = "test-operator-key";
/// Test cookie signing secret.
pub const SESSION_SECRET: &str = "test-session-secret";

/// Small committed curated catalog fixture for fast legacy server tests.
#[must_use]
pub fn curated_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

/// Builds a test server config pointed at the curated test fixture.
#[must_use]
pub fn test_config(seed: u64) -> ServerConfig {
    test_config_with_helpers(seed, false)
}

/// Repository `data/` directory with the full catalog, content, `PriceBook` and
/// committed games artifact.
#[must_use]
pub fn full_data_dir() -> std::path::PathBuf {
    server::bootstrap::default_data_dir()
}

/// Builds a test server config pointed at the repository `data/` directory.
#[must_use]
pub fn test_config_full(seed: u64) -> ServerConfig {
    test_config_with_dir(seed, full_data_dir())
}

/// Builds a test server config pointed at an arbitrary data directory.
#[must_use]
pub fn test_config_with_dir(seed: u64, data_dir: std::path::PathBuf) -> ServerConfig {
    ServerConfig {
        data_dir,
        ..test_config(seed)
    }
}

/// Builds a test server config with optional `/api/test/*` helper routes.
#[must_use]
pub fn test_config_with_helpers(seed: u64, test_helpers: bool) -> ServerConfig {
    ServerConfig {
        data_dir: curated_data_dir(),
        database_url: None,
        operator_key: OPERATOR_KEY.to_string(),
        session_secret: SESSION_SECRET.to_string(),
        world_seed: Some(seed),
        version: "0.1.0",
        test_helpers,
        startup_catchup_max_ticks: None,
        allow_memory_store: true,
        database_connect_attempts: Some(1),
        tick_persist_interval_ms: None,
        hardening: HardeningConfig::permissive_for_tests(),
    }
}

/// On fresh test worlds, keep the world clock at least half a tick away from
/// a boundary so wall time passing between `/api/profiles` and
/// `/api/session/select` cannot trigger an unintended synchronous catch-up
/// tick in fast tests. Restarts preserve the persisted clock for monotonic
/// recovery assertions.
pub async fn align_fresh_world_clock(state: &AppState) {
    let mut world = state.world.lock().await;
    let tick_ms = world.rules.tick_ms.max(1);
    let now = server::state::now_ms();
    let half = tick_ms / 2;
    let mut aligned = now - now.rem_euclid(tick_ms) + half;
    // Bias slightly forward so bootstrap-seeded campaigns/booms (whose start
    // timestamps are `now_ms`) remain active, while keeping the next tick
    // boundary at least half a tick away.
    if aligned < now {
        aligned = aligned.saturating_add(tick_ms);
    }
    world.world_time_ms = aligned;
    world.last_clock_real_ms = now;
}

/// Boots a router and state sharing `store`.
pub async fn test_app_with_store(seed: u64, store: Arc<MemoryWorldStore>) -> (Router, AppState) {
    let fresh = store.peek().await.is_none();
    let state = bootstrap_with_store(test_config(seed), store)
        .await
        .expect("bootstrap test app");
    if fresh {
        align_fresh_world_clock(&state).await;
    }
    let router = build_router(state.clone());
    (router, state)
}

/// Boots a router and state with a fresh in-memory store.
pub async fn test_app(seed: u64) -> (Router, AppState) {
    test_app_with_store(seed, Arc::new(MemoryWorldStore::new())).await
}

/// Boots a router and state against the repository full `data/` directory
/// (large catalog, `PriceBook` and committed games artifact).
pub async fn test_app_full(seed: u64) -> (Router, AppState) {
    let state = bootstrap_with_store(test_config_full(seed), Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap full test app");
    align_fresh_world_clock(&state).await;
    let router = build_router(state.clone());
    (router, state)
}

/// Boots a router/state with `/api/test/*` helpers enabled (tests only).
pub async fn test_app_with_helpers(seed: u64) -> (Router, AppState) {
    let state = bootstrap_with_store(
        test_config_with_helpers(seed, true),
        Arc::new(MemoryWorldStore::new()),
    )
    .await
    .expect("bootstrap helper test app");
    align_fresh_world_clock(&state).await;
    let router = build_router(state.clone());
    (router, state)
}

/// Parsed response from an API request.
pub struct TestResponse {
    /// HTTP status.
    pub status: StatusCode,
    /// Response headers.
    pub headers: HeaderMap,
    /// Parsed JSON body (`Value::Null` when not JSON / empty).
    pub json: Value,
}

/// Sends a request with an optional JSON body.
pub async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> TestResponse {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = match body {
        Some(value) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .expect("request builds"),
        None => builder.body(Body::empty()).expect("request builds"),
    };
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    TestResponse {
        status,
        headers,
        json,
    }
}

/// Sends a raw request body (for malformed JSON / size-limit tests).
pub async fn send_raw(
    app: &Router,
    method: Method,
    uri: &str,
    content_type: Option<&str>,
    body: String,
) -> TestResponse {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(value) = content_type {
        builder = builder.header(header::CONTENT_TYPE, value);
    }
    let request = builder.body(Body::from(body)).expect("request builds");
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    TestResponse {
        status,
        headers,
        json,
    }
}

/// Sends a raw GET request and returns status, headers and bytes.
pub async fn get_raw(app: &Router, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .expect("request builds");
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

/// Extracts the `vault_session=...` cookie pair from a `Set-Cookie` header.
#[must_use]
pub fn session_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::SET_COOKIE)?.to_str().ok()?;
    Some(raw.split(';').next()?.trim().to_string())
}

/// Creates a profile and returns its id.
pub async fn create_profile(app: &Router, name: &str, difficulty: &str) -> String {
    let response = send_json(
        app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({ "name": name, "difficulty": difficulty })),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "create profile failed: {:?}",
        response.json
    );
    response.json["profile"]["id"]
        .as_str()
        .expect("profile id")
        .to_string()
}

/// Selects a profile and returns `(cookie pair, response JSON)`.
pub async fn select_profile(app: &Router, profile_id: &str, replace: bool) -> (String, Value) {
    let response = send_json(
        app,
        Method::POST,
        "/api/session/select",
        &[],
        Some(json!({ "profile_id": profile_id, "replace": replace })),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "select failed: {:?}",
        response.json
    );
    let cookie = session_cookie(&response.headers).expect("session cookie header");
    (cookie, response.json)
}

/// Builds a Bearer authorization header value.
#[must_use]
pub fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}
