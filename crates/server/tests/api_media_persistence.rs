//! Static media safety, SSE smoke and snapshot persistence/restart tests.

mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{
    OPERATOR_KEY, bearer, create_profile, get_raw, select_profile, send_json, test_app,
    test_app_with_store,
};
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn images_are_served_from_allowlist_with_types_cache_and_traversal_rejection() {
    let (app, state) = test_app(21).await;
    let image = state
        .catalog
        .base_items
        .first()
        .map(|item| item.image.clone())
        .expect("catalog has images");

    let (status, headers, bytes) = get_raw(&app, &format!("/images/{image}")).await;
    assert_eq!(status, StatusCode::OK);
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    assert!(
        content_type.starts_with("image/"),
        "unexpected content type {content_type}"
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=86400")
    );
    assert_eq!(
        headers
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
    assert!(!bytes.is_empty());

    let (status, _, body) = get_raw(&app, "/images/not-a-real-file.png").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json 404");
    assert_eq!(json["error"]["code"], "image_not_found");

    for uri in [
        "/images/%2e%2e%2fcatalog.json",
        "/images/..%2F..%2Fcatalog.json",
        "/images/..",
        "/images/subdir%2Ffile.png",
    ] {
        let (status, _, _) = get_raw(&app, uri).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "traversal should be rejected: {uri}"
        );
    }
}

#[tokio::test]
async fn sse_endpoint_sends_initial_revision_event() {
    let (app, _state) = test_app(22).await;
    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/events")
        .body(Body::empty())
        .expect("request");
    let response = app.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    assert!(
        content_type.starts_with("text/event-stream"),
        "{content_type}"
    );

    let mut body = response.into_body();
    let frame = tokio::time::timeout(Duration::from_secs(2), async { body.frame().await })
        .await
        .expect("initial SSE frame within timeout")
        .expect("frame exists")
        .expect("frame ok");
    let data = frame.into_data().expect("data frame");
    let text = String::from_utf8_lossy(&data);
    assert!(text.contains("\"type\":\"revision\""), "{text}");
    assert!(text.contains("\"revision\""), "{text}");
    assert!(text.contains("\"active_session\":null"), "{text}");
}

#[tokio::test]
async fn snapshot_persists_across_restart_and_recovers_active_session_offline() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, _state) = test_app_with_store(31, store.clone()).await;

    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let good = bearer(OPERATOR_KEY);
    let speed = send_json(
        &app,
        Method::POST,
        "/api/world/speed",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "speed": 10 })),
    )
    .await;
    assert_eq!(speed.status, StatusCode::OK);
    let code = send_json(
        &app,
        Method::POST,
        "/api/operator/codes",
        &[("Authorization", good.as_str())],
        Some(json!({
            "code": "PERSIST-ME",
            "wallet": "market",
            "amount_cents": 250,
            "max_redemptions": 1
        })),
    )
    .await;
    assert_eq!(code.status, StatusCode::CREATED);

    let status = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    let revision = status.json["revision"].as_u64().expect("revision");
    let world_time = status.json["world_time_ms"].as_i64().expect("world time");
    assert_eq!(status.json["active_profile_id"], alice);
    let stored = store.peek().await.expect("snapshot persisted");
    assert_eq!(stored.revision, revision);
    assert_eq!(stored.state["revision"], json!(revision));
    assert_eq!(stored.state["profiles"][0]["name"], "Alice");
    assert!(stored.state["codes"].get("PERSIST-ME").is_some());
    assert_eq!(stored.state["active_session"]["profile_id"], json!(alice));

    // Simulated restart with the same store (different seed is ignored).
    let (restarted_app, restarted_state) = test_app_with_store(999, store.clone()).await;
    {
        let world = restarted_state.world.lock().await;
        assert_eq!(world.seed, 31);
        assert!(world.active_session.is_none());
        assert_eq!(world.speed, 1);
        assert_eq!(world.revision, revision + 1);
        assert!(world.world_time_ms >= world_time);
        assert!(world.profiles.iter().any(|profile| profile.name == "Alice"));
        assert!(world.codes.contains_key("PERSIST-ME"));
    }
    let stored = store.peek().await.expect("recovered snapshot persisted");
    assert_eq!(stored.revision, revision + 1);
    assert_eq!(stored.state["active_session"], json!(null));

    let status = send_json(&restarted_app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["revision"], revision + 1);
    assert_eq!(status.json["active_session"], json!(null));
    assert_eq!(status.json["active_profile_id"], json!(null));
    assert_eq!(status.json["speed"], 1);
    assert!(status.json["world_time_ms"].as_i64().expect("world time") >= world_time);

    let picker = send_json(&restarted_app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 1);
    assert_eq!(picker.json["items"][0]["name"], "Alice");

    let codes = send_json(
        &restarted_app,
        Method::GET,
        "/api/operator/codes",
        &[("Authorization", good.as_str())],
        None,
    )
    .await;
    assert_eq!(codes.json["total"], 1);
    assert_eq!(codes.json["items"][0]["code"], "PERSIST-ME");

    let stale = send_json(
        &restarted_app,
        Method::GET,
        "/api/me",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(stale.json["error"]["code"], "no_active_session");
}
