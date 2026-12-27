//! Static media safety, SSE smoke and snapshot persistence/restart tests.

mod common;

use std::fs::{self, FileTimes};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use common::{
    OPERATOR_KEY, bearer, create_profile, get_raw, select_profile, send_json, test_app,
    test_app_with_store, test_config,
};
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::json;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use tower::ServiceExt;

const CACHE_CONTROL: &str = "public, max-age=86400, stale-while-revalidate=604800";

/// Temporary data directory copying catalog/content and holding mutable images.
struct TempDataDir {
    path: PathBuf,
}

impl TempDataDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "vault730-media-test-{}-{}-{nonce}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let repo = common::curated_data_dir();
        fs::create_dir_all(path.join("images")).expect("create temp images dir");
        fs::copy(repo.join("catalog.json"), path.join("catalog.json")).expect("copy catalog");
        let content_dest = path.join("content");
        fs::create_dir_all(&content_dest).expect("create temp content dir");
        for entry in fs::read_dir(repo.join("content")).expect("read repo content dir") {
            let entry = entry.expect("content entry");
            if entry.path().is_file() {
                fs::copy(entry.path(), content_dest.join(entry.file_name()))
                    .expect("copy content file");
            }
        }
        Self { path }
    }
}

impl Drop for TempDataDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

async fn temp_app(data: &TempDataDir) -> Router {
    let mut config = test_config(25);
    config.data_dir = data.path.clone();
    let store = Arc::new(MemoryWorldStore::new());
    let state = bootstrap_with_store(config, store)
        .await
        .expect("bootstrap temp data app");
    build_router(state)
}

