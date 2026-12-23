//! Conditional GET (`ETag` / If-None-Match) tests for the revision-keyed read
//! endpoints: 304 hits, query/viewer/revision misses, parser edge cases,
//! error paths, HEAD semantics and work avoidance.

mod common;

use std::sync::atomic::Ordering;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::{OPERATOR_KEY, bearer, create_profile, select_profile, test_app};
use http_body_util::BodyExt;
use serde_json::Value;
use server::state::AppState;
use tower::ServiceExt;

struct RawResponse {
    status: StatusCode,
    headers: HeaderMap,
    bytes: Vec<u8>,
}

impl RawResponse {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    fn etag(&self) -> &str {
        self.header("etag").expect("etag header")
    }
}

async fn request(app: &Router, method: Method, uri: &str, headers: &[(&str, &str)]) -> RawResponse {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(Body::empty()).expect("request builds");
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    RawResponse {
        status,
        headers,
        bytes,
    }
}

async fn get(app: &Router, uri: &str) -> RawResponse {
    request(app, Method::GET, uri, &[]).await
}

async fn conditional(app: &Router, uri: &str, header_value: &str) -> RawResponse {
    request(app, Method::GET, uri, &[("If-None-Match", header_value)]).await
}

fn sample_skus(state: &AppState) -> (String, String) {
    let sku = state
        .catalog
        .skus
        .iter()
        .find(|sku| sku.stackable)
        .expect("stackable sku")
        .id
        .clone();
    let missing = format!("not-a-real-sku-{}", sku.len());
    (sku, missing)
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn conditional_get_304_and_headers_for_all_wired_endpoints() {
    let (app, state) = test_app(101).await;
    let (sku, missing_sku) = sample_skus(&state);
    let lookup = format!("/api/catalog/lookup?skus={sku},unknown-sku");
    let uris = [
        "/api/market/items?per_page=5&page=1&sort=price_asc".to_string(),
        format!("/api/market/items/{sku}"),
        "/api/market/movers?limit=6".to_string(),
        "/api/vault/items?per_page=5&page=1".to_string(),
        format!("/api/vault/items/{sku}"),
        lookup,
        "/api/market/facets".to_string(),
    ];
    for uri in &uris {
        let first = get(&app, uri).await;
        assert_eq!(first.status, StatusCode::OK, "{uri}");
        let etag = first.etag().to_string();
        assert!(
            etag.starts_with('"') && etag.ends_with('"') && !etag.starts_with("W/"),
            "strong etag for {uri}: {etag}"
        );
        assert_eq!(
            first.header("cache-control"),
            Some("public, no-cache, must-revalidate"),
            "{uri}"
        );
        if uri.starts_with("/api/market/movers") || uri.starts_with("/api/market/facets") {
            assert_eq!(first.header("vary"), None, "{uri}");
        } else {
            assert_eq!(first.header("vary"), Some("Cookie"), "{uri}");
        }
        // Repeated anonymous GET is byte-identical with the same ETag.
        let second = get(&app, uri).await;
        assert_eq!(second.status, StatusCode::OK);
        assert_eq!(second.etag(), etag, "{uri}");
        assert_eq!(second.bytes, first.bytes, "{uri} body parity");

        for header_value in [
            etag.clone(),
            "*".to_string(),
            format!("W/{etag}"),
            format!("\"stale\", {etag}"),
            format!("  \"stale\" ,  W/{etag}  "),
        ] {
            let cached = conditional(&app, uri, &header_value).await;
            assert_eq!(
                cached.status,
                StatusCode::NOT_MODIFIED,
                "{uri} with {header_value}"
            );
            assert!(cached.bytes.is_empty(), "{uri} 304 body must be empty");
            assert_eq!(cached.etag(), etag, "{uri} 304 etag");
            assert_eq!(
                cached.header("cache-control"),
                first.header("cache-control"),
                "{uri} 304 cache-control"
            );
            assert_eq!(
                cached.header("vary"),
                first.header("vary"),
                "{uri} 304 vary"
            );
        }

        // Duplicate If-None-Match headers are combined.
        let duplicate = request(
            &app,
            Method::GET,
            uri,
            &[
                ("If-None-Match", "\"stale\""),
                ("If-None-Match", etag.as_str()),
            ],
        )
        .await;
        assert_eq!(
            duplicate.status,
            StatusCode::NOT_MODIFIED,
            "{uri} duplicate"
        );

        // Malformed / non-matching values never 304.
        for bad in [
            "",
            "abc",
            "\"unterminated",
            "W/",
            "etag-without-quotes",
            "W/ \"bad\"",
            "\"other\"",
        ] {
            let miss = conditional(&app, uri, bad).await;
            assert_eq!(miss.status, StatusCode::OK, "{uri} bad header {bad:?}");
            assert_eq!(miss.etag(), etag);
            assert_eq!(miss.bytes, first.bytes);
        }

        // HEAD semantics: matching HEAD is 304, mismatch is 200 without body.
        let head_hit = request(&app, Method::HEAD, uri, &[("If-None-Match", etag.as_str())]).await;
        assert_eq!(head_hit.status, StatusCode::NOT_MODIFIED, "{uri} HEAD 304");
        assert!(head_hit.bytes.is_empty());
        assert_eq!(head_hit.etag(), etag);
        let head_miss = request(&app, Method::HEAD, uri, &[("If-None-Match", "\"stale\"")]).await;
        assert_eq!(head_miss.status, StatusCode::OK, "{uri} HEAD 200");
        assert!(head_miss.bytes.is_empty(), "{uri} HEAD body stripped");
        assert_eq!(head_miss.etag(), etag);
    }

    // Unknown SKU remains 404 even with `*`.
    for uri in [
        format!("/api/market/items/{missing_sku}"),
        format!("/api/vault/items/{missing_sku}"),
    ] {
        let response = conditional(&app, &uri, "*").await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(response.json()["error"]["code"], "sku_not_found");
    }
}

#[tokio::test]
async fn query_parameter_changes_miss_conditional_requests() {
    let (app, state) = test_app(102).await;
    let (sku, _) = sample_skus(&state);
    let base = "/api/market/items?per_page=5&page=1&sort=price_asc&search=banana";
    let etag = get(&app, base).await.etag().to_string();
    for variant in [
        "/api/market/items?per_page=6&page=1&sort=price_asc&search=banana",
        "/api/market/items?per_page=5&page=2&sort=price_asc&search=banana",
        "/api/market/items?per_page=5&page=1&sort=price_desc&search=banana",
        "/api/market/items?per_page=5&page=1&sort=price_asc&search=sticker",
        "/api/market/items?per_page=5&page=1&sort=price_asc&category=stickers&search=banana",
        "/api/market/items?per_page=5&page=1&sort=price_asc&search=banana&only_discounted=true",
        "/api/market/items?per_page=5&page=1&sort=price_asc&search=banana&price_min_cents=1",
        "/api/market/items?per_page=5&page=1&sort=price_asc&search=banana&sticker_type=team",
        "/api/market/items?per_page=5&page=1&sort=price_asc&search=banana&sticker_effect=gold",
        "/api/market/items?per_page=5&page=1&sort=price_asc&search=banana&tournament=iem_rio_2022",
        "/api/market/items?per_page=5&page=1&sort=price_asc&search=banana&team=00_nation",
    ] {
        let response = conditional(&app, variant, &etag).await;
        assert_eq!(response.status, StatusCode::OK, "variant {variant}");
        assert_ne!(response.etag(), etag, "variant {variant} etag");
    }

    let vault_base = "/api/vault/items?per_page=5&page=1&sort=name";
    let vault_etag = get(&app, vault_base).await.etag().to_string();
    for variant in [
        "/api/vault/items?per_page=6&page=1&sort=name",
        "/api/vault/items?per_page=5&page=2&sort=name",
        "/api/vault/items?per_page=5&page=1&sort=price_asc",
        "/api/vault/items?per_page=5&page=1&sort=name&search=banana",
        "/api/vault/items?per_page=5&page=1&sort=name&category=stickers",
        "/api/vault/items?per_page=5&page=1&sort=name&only_sale=true",
        "/api/vault/items?per_page=5&page=1&sort=name&in_stock=true",
    ] {
        let response = conditional(&app, variant, &vault_etag).await;
        assert_eq!(response.status, StatusCode::OK, "variant {variant}");
        assert_ne!(response.etag(), vault_etag, "variant {variant} etag");
    }

    let movers_etag = get(&app, "/api/market/movers?limit=6")
        .await
        .etag()
        .to_string();
    let movers_limit = conditional(&app, "/api/market/movers?limit=7", &movers_etag).await;
    assert_eq!(movers_limit.status, StatusCode::OK);
    assert_ne!(movers_limit.etag(), movers_etag);

    let lookup_uri = format!("/api/catalog/lookup?skus={sku}");
    let lookup_etag = get(&app, &lookup_uri).await.etag().to_string();
    let lookup_changed = conditional(
        &app,
        &format!("/api/catalog/lookup?skus={sku},other"),
        &lookup_etag,
    )
    .await;
    assert_eq!(lookup_changed.status, StatusCode::OK);
    assert_ne!(lookup_changed.etag(), lookup_etag);
}

#[tokio::test]
async fn viewer_profile_and_session_changes_miss_conditional_requests() {
    let (app, state) = test_app(103).await;
    let (sku, _) = sample_skus(&state);
    let uri = "/api/vault/items?per_page=5&page=1&search=sticker";
    let anon = get(&app, uri).await;
    let anon_etag = anon.etag().to_string();

    let alice = create_profile(&app, "Alice Conditional", "casual").await;
    let bob = create_profile(&app, "Bob Conditional", "hardcore").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let with_alice = request(&app, Method::GET, uri, &[("Cookie", &alice_cookie)]).await;
    assert_eq!(with_alice.status, StatusCode::OK);
    assert_ne!(with_alice.etag(), anon_etag);
    assert_eq!(
        with_alice.header("cache-control"),
        Some("private, no-cache")
    );
    assert_eq!(with_alice.header("vary"), Some("Cookie"));
    // Anonymous ETag must not 304 a viewer-specific request.
    let anon_etag_on_alice = request(
        &app,
        Method::GET,
        uri,
        &[("Cookie", &alice_cookie), ("If-None-Match", &anon_etag)],
    )
    .await;
    assert_eq!(anon_etag_on_alice.status, StatusCode::OK);
    // Viewer ETag yields 304 with private headers.
    let alice_etag = with_alice.etag().to_string();
    let alice_304 = request(
        &app,
        Method::GET,
        uri,
        &[("Cookie", &alice_cookie), ("If-None-Match", &alice_etag)],
    )
    .await;
    assert_eq!(alice_304.status, StatusCode::NOT_MODIFIED);
    assert_eq!(alice_304.header("cache-control"), Some("private, no-cache"));
    assert_eq!(alice_304.header("vary"), Some("Cookie"));
    assert!(alice_304.bytes.is_empty());

    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let with_bob = request(&app, Method::GET, uri, &[("Cookie", &bob_cookie)]).await;
    assert_eq!(with_bob.status, StatusCode::OK);
    assert_ne!(with_bob.etag(), alice_etag);
    assert_ne!(with_bob.etag(), anon_etag);

    // Detail and lookup endpoints also vary by viewer.
    for viewer_uri in [
        format!("/api/market/items/{sku}"),
        format!("/api/vault/items/{sku}"),
        format!("/api/catalog/lookup?skus={sku}"),
        "/api/market/items?per_page=5&page=1".to_string(),
    ] {
        let anon = get(&app, &viewer_uri).await;
        let viewer = request(&app, Method::GET, &viewer_uri, &[("Cookie", &bob_cookie)]).await;
        assert_eq!(viewer.status, StatusCode::OK, "{viewer_uri}");
        assert_ne!(viewer.etag(), anon.etag(), "{viewer_uri}");
        assert_eq!(viewer.header("cache-control"), Some("private, no-cache"));
        let miss = request(
            &app,
            Method::GET,
            &viewer_uri,
            &[("Cookie", &bob_cookie), ("If-None-Match", anon.etag())],
        )
        .await;
        assert_eq!(miss.status, StatusCode::OK, "{viewer_uri}");
    }

    // Leaving the session changes the world revision and invalidates ETags.
    let stale_view = request(
        &app,
        Method::GET,
        uri,
        &[("Cookie", &bob_cookie), ("If-None-Match", with_bob.etag())],
    )
    .await;
    assert_eq!(stale_view.status, StatusCode::NOT_MODIFIED);
    let request_with_body = Request::builder()
        .method(Method::POST)
        .uri("/api/session/leave")
        .header("Cookie", &bob_cookie)
        .header("Content-Type", "application/json")
        .body(Body::from("{}"))
        .expect("request");
    let leave_response = app.clone().oneshot(request_with_body).await.expect("leave");
    assert_eq!(leave_response.status(), StatusCode::OK);
    let after_leave = request(
        &app,
        Method::GET,
        uri,
        &[("Cookie", &bob_cookie), ("If-None-Match", with_bob.etag())],
    )
    .await;
    assert_eq!(after_leave.status, StatusCode::OK);
    assert_ne!(after_leave.etag(), with_bob.etag());
}

#[tokio::test]
async fn conditional_get_normalizes_equivalent_queries_and_ignores_unknown_params() {
    let (app, state) = test_app(107).await;
    let (sku, _) = sample_skus(&state);
    let categories: Vec<String> = state
        .catalog
        .categories
        .iter()
        .take(2)
        .map(|category| category.id.clone())
        .collect();
    assert!(categories.len() >= 2);
    let cat_a = &categories[0];
    let cat_b = &categories[1];
    let pairs = [
        (
            "/api/market/items?sort=Price_Asc&page=1&per_page=5".to_string(),
            "/api/market/items?sort=price_asc&page=1&per_page=5".to_string(),
        ),
        (
            "/api/market/items?page=0&per_page=5&sort=price_asc".to_string(),
            "/api/market/items?page=1&per_page=5&sort=price_asc".to_string(),
        ),
        (
            "/api/market/items?search=%20Banana%20&per_page=5".to_string(),
            "/api/market/items?search=banana&per_page=5".to_string(),
        ),
        (
            format!("/api/vault/items?categories={cat_a},{cat_b}&per_page=5"),
            format!("/api/vault/items?categories={cat_b},{cat_a},{cat_b}&per_page=5"),
        ),
        (
            format!("/api/catalog/lookup?skus={sku}"),
            format!("/api/catalog/lookup?skus=%20{sku}%20,{sku}"),
        ),
        (
            format!("/api/market/items/{sku}?unknown=1"),
            format!("/api/market/items/{sku}"),
        ),
        (
            format!("/api/vault/items/{sku}?foo=bar"),
            format!("/api/vault/items/{sku}"),
        ),
    ];
    for (first_uri, second_uri) in &pairs {
        let first = get(&app, first_uri).await;
        let second = get(&app, second_uri).await;
        assert_eq!(first.status, StatusCode::OK, "{first_uri}");
        assert_eq!(second.status, StatusCode::OK, "{second_uri}");
        assert_eq!(
            first.etag(),
            second.etag(),
            "equivalent queries must share ETag: {first_uri} vs {second_uri}"
        );
        assert_eq!(first.bytes, second.bytes, "body parity {first_uri}");
        let cached = conditional(&app, second_uri, first.etag()).await;
        assert_eq!(cached.status, StatusCode::NOT_MODIFIED, "{second_uri}");
    }
}

#[tokio::test]
async fn tampered_cookie_and_retired_profile_cannot_hit_viewer_etag() {
    let (app, _state) = test_app(108).await;
    let uri = "/api/market/items?per_page=5&page=1&sort=price_asc";
    let anon = get(&app, uri).await;
    let anon_etag = anon.etag().to_string();

    let alice = create_profile(&app, "Alice Retire ETag", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let with_alice = request(&app, Method::GET, uri, &[("Cookie", &alice_cookie)]).await;
    assert_eq!(with_alice.status, StatusCode::OK);
    assert_ne!(with_alice.etag(), anon_etag);
    assert_eq!(
        with_alice.header("cache-control"),
        Some("private, no-cache")
    );
    let alice_etag = with_alice.etag().to_string();

    // A tampered cookie is treated as anonymous at the current revision, so
    // it must not 304 the old authenticated viewer ETag.
    let anon_after_select = get(&app, uri).await;
    assert_ne!(anon_after_select.etag(), alice_etag);
    let tampered_cookie = format!("{alice_cookie}tampered");
    let with_tampered = request(&app, Method::GET, uri, &[("Cookie", &tampered_cookie)]).await;
    assert_eq!(with_tampered.status, StatusCode::OK);
    assert_eq!(with_tampered.etag(), anon_after_select.etag());
    assert_eq!(
        with_tampered.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let tampered_cond = request(
        &app,
        Method::GET,
        uri,
        &[("Cookie", &tampered_cookie), ("If-None-Match", &alice_etag)],
    )
    .await;
    assert_eq!(tampered_cond.status, StatusCode::OK);
    assert_ne!(tampered_cond.etag(), alice_etag);

    // Retiring the active profile invalidates both viewer and stale-cookie
    // representations (revision changes and viewer no longer resolves).
    let auth = bearer(OPERATOR_KEY);
    let retired = request(
        &app,
        Method::POST,
        &format!("/api/operator/profiles/{alice}/retire"),
        &[("Authorization", &auth)],
    )
    .await;
    assert_eq!(
        retired.status,
        StatusCode::OK,
        "retire response: {}",
        retired.json()
    );
    let after_retire = request(&app, Method::GET, uri, &[("Cookie", &alice_cookie)]).await;
    assert_eq!(after_retire.status, StatusCode::OK);
    assert_ne!(after_retire.etag(), alice_etag);
    assert_eq!(
        after_retire.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let old_viewer_etag = request(
        &app,
        Method::GET,
        uri,
        &[("Cookie", &alice_cookie), ("If-None-Match", &alice_etag)],
    )
    .await;
    assert_eq!(old_viewer_etag.status, StatusCode::OK);
    assert_ne!(old_viewer_etag.etag(), alice_etag);
    let old_anon_etag = request(&app, Method::GET, uri, &[("If-None-Match", &anon_etag)]).await;
    assert_eq!(old_anon_etag.status, StatusCode::OK);
    assert_ne!(old_anon_etag.etag(), anon_etag);
}

#[tokio::test]
async fn revision_tick_and_world_time_changes_miss_conditional_requests() {
    let (app, state) = test_app(104).await;
    let (sku, _) = sample_skus(&state);
    let uris = [
        "/api/market/items?per_page=5&page=1".to_string(),
        format!("/api/market/items/{sku}"),
        "/api/market/movers?limit=6".to_string(),
        "/api/vault/items?per_page=5&page=1".to_string(),
        format!("/api/vault/items/{sku}"),
        format!("/api/catalog/lookup?skus={sku}"),
    ];
    for uri in &uris {
        let before = get(&app, uri).await.etag().to_string();

        // Revision bump (mutation boundary).
        {
            let mut world = state.world.lock().await;
            world.revision = world.revision.saturating_add(1);
        }
        let after_rev = conditional(&app, uri, &before).await;
        assert_eq!(after_rev.status, StatusCode::OK, "{uri} revision miss");
        assert_ne!(after_rev.etag(), before, "{uri} revision etag");
        let rev_etag = after_rev.etag().to_string();

        // Sub-tick world_time_ms change without a revision bump still affects
        // the response body, so the ETag must change.
        {
            let mut world = state.world.lock().await;
            world.world_time_ms = world.world_time_ms.saturating_add(1);
        }
        let after_time = conditional(&app, uri, &rev_etag).await;
        assert_eq!(after_time.status, StatusCode::OK, "{uri} time miss");
        assert_ne!(after_time.etag(), rev_etag, "{uri} time etag");
        let time_etag = after_time.etag().to_string();

        // A real tick boundary bumps revision and changes derived state.
        {
            let mut world = state.world.lock().await;
            world.advance_ticks(1);
        }
        let after_tick = conditional(&app, uri, &time_etag).await;
        assert_eq!(after_tick.status, StatusCode::OK, "{uri} tick miss");
        assert_ne!(after_tick.etag(), time_etag, "{uri} tick etag");
    }
}

#[tokio::test]
async fn error_paths_never_return_304() {
    let (app, state) = test_app(105).await;
    let (_, missing_sku) = sample_skus(&state);
    let cases = [
        (
            "/api/market/items?sort=nope".to_string(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/market/items?page=not-a-number".to_string(),
            StatusCode::BAD_REQUEST,
        ),
        (
            format!("/api/market/items/{missing_sku}"),
            StatusCode::NOT_FOUND,
        ),
        (
            "/api/vault/items?sort=nope".to_string(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/vault/items?categories=not-a-category".to_string(),
            StatusCode::BAD_REQUEST,
        ),
        (
            format!("/api/vault/items/{missing_sku}"),
            StatusCode::NOT_FOUND,
        ),
        ("/api/catalog/lookup".to_string(), StatusCode::BAD_REQUEST),
        (
            "/api/catalog/lookup?skus=".to_string(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/market/movers?limit=abc".to_string(),
            StatusCode::BAD_REQUEST,
        ),
    ];
    for (uri, expected) in &cases {
        let response = conditional(&app, uri, "*").await;
        assert_eq!(response.status, *expected, "{uri}");
        assert!(
            response.json()["error"]["code"].is_string(),
            "{uri} structured error"
        );
    }
}

#[tokio::test]
async fn not_modified_avoids_expensive_read_model_work() {
    let (app, state) = test_app(106).await;
    let (sku, _) = sample_skus(&state);
    let uris = [
        "/api/market/items?per_page=24&page=1".to_string(),
        format!("/api/market/items/{sku}"),
        "/api/market/movers?limit=6".to_string(),
        "/api/vault/items?per_page=24&page=1".to_string(),
        format!("/api/vault/items/{sku}"),
        format!("/api/catalog/lookup?skus={sku}"),
    ];
    for uri in &uris {
        let before = state.read_model_builds.load(Ordering::Relaxed);
        let first = get(&app, uri).await;
        assert_eq!(first.status, StatusCode::OK, "{uri}");
        let after_200 = state.read_model_builds.load(Ordering::Relaxed);
        assert_eq!(after_200, before + 1, "{uri} 200 builds once");

        let cached = conditional(&app, uri, first.etag()).await;
        assert_eq!(cached.status, StatusCode::NOT_MODIFIED, "{uri}");
        let after_304 = state.read_model_builds.load(Ordering::Relaxed);
        assert_eq!(after_304, after_200, "{uri} 304 must avoid work");

        let miss = conditional(&app, uri, "\"stale\"").await;
        assert_eq!(miss.status, StatusCode::OK, "{uri}");
        let after_miss = state.read_model_builds.load(Ordering::Relaxed);
        assert_eq!(after_miss, after_304 + 1, "{uri} stale header builds");
    }
}
