//! Optional PostgreSQL bootstrap/restart integration test.
//!
//! Requires a reachable PostgreSQL database and must run against a dedicated
//! database sequentially with `persistence/tests/postgres_store.rs` (both clear
//! `world_state`):
//! `TEST_DATABASE_URL=postgres://vault:vault@localhost:5432/vault cargo test -p server --test postgres_bootstrap -- --ignored`

mod common;

use axum::http::{Method, StatusCode};
use common::{create_profile, send_json};
use persistence::Database;
use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap};
use server::runtime::DatabaseHealth;

fn postgres_config(url: &str, seed: u64) -> ServerConfig {
    ServerConfig {
        data_dir: common::curated_data_dir(),
        database_url: Some(url.to_owned()),
        operator_key: "test-operator-key".to_owned(),
        session_secret: "test-session-secret".to_owned(),
        world_seed: Some(seed),
        version: "0.1.0",
        test_helpers: false,
        startup_catchup_max_ticks: None,
        allow_memory_store: false,
        database_connect_attempts: Some(1),
        tick_persist_interval_ms: None,
        hardening: server::hardening::HardeningConfig::default(),
    }
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn postgres_bootstrap_persists_world_and_restarts() {
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL");
    let database = Database::connect(&url).await.expect("connect");
    database.run_migrations().await.expect("migrate");

    let store = database.open_store();
    store.clear().await.expect("clear prior world");

    let first_state = bootstrap(postgres_config(&url, 730))
        .await
        .expect("bootstrap with PostgreSQL");
    assert!(
        first_state.database_configured(),
        "bootstrap must keep the PostgreSQL handle when reachable"
    );
    assert_eq!(first_state.database_health().await, DatabaseHealth::Ok);

    let initial = store.load().await.expect("load").expect("persisted row");
    assert_eq!(initial.revision, 1);
    let initial_value = initial.decoded_value().expect("decode persisted snapshot");
    assert_eq!(initial_value["schema_version"], 2);

    let first_app = build_router(first_state.clone());
    let health = send_json(&first_app, Method::GET, "/api/health", &[], None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["status"], "ok");
    assert_eq!(health.json["database"], "ok");

    let profile_id = create_profile(&first_app, "Postgres Persist", "standard").await;
    let first_revision = { first_state.world.lock().await.revision };
    assert_eq!(first_revision, 2);
    let persisted = store.load().await.expect("load").expect("persisted row");
    assert_eq!(persisted.revision, first_revision);
    let persisted_value = persisted
        .decoded_value()
        .expect("decode persisted snapshot");
    assert_eq!(persisted_value["revision"], first_revision);

    drop(first_app);
    drop(first_state);

    let second_state = bootstrap(postgres_config(&url, 999))
        .await
        .expect("restart bootstrap with PostgreSQL");
    assert!(
        second_state.database_configured(),
        "restart must keep PostgreSQL handle"
    );
    let second_app = build_router(second_state.clone());
    let profiles = send_json(&second_app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(profiles.status, StatusCode::OK);
    let items = profiles.json["items"].as_array().expect("profile items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], profile_id.as_str());

    let after_restart = store.load().await.expect("load").expect("persisted row");
    assert_eq!(after_restart.revision, first_revision);

    let second_profile_id = create_profile(&second_app, "After Restart", "standard").await;
    assert_ne!(second_profile_id, profile_id);
    let final_row = store.load().await.expect("load").expect("persisted row");
    assert_eq!(final_row.revision, first_revision + 1);
    store.clear().await.expect("cleanup");
}