/// Sends a request with optional extra headers and returns status, headers, bytes.
async fn request_raw(
    app: &Router,
    method: Method,
    uri: &str,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in extra_headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(Body::empty()).expect("request builds");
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

fn header_str(headers: &HeaderMap, name: header::HeaderName) -> &str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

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
    assert_eq!(header_str(&headers, header::CACHE_CONTROL), CACHE_CONTROL);
    assert_eq!(
        header_str(&headers, header::X_CONTENT_TYPE_OPTIONS),
        "nosniff"
    );
    let etag = header_str(&headers, header::ETAG);
    assert!(
        etag.starts_with('"') && etag.ends_with('"') && etag.len() > 2,
        "expected strong ETag, got {etag:?}"
    );
    assert_eq!(
        header_str(&headers, header::CONTENT_LENGTH),
        bytes.len().to_string()
    );
    assert!(headers.get(header::LAST_MODIFIED).is_none());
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
async fn images_support_etag_conditional_304_head_and_weak_or_list_forms() {
    let (app, state) = test_app(23).await;
    let image = state
        .catalog
        .base_items
        .first()
        .map(|item| item.image.clone())
        .expect("catalog has images");
    let uri = format!("/images/{image}");
    let (status, headers, bytes) = get_raw(&app, &uri).await;
    assert_eq!(status, StatusCode::OK);
    let etag = header_str(&headers, header::ETAG).to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"'));
    let content_length = bytes.len().to_string();
    assert_eq!(header_str(&headers, header::CONTENT_LENGTH), content_length);
    assert_eq!(header_str(&headers, header::CACHE_CONTROL), CACHE_CONTROL);
    assert!(headers.get(header::LAST_MODIFIED).is_none());

    // HEAD returns GET metadata and an empty body.
    let (status, head_headers, head_body) = request_raw(&app, Method::HEAD, &uri, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(head_body.is_empty());
    assert_eq!(
        header_str(&head_headers, header::CONTENT_LENGTH),
        content_length
    );
    assert_eq!(
        header_str(&head_headers, header::CONTENT_TYPE),
        header_str(&headers, header::CONTENT_TYPE)
    );
    assert_eq!(header_str(&head_headers, header::ETAG), etag);
    assert_eq!(
        header_str(&head_headers, header::CACHE_CONTROL),
        CACHE_CONTROL
    );
    assert_eq!(
        header_str(&head_headers, header::X_CONTENT_TYPE_OPTIONS),
        "nosniff"
    );

    // Strong, weak, list and wildcard conditional forms all return 304.
    let weak = format!("W/{etag}");
    let list = format!("\"other\", {etag}");
    let ows_list = format!(" \t\"other\" \t, \tW/{etag} \t");
    let malformed_then_match = format!("garbage, {etag}");
    for value in [
        etag.clone(),
        weak,
        list,
        ows_list,
        malformed_then_match,
        "*".to_string(),
    ] {
        let (status, cond_headers, body) = request_raw(
            &app,
            Method::GET,
            &uri,
            &[("If-None-Match", value.as_str())],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_MODIFIED, "value {value}");
        assert!(body.is_empty(), "304 must not carry a body");
        assert_eq!(header_str(&cond_headers, header::ETAG), etag);
        assert_eq!(
            header_str(&cond_headers, header::CACHE_CONTROL),
            CACHE_CONTROL
        );
        assert_eq!(
            header_str(&cond_headers, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
    }
    let (status, cond_headers, body) = request_raw(
        &app,
        Method::HEAD,
        &uri,
        &[("If-None-Match", etag.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());
    assert_eq!(header_str(&cond_headers, header::ETAG), etag);
    assert_eq!(
        header_str(&cond_headers, header::CACHE_CONTROL),
        CACHE_CONTROL
    );
    assert_eq!(
        header_str(&cond_headers, header::X_CONTENT_TYPE_OPTIONS),
        "nosniff"
    );

    // Non-matching validators and ignored If-Modified-Since fall back to 200.
    for (name, value) in [
        ("If-None-Match", "\"other\""),
        ("If-None-Match", "W/\"other\""),
        ("If-None-Match", ""),
        ("If-Modified-Since", "Wed, 21 Oct 2099 07:28:00 GMT"),
    ] {
        let (status, resp_headers, body) =
            request_raw(&app, Method::GET, &uri, &[(name, value)]).await;
        assert_eq!(status, StatusCode::OK, "{name}: {value}");
        assert_eq!(body, bytes);
        assert_eq!(header_str(&resp_headers, header::ETAG), etag);
    }
}

#[tokio::test]
async fn images_accept_uppercase_and_duplicate_if_none_match_headers() {
    let (app, state) = test_app(25).await;
    let image = state
        .catalog
        .base_items
        .first()
        .map(|item| item.image.clone())
        .expect("catalog has images");
    let uri = format!("/images/{image}");
    let (status, headers, _) = get_raw(&app, &uri).await;
    assert_eq!(status, StatusCode::OK);
    let etag = header_str(&headers, header::ETAG).to_string();

    // Header names are case-insensitive and all duplicate fields are checked.
    let (status, cond_headers, body) =
        request_raw(&app, Method::GET, &uri, &[("IF-NONE-MATCH", etag.as_str())]).await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());
    assert_eq!(header_str(&cond_headers, header::ETAG), etag);
    assert_eq!(
        header_str(&cond_headers, header::X_CONTENT_TYPE_OPTIONS),
        "nosniff"
    );

    let (status, cond_headers, body) = request_raw(
        &app,
        Method::GET,
        &uri,
        &[
            ("If-None-Match", "\"other\""),
            ("If-None-Match", etag.as_str()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());
    assert_eq!(header_str(&cond_headers, header::ETAG), etag);
    assert_eq!(
        header_str(&cond_headers, header::X_CONTENT_TYPE_OPTIONS),
        "nosniff"
    );
}

#[tokio::test]
async fn image_etag_changes_when_file_changes_and_missing_allowlisted_is_404() {
    let temp = TempDataDir::new();
    let image_path = temp.path.join("images").join("placeholder-item.svg");
    fs::write(&image_path, b"first image").expect("write initial image");
    let app = temp_app(&temp).await;
    let uri = "/images/placeholder-item.svg";

    let (status, headers, bytes) = get_raw(&app, uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"first image");
    assert_eq!(header_str(&headers, header::CONTENT_TYPE), "image/svg+xml");
    let first_etag = header_str(&headers, header::ETAG).to_string();
    let (status, _, _) = request_raw(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", first_etag.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);

    // Same-length rewrite with a forced distinct mtime must invalidate ETag.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&image_path)
        .expect("open image for same-length rewrite");
    file.write_all(b"other image").expect("same-length rewrite");
    file.set_times(
        FileTimes::new()
            .set_modified(SystemTime::now() + Duration::from_secs(60))
            .set_accessed(SystemTime::now()),
    )
    .expect("force distinct mtime");
    drop(file);
    let (status, headers, bytes) = get_raw(&app, uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"other image");
    assert_eq!(
        header_str(&headers, header::CONTENT_LENGTH),
        "other image".len().to_string()
    );
    let same_len_etag = header_str(&headers, header::ETAG).to_string();
    assert_ne!(same_len_etag, first_etag);
    let (status, _, body) = request_raw(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", first_etag.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"other image");
    let (status, _, _) = request_raw(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", same_len_etag.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);

    fs::write(&image_path, b"second longer image").expect("replace image");
    let (status, headers, bytes) = get_raw(&app, uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"second longer image");
    assert_eq!(
        header_str(&headers, header::CONTENT_LENGTH),
        "second longer image".len().to_string()
    );
    let second_etag = header_str(&headers, header::ETAG).to_string();
    assert_ne!(second_etag, same_len_etag);

    let (status, _, body) = request_raw(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", same_len_etag.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"second longer image");
    let (status, _, _) = request_raw(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", second_etag.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);

    fs::remove_file(&image_path).expect("remove image");
    let (status, _, body) = get_raw(&app, uri).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json 404");
    assert_eq!(json["error"]["code"], "image_not_found");
}

#[tokio::test]
async fn zero_length_and_multichunk_media_bodies_are_capped_to_declared_length() {
    let temp = TempDataDir::new();
    let image_path = temp.path.join("images").join("placeholder-item.svg");
    let app = temp_app(&temp).await;
    let uri = "/images/placeholder-item.svg";

    fs::write(&image_path, b"").expect("write empty image");
    let (status, headers, body) = get_raw(&app, uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header_str(&headers, header::CONTENT_LENGTH), "0");
    assert!(body.is_empty());
    let empty_etag = header_str(&headers, header::ETAG).to_string();
    assert!(empty_etag.starts_with("\"0-"));
    let (status, _, body) = request_raw(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", empty_etag.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());

    // 80 KiB forces at least three 32 KiB-max stream chunks.
    let payload: Vec<u8> = (0..80_000_usize)
        .map(|index| u8::try_from(index % 251).expect("payload byte"))
        .collect();
    fs::write(&image_path, &payload).expect("write large image");
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .expect("request builds");
    let response = app.clone().oneshot(request).await.expect("router responds");
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers().clone();
    assert_eq!(
        header_str(&headers, header::CONTENT_LENGTH),
        payload.len().to_string()
    );
    let large_etag = header_str(&headers, header::ETAG).to_string();
    assert!(large_etag.starts_with(&format!("\"{:x}-", payload.len())));

    // Grow the file in place after headers were computed but before body poll:
    // the stream must stop at the declared length.
    {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(&image_path)
            .expect("open image for append");
        file.write_all(b"in-place growth past declared content length")
            .expect("append growth");
    }
    let mut body = response.into_body();
    let mut bytes = Vec::new();
    let mut frames = 0_usize;
    while let Some(frame) = body.frame().await {
        let frame = frame.expect("body frame");
        let Ok(data) = frame.into_data() else {
            continue;
        };
        frames += 1;
        bytes.extend_from_slice(&data);
    }
    assert!(
        frames >= 3,
        "expected multi-chunk stream, got {frames} frames"
    );
    assert_eq!(bytes.len(), payload.len());
    assert_eq!(bytes, payload);

    // The grown file still reports exactly its declared-body bytes via the
    // new metadata on the next request.
    let (status, headers, bytes) = get_raw(&app, uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        bytes.len(),
        payload.len() + b"in-place growth past declared content length".len()
    );
    assert_ne!(header_str(&headers, header::ETAG), large_etag);
}

#[tokio::test]
async fn concurrent_image_requests_return_consistent_bytes_and_etags() {
    let (app, state) = test_app(24).await;
    let image = state
        .catalog
        .base_items
        .first()
        .map(|item| item.image.clone())
        .expect("catalog has images");
    let uri = format!("/images/{image}");
    let expected = tokio::fs::read(state.data_dir.join("images").join(&image))
        .await
        .expect("read image fixture");

    let mut handles = Vec::new();
    for _ in 0..16 {
        let app = app.clone();
        let uri = uri.clone();
        let expected = expected.clone();
        handles.push(tokio::spawn(async move {
            let (status, headers, bytes) = get_raw(&app, &uri).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(bytes, expected);
            header_str(&headers, header::ETAG).to_string()
        }));
    }
    let mut expected_etag: Option<String> = None;
    for handle in handles {
        let etag = handle.await.expect("task join");
        assert!(!etag.is_empty());
        if let Some(first) = &expected_etag {
            assert_eq!(first, &etag, "ETag must be stable across requests");
        } else {
            expected_etag = Some(etag);
        }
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
    let stored_value = stored.decoded_value().expect("decode persisted snapshot");
    assert_eq!(stored_value["revision"], json!(revision));
    assert_eq!(stored_value["profiles"][0]["name"], "Alice");
    assert!(stored_value["codes"].get("PERSIST-ME").is_some());
    assert_eq!(stored_value["active_session"]["profile_id"], json!(alice));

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
    let stored_value = stored.decoded_value().expect("decode recovered snapshot");
    assert_eq!(stored_value["active_session"], json!(null));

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
