//! Rate-limit, timeout, SSE-cap, session-lifetime and trusted-proxy
//! regression tests for auth/abuse/config hardening.

mod common;

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::{OPERATOR_KEY, bearer, create_profile, select_profile, send_json, test_config};
use http_body_util::BodyExt;
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap_with_store};
use server::hardening::HardeningConfig;
use server::session::{COOKIE_NAME, SessionClaims, decode_cookie, encode_cookie};
use server::state::{AppState, now_ms};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

async fn app_with_hardening(
    seed: u64,
    configure: impl FnOnce(&mut HardeningConfig),
) -> (Router, AppState) {
    let mut config = test_config(seed);
    configure(&mut config.hardening);
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap hardened test app");
    let app = build_router(state.clone());
    (app, state)
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn cookie_header_value(cookie_pair: &str) -> String {
    cookie_pair
        .split_once('=')
        .map_or(cookie_pair, |(_, value)| value)
        .to_string()
}

#[tokio::test]
async fn mutating_requests_are_rate_limited_per_client_with_retry_after() {
    let (app, _state) = app_with_hardening(41, |hardening| {
        hardening.trust_proxy_headers = true;
        hardening.mutation_rate_limit_per_minute = 2;
        hardening.mutation_rate_limit_window = Duration::from_secs(60);
    })
    .await;
    let headers = [("X-Forwarded-For", "203.0.113.10")];
    for _ in 0..2 {
        let response = send_json(&app, Method::POST, "/api/session/leave", &headers, None).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    }
    let limited = send_json(&app, Method::POST, "/api/session/leave", &headers, None).await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.json["error"]["code"], "rate_limited");
    let retry_after = header_text(&limited.headers, "retry-after")
        .expect("Retry-After header")
        .parse::<u64>()
        .expect("numeric Retry-After");
    assert!((1..=60).contains(&retry_after), "retry_after={retry_after}");

    // Read-only routes are unaffected.
    let health = send_json(&app, Method::GET, "/api/health", &headers, None).await;
    assert_eq!(health.status, StatusCode::OK);
    // Another client has an independent budget.
    let other_client = send_json(
        &app,
        Method::POST,
        "/api/session/leave",
        &[("X-Forwarded-For", "203.0.113.11")],
        None,
    )
    .await;
    assert_eq!(other_client.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn operator_auth_failures_are_throttled_per_client_and_reset_on_success() {
    let (app, _state) = app_with_hardening(42, |hardening| {
        hardening.trust_proxy_headers = true;
        hardening.operator_auth_max_failures = 2;
        hardening.operator_auth_global_max_failures = 100;
        hardening.operator_auth_window = Duration::from_secs(60);
    })
    .await;
    let bad_token = "wrong-operator-secret-token-value";
    let bad = bearer(bad_token);
    let client = [("X-Forwarded-For", "203.0.113.20")];
    let mut client_headers = vec![client[0], ("Authorization", bad.as_str())];
    for _ in 0..2 {
        let response = send_json(
            &app,
            Method::GET,
            "/api/operator/world",
            &client_headers,
            None,
        )
        .await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
        assert_eq!(response.json["error"]["code"], "forbidden");
        let body = response.json.to_string();
        assert!(!body.contains(bad_token));
        assert!(!body.contains(OPERATOR_KEY));
    }
    let limited = send_json(
        &app,
        Method::GET,
        "/api/operator/world",
        &client_headers,
        None,
    )
    .await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.json["error"]["code"], "rate_limited");
    assert!(header_text(&limited.headers, "retry-after").is_some());
    assert!(!limited.json.to_string().contains(bad_token));

    // A valid key is unaffected by the client's failure budget and resets it.
    let good = bearer(OPERATOR_KEY);
    client_headers[1] = ("Authorization", good.as_str());
    let ok = send_json(
        &app,
        Method::GET,
        "/api/operator/world",
        &client_headers,
        None,
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);

    client_headers[1] = ("Authorization", bad.as_str());
    for _ in 0..2 {
        let response = send_json(
            &app,
            Method::GET,
            "/api/operator/world",
            &client_headers,
            None,
        )
        .await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
    }
    let limited_again = send_json(
        &app,
        Method::GET,
        "/api/operator/world",
        &client_headers,
        None,
    )
    .await;
    assert_eq!(limited_again.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn operator_auth_global_failure_budget_throttles_new_clients_but_not_valid_key() {
    let (app, _state) = app_with_hardening(43, |hardening| {
        hardening.trust_proxy_headers = true;
        hardening.operator_auth_max_failures = 100;
        hardening.operator_auth_global_max_failures = 2;
        hardening.operator_auth_window = Duration::from_secs(60);
    })
    .await;
    let bad = bearer("wrong-key-global-budget");
    for client in ["203.0.113.30", "203.0.113.31"] {
        let response = send_json(
            &app,
            Method::GET,
            "/api/operator/world",
            &[("X-Forwarded-For", client), ("Authorization", bad.as_str())],
            None,
        )
        .await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
    }
    let throttled = send_json(
        &app,
        Method::GET,
        "/api/operator/world",
        &[
            ("X-Forwarded-For", "203.0.113.32"),
            ("Authorization", bad.as_str()),
        ],
        None,
    )
    .await;
    assert_eq!(throttled.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(throttled.json["error"]["code"], "rate_limited");
    assert!(header_text(&throttled.headers, "retry-after").is_some());

    let good = bearer(OPERATOR_KEY);
    let ok = send_json(
        &app,
        Method::GET,
        "/api/operator/world",
        &[
            ("X-Forwarded-For", "203.0.113.32"),
            ("Authorization", good.as_str()),
        ],
        None,
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);
}

#[tokio::test]
async fn request_timeout_applies_to_nested_get_and_exempts_sse() {
    let (app, state) = app_with_hardening(44, |hardening| {
        hardening.request_timeout = Some(Duration::from_millis(50));
    })
    .await;
    let guard = state.world.lock().await;

    // Real build_router/nest path: GET waits on the held world lock and is
    // cancelled by the read timeout.
    let failed = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/world/status")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(failed.status(), StatusCode::GATEWAY_TIMEOUT);
    let bytes = failed.into_body().collect().await.expect("body").to_bytes();
    let json: Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(json["error"]["code"], "request_timeout");

    // SSE is exempt even though nested middleware sees a stripped `/events`
    // path: it must wait past the timeout for the world lock instead of 504.
    let sse_app = app.clone();
    let sse_task = tokio::spawn(async move {
        sse_app
            .oneshot(
                Request::builder()
                    .uri("/api/events")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
    });
    let mut waited = Duration::ZERO;
    while state.hardening.active_sse_subscribers() == 0 {
        assert!(
            waited < Duration::from_secs(2),
            "SSE handler never acquired subscriber permit"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
        waited += Duration::from_millis(5);
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    drop(guard);
    let sse = tokio::time::timeout(Duration::from_secs(2), sse_task)
        .await
        .expect("SSE task joins")
        .expect("SSE task ok")
        .expect("SSE response");
    assert_eq!(sse.status(), StatusCode::OK);
    let content_type = header_text(sse.headers(), "content-type").unwrap_or("");
    assert!(
        content_type.starts_with("text/event-stream"),
        "{content_type}"
    );
    drop(sse);
    assert_eq!(state.hardening.active_sse_subscribers(), 0);
}

struct SlowStore {
    inner: MemoryWorldStore,
    delay: Duration,
    saves: AtomicUsize,
}

impl SlowStore {
    fn new(delay: Duration) -> Self {
        Self {
            inner: MemoryWorldStore::new(),
            delay,
            saves: AtomicUsize::new(0),
        }
    }

    async fn peek(&self) -> Option<StoredWorld> {
        self.inner.peek().await
    }
}

#[async_trait]
impl WorldStore for SlowStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        tokio::time::sleep(self.delay).await;
        self.saves.fetch_add(1, Ordering::SeqCst);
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
async fn slow_mutation_commit_is_not_cancelled_by_read_timeout() {
    let store = Arc::new(SlowStore::new(Duration::from_millis(200)));
    let mut config = test_config(48);
    config.hardening.request_timeout = Some(Duration::from_millis(30));
    let state = bootstrap_with_store(config, store.clone())
        .await
        .expect("bootstrap slow store app");
    let app = build_router(state.clone());
    let saves_before = store.saves.load(Ordering::SeqCst);
    let started = Instant::now();
    let response = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({ "name": "Slow Alice", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "mutation must not be timed out: {:?}",
        response.json
    );
    assert!(
        started.elapsed() >= Duration::from_millis(150),
        "expected slow store save delay"
    );
    assert!(
        store.saves.load(Ordering::SeqCst) > saves_before,
        "mutation must reach persistence"
    );
    assert!(!state.last_persistence_failed.load(Ordering::SeqCst));
    let stored = store.peek().await.expect("snapshot stored");
    let stored_value = stored.decoded_value().expect("decode snapshot stored");
    let world = state.world.lock().await;
    assert_eq!(stored.revision, world.revision);
    assert_eq!(
        stored_value["profiles"].as_array().map(|profiles| profiles
            .iter()
            .any(|profile| profile["name"] == "Slow Alice")),
        Some(true)
    );
    assert!(
        world
            .profiles
            .iter()
            .any(|profile| profile.name == "Slow Alice")
    );
}

#[tokio::test]
async fn sse_subscriber_cap_rejects_excess_and_releases_on_drop() {
    let (app, state) = app_with_hardening(45, |hardening| {
        hardening.sse_max_subscribers = 1;
    })
    .await;
    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("first SSE response");
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(state.hardening.active_sse_subscribers(), 1);

    let rejected = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("rejected SSE response");
    assert_eq!(rejected.status(), StatusCode::SERVICE_UNAVAILABLE);
    let bytes = rejected
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json: Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(json["error"]["code"], "sse_unavailable");

    drop(first);
    assert_eq!(state.hardening.active_sse_subscribers(), 0);
    let third = app
        .oneshot(
            Request::builder()
                .uri("/api/events")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("third SSE response");
    assert_eq!(third.status(), StatusCode::OK);
    assert_eq!(state.hardening.active_sse_subscribers(), 1);
    drop(third);
    assert_eq!(state.hardening.active_sse_subscribers(), 0);
}

#[tokio::test]
async fn book_stream_uses_sse_cap_and_releases_on_drop() {
    let (app, state) = app_with_hardening(46, |hardening| {
        hardening.sse_max_subscribers = 1;
    })
    .await;
    let sku = {
        let mut world = state.world.lock().await;
        world.rules.simulation.stream.enabled = true;
        world
            .catalog
            .skus
            .keys()
            .find(|sku| world.is_sku_tradable(sku))
            .cloned()
            .expect("tradable sku")
    };
    let uri = format!("/api/market/items/{sku}/book/stream");
    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("first book stream response");
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(state.hardening.active_sse_subscribers(), 1);

    let rejected = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("rejected book stream response");
    assert_eq!(rejected.status(), StatusCode::SERVICE_UNAVAILABLE);
    let bytes = rejected
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json: Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(json["error"]["code"], "sse_unavailable");

    drop(first);
    assert_eq!(state.hardening.active_sse_subscribers(), 0);
}

#[tokio::test]
async fn secure_cookie_flag_respects_trusted_proxy_headers_setting() {
    for trust_proxy_headers in [true, false] {
        let (app, state) = app_with_hardening(46, |hardening| {
            hardening.trust_proxy_headers = trust_proxy_headers;
        })
        .await;
        let alice = create_profile(&app, "Alice", "standard").await;
        let selected = send_json(
            &app,
            Method::POST,
            "/api/session/select",
            &[("X-Forwarded-Proto", "https")],
            Some(json!({ "profile_id": alice, "replace": false })),
        )
        .await;
        assert_eq!(selected.status, StatusCode::OK);
        let set_cookie = header_text(&selected.headers, "set-cookie").expect("Set-Cookie");
        assert!(set_cookie.contains(&format!(
            "Max-Age={}",
            state.hardening_config.session_max_age_secs
        )));
        assert_eq!(
            set_cookie.contains("; Secure"),
            trust_proxy_headers,
            "trust_proxy_headers={trust_proxy_headers}: {set_cookie}"
        );
    }
}

#[tokio::test]
async fn session_cookie_lifetime_is_enforced_and_heartbeat_refreshes_old_cookie() {
    let (app, state) = app_with_hardening(47, |_| {}).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (_cookie, _selected) = select_profile(&app, &alice, false).await;
    let (profile_id, session_id) = {
        let world = state.world.lock().await;
        let session = world.active_session.as_ref().expect("active session");
        (session.profile_id.clone(), session.id.clone())
    };
    let now = now_ms();
    let max_age_ms =
        i64::try_from(state.hardening_config.session_max_age_secs).expect("fits") * 1_000;

    // Older than half-life but still valid: heartbeat succeeds and rolls the
    // cookie forward with a fresh issued_at_ms.
    let old_claims = SessionClaims {
        profile_id: profile_id.clone(),
        session_id: session_id.clone(),
        issued_at_ms: now - (max_age_ms / 2) - 60_000,
    };
    let old_cookie = format!(
        "{COOKIE_NAME}={}",
        encode_cookie(&state.session_secret, &old_claims).expect("encode")
    );
    let refreshed = send_json(
        &app,
        Method::POST,
        "/api/session/heartbeat",
        &[("Cookie", old_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(refreshed.status, StatusCode::OK);
    assert_eq!(refreshed.json["ok"], true);
    let new_set_cookie = header_text(&refreshed.headers, "set-cookie").expect("refreshed cookie");
    let new_pair = new_set_cookie.split(';').next().expect("cookie pair");
    let new_value = cookie_header_value(new_pair);
    let decoded = decode_cookie(&state.session_secret, &new_value).expect("valid refreshed cookie");
    assert!(decoded.issued_at_ms >= now);
    assert_eq!(decoded.session_id, session_id);

    // Expired beyond configured max lifetime -> 401.
    let expired_claims = SessionClaims {
        profile_id: profile_id.clone(),
        session_id: session_id.clone(),
        issued_at_ms: now - max_age_ms - 1_000,
    };
    let expired_cookie = format!(
        "{COOKIE_NAME}={}",
        encode_cookie(&state.session_secret, &expired_claims).expect("encode")
    );
    let expired = send_json(
        &app,
        Method::POST,
        "/api/session/heartbeat",
        &[("Cookie", expired_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(expired.status, StatusCode::UNAUTHORIZED);
    assert_eq!(expired.json["error"]["code"], "unauthorized");

    // Implausibly future-issued cookie -> 401 (server clock skew guard).
    let future_claims = SessionClaims {
        profile_id,
        session_id,
        issued_at_ms: now + 5 * 60_000,
    };
    let future_cookie = format!(
        "{COOKIE_NAME}={}",
        encode_cookie(&state.session_secret, &future_claims).expect("encode")
    );
    let future = send_json(
        &app,
        Method::POST,
        "/api/session/heartbeat",
        &[("Cookie", future_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(future.status, StatusCode::UNAUTHORIZED);
}

fn raw_http_request(method: &str, path: &str, extra_headers: &[(&str, &str)]) -> Vec<u8> {
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
    for (name, value) in extra_headers {
        let _ = write!(request, "{name}: {value}\r\n");
    }
    if matches!(method, "POST" | "PUT" | "PATCH") {
        request.push_str("Content-Length: 0\r\n");
    }
    request.push_str("\r\n");
    request.into_bytes()
}

async fn start_real_server(
    config: ServerConfig,
) -> (std::net::SocketAddr, AppState, tokio::task::JoinHandle<()>) {
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap real server");
    let app = build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind listener");
    let addr = listener.local_addr().expect("local addr");
    let task = tokio::spawn(async move {
        let result =
            server::app::serve_with_connect_info(listener, app, std::future::pending::<()>()).await;
        assert!(result.is_ok(), "server failed: {result:?}");
    });
    (addr, state, task)
}

async fn connect_from(source_ip: [u8; 4], dest: std::net::SocketAddr) -> tokio::net::TcpStream {
    let socket = tokio::net::TcpSocket::new_v4().expect("tcp socket");
    socket
        .bind(std::net::SocketAddr::from((source_ip, 0)))
        .expect("bind source ip");
    socket.connect(dest).await.expect("connect real server")
}

async fn read_http_head(stream: &mut tokio::net::TcpStream) -> (u16, String) {
    let mut buf = Vec::new();
    let header_end = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let mut chunk = [0u8; 1024];
            let read = stream.read(&mut chunk).await.expect("read response");
            assert!(read > 0, "connection closed before headers");
            buf.extend_from_slice(&chunk[..read]);
            if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
                return pos + 4;
            }
        }
    })
    .await
    .expect("headers within timeout");
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .expect("status code");
    (status, head)
}

#[tokio::test]
async fn real_server_connect_info_drives_untrusted_client_keys() {
    let mut config = test_config(49);
    config.hardening.trust_proxy_headers = false;
    config.hardening.mutation_rate_limit_per_minute = 1;
    config.hardening.mutation_rate_limit_window = Duration::from_secs(60);
    let (addr, _state, task) = start_real_server(config).await;

    let headers = [("X-Forwarded-For", "203.0.113.77")];
    let mut first = connect_from([127, 0, 0, 1], addr).await;
    first
        .write_all(&raw_http_request("POST", "/api/session/leave", &headers))
        .await
        .expect("write");
    let (status, _) = read_http_head(&mut first).await;
    assert_eq!(status, 401);

    let mut second = connect_from([127, 0, 0, 1], addr).await;
    second
        .write_all(&raw_http_request("POST", "/api/session/leave", &headers))
        .await
        .expect("write");
    let (status, _) = read_http_head(&mut second).await;
    assert_eq!(
        status, 429,
        "header must be ignored when trust_proxy_headers=false"
    );

    // A distinct real peer address gets its own budget.
    let mut other_peer = connect_from([127, 0, 0, 2], addr).await;
    other_peer
        .write_all(&raw_http_request("POST", "/api/session/leave", &headers))
        .await
        .expect("write");
    let (status, _) = read_http_head(&mut other_peer).await;
    assert_eq!(status, 401);
    task.abort();
}

#[tokio::test]
async fn real_server_trusted_xff_overrides_peer_and_invalid_xff_falls_back() {
    let mut config = test_config(50);
    config.hardening.trust_proxy_headers = true;
    config.hardening.mutation_rate_limit_per_minute = 1;
    config.hardening.mutation_rate_limit_window = Duration::from_secs(60);
    let (addr, _state, task) = start_real_server(config).await;

    let mut client_a = connect_from([127, 0, 0, 1], addr).await;
    client_a
        .write_all(&raw_http_request(
            "POST",
            "/api/session/leave",
            &[("X-Forwarded-For", "203.0.113.80")],
        ))
        .await
        .expect("write");
    assert_eq!(read_http_head(&mut client_a).await.0, 401);

    // Same peer and same forwarded client -> throttled.
    let mut client_a_again = connect_from([127, 0, 0, 1], addr).await;
    client_a_again
        .write_all(&raw_http_request(
            "POST",
            "/api/session/leave",
            &[("X-Forwarded-For", "203.0.113.80")],
        ))
        .await
        .expect("write");
    assert_eq!(read_http_head(&mut client_a_again).await.0, 429);

    // Same peer but different trusted forwarded client -> separate budget.
    let mut client_b = connect_from([127, 0, 0, 1], addr).await;
    client_b
        .write_all(&raw_http_request(
            "POST",
            "/api/session/leave",
            &[("X-Forwarded-For", "203.0.113.81")],
        ))
        .await
        .expect("write");
    assert_eq!(read_http_head(&mut client_b).await.0, 401);

    // Malformed forwarded header falls back to the real peer key.
    let mut invalid_1 = connect_from([127, 0, 0, 1], addr).await;
    invalid_1
        .write_all(&raw_http_request(
            "POST",
            "/api/session/leave",
            &[("X-Forwarded-For", "not-an-ip")],
        ))
        .await
        .expect("write");
    assert_eq!(read_http_head(&mut invalid_1).await.0, 401);
    let mut invalid_2 = connect_from([127, 0, 0, 1], addr).await;
    invalid_2
        .write_all(&raw_http_request(
            "POST",
            "/api/session/leave",
            &[("X-Forwarded-For", "also-bad")],
        ))
        .await
        .expect("write");
    assert_eq!(read_http_head(&mut invalid_2).await.0, 429);
    task.abort();
}

#[tokio::test]
async fn sse_permit_releases_on_real_client_disconnect() {
    let (addr, state, task) = start_real_server(test_config(51)).await;
    let mut first = connect_from([127, 0, 0, 1], addr).await;
    first
        .write_all(&raw_http_request("GET", "/api/events", &[]))
        .await
        .expect("write");
    let (status, head) = read_http_head(&mut first).await;
    assert_eq!(status, 200, "{head}");
    assert!(head.contains("text/event-stream"), "{head}");
    assert_eq!(state.hardening.active_sse_subscribers(), 1);
    drop(first);

    let wait_deadline = Instant::now() + Duration::from_secs(3);
    while state.hardening.active_sse_subscribers() != 0 {
        assert!(
            Instant::now() < wait_deadline,
            "SSE permit did not release after client disconnect"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let mut second = connect_from([127, 0, 0, 1], addr).await;
    second
        .write_all(&raw_http_request("GET", "/api/events", &[]))
        .await
        .expect("write");
    let (status, _) = read_http_head(&mut second).await;
    assert_eq!(status, 200);
    drop(second);
    let wait_deadline = Instant::now() + Duration::from_secs(3);
    while state.hardening.active_sse_subscribers() != 0 {
        assert!(Instant::now() < wait_deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    task.abort();
}

#[tokio::test]
async fn lazy_pedigree_get_commit_is_not_cancelled_by_read_timeout() {
    const REDLINE: &str = "skin-91a429af4a60_mw_normal";
    let store = Arc::new(SlowStore::new(Duration::from_millis(200)));
    let mut config = test_config(53);
    config.hardening.request_timeout = Some(Duration::from_millis(30));
    let state = bootstrap_with_store(config, store.clone())
        .await
        .expect("bootstrap pedigree slow store app");
    let app = build_router(state.clone());
    let collector = create_profile(&app, "Pedigree Slow", "casual").await;
    let _ = select_profile(&app, &collector, false).await;
    let instance_id = {
        let mut world = state.world.lock().await;
        let instance_id = world
            .mint_instance(
                &collector,
                REDLINE,
                300_000,
                Some("mw".into()),
                Some("normal".into()),
                500,
                "test",
                None,
                None,
            )
            .expect("eligible instance");
        let market_state = world.market.ensure_state(REDLINE).expect("market state");
        market_state.fvm_cents = 6_000;
        market_state.fvm_tick_start_cents = 6_000;
        instance_id
    };
    let saves_before = store.saves.load(Ordering::SeqCst);
    let started = Instant::now();
    let response = send_json(
        &app,
        Method::GET,
        &format!("/api/items/{instance_id}/pedigree"),
        &[],
        None,
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "lazy pedigree activation must not be cancelled: {:?}",
        response.json
    );
    assert!(
        started.elapsed() >= Duration::from_millis(150),
        "expected slow store save delay"
    );
    assert!(
        store.saves.load(Ordering::SeqCst) > saves_before,
        "lazy activation must persist"
    );
    assert_eq!(response.json["eligible"], true);
    assert!(response.json["activated_at_ms"].is_number());
    let stored = store.peek().await.expect("persisted pedigree snapshot");
    let world = state.world.lock().await;
    assert_eq!(stored.revision, world.revision);
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance present");
    assert!(instance.provenance.eligible);
    assert!(instance.provenance.backfilled);
    assert!(instance.provenance.activated_at_ms.is_some());
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["inventory"]["instances"]
            [&instance_id]["provenance"]["backfilled"],
        json!(true)
    );
    drop(world);
    // Second read is a pure read (no further store save) and keeps revision.
    let saves_after = store.saves.load(Ordering::SeqCst);
    let second = send_json(
        &app,
        Method::GET,
        &format!("/api/items/{instance_id}/pedigree"),
        &[],
        None,
    )
    .await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.json["revision"], response.json["revision"]);
    assert_eq!(store.saves.load(Ordering::SeqCst), saves_after);
}

#[tokio::test]
async fn reads_have_generous_separate_rate_limit_budget() {
    let (app, _state) = app_with_hardening(52, |hardening| {
        hardening.trust_proxy_headers = true;
        hardening.read_rate_limit_per_minute = 2;
        hardening.mutation_rate_limit_per_minute = 2;
        hardening.mutation_rate_limit_window = Duration::from_secs(60);
    })
    .await;
    let headers = [("X-Forwarded-For", "203.0.113.90")];
    for _ in 0..2 {
        let response = send_json(&app, Method::GET, "/api/health", &headers, None).await;
        assert_eq!(response.status, StatusCode::OK);
    }
    let limited = send_json(&app, Method::GET, "/api/health", &headers, None).await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.json["error"]["code"], "rate_limited");
    assert!(header_text(&limited.headers, "retry-after").is_some());
    // Read exhaustion does not consume the mutation budget.
    let mutation = send_json(&app, Method::POST, "/api/session/leave", &headers, None).await;
    assert_eq!(mutation.status, StatusCode::UNAUTHORIZED);
}
