use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use domain::enums::Wallet;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::Value;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tower::ServiceExt;

use crate::common::{self, TestResponse, send_json, test_config_full};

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

pub(super) async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

pub(super) async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

pub(super) async fn set_vault_balance(state: &AppState, profile_id: &str, cents: i64) {
    state
        .commit_mutation(|world| {
            if world.profile(profile_id).is_none() {
                return Ok(());
            }
            let now = world.world_time_ms;
            let current = world
                .profile(profile_id)
                .map_or(0, |profile| profile.balances.vault_cents);
            if cents > current {
                engine::economy::fund_external_contribution(
                    world,
                    profile_id,
                    Wallet::Vault,
                    cents - current,
                    engine::economy::ExternalFundingKind::ExternalTopUp,
                    Some("test_set_vault_balance".to_string()),
                    "test fund profile",
                    now,
                )?;
            } else if cents < current {
                engine::economy::remit_to_external(
                    world,
                    profile_id,
                    Wallet::Vault,
                    current - cents,
                    "test fund profile",
                    now,
                )?;
            }
            Ok(())
        })
        .await
        .expect("fund profile");
}

pub(super) fn contains_key_recursive(value: &Value, predicate: &impl Fn(&str) -> bool) -> bool {
    match value {
        Value::Object(map) => map
            .iter()
            .any(|(key, child)| predicate(key) || contains_key_recursive(child, predicate)),
        Value::Array(items) => items
            .iter()
            .any(|child| contains_key_recursive(child, predicate)),
        _ => false,
    }
}

pub(super) fn assert_no_favorite_fields(value: &Value, context: &str) {
    let found = contains_key_recursive(value, &|key| {
        key.contains("favorite") || key == "preferences" || key == "instant_resolve"
    });
    assert!(
        !found,
        "{context} must not embed favorite/preference fields: {value}"
    );
    let text = value.to_string().to_ascii_lowercase();
    for forbidden in ["favorite", "instant_resolve", "auto_sell_threshold"] {
        assert!(
            !text.contains(forbidden),
            "{context} must not embed `{forbidden}`"
        );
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
