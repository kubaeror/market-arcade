//! Fail-closed bootstrap and liveness/readiness regression tests (P0-1).

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::{
    create_profile, send_json, test_app, test_app_with_store, test_config, test_config_with_helpers,
};
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::json;
use server::app::build_router;
use server::bootstrap::{BootstrapError, bootstrap, bootstrap_with_store};
use server::state::AppState;

#[tokio::test]
async fn bootstrap_without_database_requires_explicit_memory_opt_in() {
    let mut config = test_config(7);
    config.database_url = None;
    config.allow_memory_store = false;
    let err = bootstrap(config.clone())
        .await
        .err()
        .expect("memory store must not be implicit");
    assert!(matches!(err, BootstrapError::MemoryStoreNotAllowed));
    assert!(err.to_string().contains("ALLOW_MEMORY_STORE=1"));

    config.allow_memory_store = true;
    let state = bootstrap(config).await.expect("explicit memory opt-in");
    assert!(state.db.is_none());
}

#[tokio::test]
async fn bootstrap_with_unreachable_database_fails_closed() {
    let mut config = test_config(8);
    config.database_url = Some("postgres://vault:vault@127.0.0.1:1/vault".to_string());
    // Even an explicit memory opt-in never masks a configured but down DB.
    config.allow_memory_store = true;
    config.database_connect_attempts = Some(1);
    let err = bootstrap(config)
        .await
        .err()
        .expect("unreachable database must abort bootstrap");
    match err {
        BootstrapError::DatabaseUnavailable(message) => {
            assert!(
                !message.is_empty(),
                "database error detail should be present"
            );
        }
        other => panic!("expected DatabaseUnavailable, got {other:?}"),
    }
}

#[tokio::test]
async fn bootstrap_with_malformed_database_url_fails_closed() {
    let mut config = test_config(81);
    config.database_url = Some("not a valid postgres url".to_string());
    config.allow_memory_store = true;
    config.database_connect_attempts = Some(1);
    let err = bootstrap(config)
        .await
        .err()
        .expect("malformed DATABASE_URL must abort bootstrap");
    assert!(matches!(err, BootstrapError::DatabaseUnavailable(_)));
}

#[tokio::test]
async fn health_is_liveness_and_ready_is_readiness_in_memory_mode() {
    let (app, _state) = test_app(9).await;
    let health = send_json(&app, Method::GET, "/api/health", &[], None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["status"], "ok");
    assert_eq!(health.json["database"], "unavailable");

    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["status"], "ready");
    assert_eq!(ready.json["ready"], true);
    assert_eq!(ready.json["store"], "memory");
    assert_eq!(ready.json["database"], "not_configured");
    assert_eq!(ready.json["persistence"], "ok");
    assert!(ready.json.get("reason").is_none());
}

#[tokio::test]
async fn ready_returns_503_when_configured_database_probe_fails_but_health_stays_200() {
    let state = bootstrap_with_store(test_config(10), Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap");
    let mut state = state;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(150))
        .connect_lazy("postgres://vault:vault@127.0.0.1:1/vault")
        .expect("lazy pool");
    state.db = Some(pool);
    let app = build_router(state);

    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["status"], "not_ready");
    assert_eq!(ready.json["ready"], false);
    assert_eq!(ready.json["store"], "postgres");
    assert_eq!(ready.json["database"], "unavailable");
    assert_eq!(ready.json["persistence"], "ok");
    assert_eq!(ready.json["reason"], "database_unavailable");

    let health = send_json(&app, Method::GET, "/api/health", &[], None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["status"], "ok");
    assert_eq!(health.json["database"], "unavailable");
}

#[derive(Default)]
struct FailOnceSaveStore {
    inner: MemoryWorldStore,
    fail_next_save: AtomicBool,
}

impl FailOnceSaveStore {
    fn fail_next_save(&self) {
        self.fail_next_save.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl WorldStore for FailOnceSaveStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected readiness save failure".to_string(),
            ));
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
async fn ready_returns_503_after_persistence_failure_until_a_save_succeeds() {
    let store = Arc::new(FailOnceSaveStore::default());
    let state: AppState = bootstrap_with_store(test_config(11), store.clone())
        .await
        .expect("bootstrap");
    let app = build_router(state);

    let before = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(before.status, StatusCode::OK);
    assert_eq!(before.json["persistence"], "ok");

    store.fail_next_save();
    let failed = send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({ "name": "Failed Save", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");

    let not_ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(not_ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(not_ready.json["status"], "not_ready");
    assert_eq!(not_ready.json["persistence"], "failed");
    assert_eq!(not_ready.json["reason"], "persistence_failed");

    // Next successful mutation save clears the failure marker.
    let _ok = create_profile(&app, "Recovered Save", "standard").await;
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}

#[tokio::test]
async fn test_app_with_store_helper_remains_usable() {
    // Guard that explicit store bootstrapping used by the rest of the suite is
    // unaffected by the fail-closed default.
    let (app, _state) = test_app_with_store(12, Arc::new(MemoryWorldStore::new())).await;
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    let mut config = test_config_with_helpers(12, true);
    config.database_url = None;
    config.allow_memory_store = true;
    assert!(bootstrap(config).await.is_ok());
}
