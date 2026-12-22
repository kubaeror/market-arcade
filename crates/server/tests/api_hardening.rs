//! Rate-limit, timeout, SSE-cap, session-lifetime and trusted-proxy
//! regression tests for auth/abuse/config hardening.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::routing::get;
use common::{OPERATOR_KEY, bearer, create_profile, select_profile, send_json, test_config};
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::hardening::{HardeningConfig, apply_hardening_layers};
use server::session::{COOKIE_NAME, SessionClaims, decode_cookie, encode_cookie};
use server::state::{AppState, now_ms};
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
async fn request_timeout_returns_structured_504_but_exempts_sse_path() {
    async fn slow() -> Json<Value> {
        tokio::time::sleep(Duration::from_millis(120)).await;
        Json(json!({ "ok": true }))
    }
    async fn fast() -> &'static str {
        "ok"
    }
    let mut config = test_config(44);
    config.hardening.request_timeout = Some(Duration::from_millis(25));
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap");
    let app: Router = apply_hardening_layers(
        Router::<AppState>::new()
            .route("/api/slow", get(slow))
            .route("/api/fast", get(fast))
            .route("/api/events", get(slow)),
        &state,
    )
    .with_state(state);

    let slow_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/slow")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(slow_response.status(), StatusCode::GATEWAY_TIMEOUT);
    let bytes = slow_response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json: Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(json["error"]["code"], "request_timeout");

    let fast_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/fast")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(fast_response.status(), StatusCode::OK);

    let started = Instant::now();
    let sse_path = app
        .oneshot(
            Request::builder()
                .uri("/api/events")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(sse_path.status(), StatusCode::OK);
    assert!(started.elapsed() >= Duration::from_millis(100));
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
            state.hardening.config.session_max_age_secs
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
        i64::try_from(state.hardening.config.session_max_age_secs).expect("fits") * 1_000;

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
