use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::Value;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tower::ServiceExt;

use crate::common::{self, test_config_full};

pub(super) const PROGRESSION_URI: &str = "/api/games/progression";
pub(super) const CLAIM_URI: &str = "/api/games/progression/claim";
pub(super) const LEADERBOARDS_URI: &str = "/api/games/leaderboards";

pub(super) struct RawResponse {
    pub(super) status: StatusCode,
    pub(super) headers: HeaderMap,
    pub(super) bytes: Vec<u8>,
}

impl RawResponse {
    pub(super) fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    pub(super) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

pub(super) async fn request_raw(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> RawResponse {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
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
        .to_bytes()
        .to_vec();
    RawResponse {
        status,
        headers,
        bytes,
    }
}

pub(super) async fn full_app_with_store(
    seed: u64,
    store: Arc<MemoryWorldStore>,
) -> (Router, AppState) {
    let fresh = store.peek().await.is_none();
    let state = bootstrap_with_store(test_config_full(seed), store)
        .await
        .expect("bootstrap full app");
    if fresh {
        common::align_fresh_world_clock(&state).await;
    }
    let router = build_router(state.clone());
    (router, state)
}

pub(super) async fn world_snapshot(state: &AppState) -> Value {
    let world = state.world.lock().await;
    serde_json::to_value(&*world).expect("world snapshot")
}

fn contains_forbidden_key(value: &Value, forbidden: &[&str]) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            forbidden.contains(&key.as_str()) || contains_forbidden_key(child, forbidden)
        }),
        Value::Array(items) => items
            .iter()
            .any(|child| contains_forbidden_key(child, forbidden)),
        _ => false,
    }
}

pub(super) fn assert_no_private_or_favorite_fields(value: &Value, context: &str) {
    let forbidden = [
        "favorite",
        "favorites",
        "preferences",
        "instant_resolve",
        "auto_sell_threshold_cents",
        "balance",
        "balances",
        "wallet",
        "wallet_vault_cents",
        "vault_cents",
        "watchlist",
        "wanted",
        "email",
        "history",
    ];
    assert!(
        !contains_forbidden_key(value, &forbidden),
        "{context} must not embed private/favorite fields: {value}"
    );
    let text = value.to_string().to_ascii_lowercase();
    for needle in [
        "favorite",
        "preferences",
        "instant_resolve",
        "auto_sell_threshold",
        "balance",
        "wallet",
        "vault_cents",
        "watchlist",
    ] {
        assert!(
            !text.contains(needle),
            "{context} must not contain `{needle}`"
        );
    }
}
