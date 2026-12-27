//! PostgreSQL integration tests for mandatory single-writer enforcement and
//! guarded CLI reset. Run with:
//! `TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:55432/vault cargo test -p server --test postgres_single_writer -- --ignored --test-threads=1`

use axum::http::Method;
use common::send_json;
use persistence::{PgWorldStore, StoreError, WRITER_ADVISORY_LOCK_KEY, WorldStore, run_migrations};
use server::admin::{ResetOptions, reset_database};
use server::app::build_router;
use server::bootstrap::{BootstrapError, ServerConfig, bootstrap};

mod common;

static PG_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn test_database_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL")
}

fn server_config(url: &str, seed: u64) -> ServerConfig {
    ServerConfig {
        data_dir: common::curated_data_dir(),
        database_url: Some(url.to_string()),
        operator_key: "operator-key".to_string(),
        session_secret: "session-secret".to_string(),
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
async fn second_server_bootstrap_is_refused_until_first_shuts_down() {
    let _serial = PG_TESTS.lock().await;
    let url = test_database_url();

    let first = bootstrap(server_config(&url, 701))
        .await
        .expect("first server acquires writer lock");
    assert!(first.writer_guard.is_some());
    let app = build_router(first.clone());
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, axum::http::StatusCode::OK);
    assert_eq!(ready.json["writer_lock"], "ok");

    let err = bootstrap(server_config(&url, 702))
        .await
        .err()
        .expect("second server against the same database must fail startup");
    match &err {
        BootstrapError::Store(StoreError::WriterLockHeld { key }) => {
            assert_eq!(*key, WRITER_ADVISORY_LOCK_KEY);
        }
        other => panic!("expected Store(WriterLockHeld), got {other:?}"),
    }
    assert!(
        err.to_string()
            .contains("only one API writer may run per database")
    );

    first
        .finalize_shutdown(Vec::new())
        .await
        .expect("first server saves and releases lock");

    let restarted = bootstrap(server_config(&url, 703))
        .await
        .expect("bootstrap succeeds after writer lock released");
    restarted
        .finalize_shutdown(Vec::new())
        .await
        .expect("restarted server shuts down cleanly");
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn cli_reset_refuses_while_writer_lock_held_and_succeeds_after_release() {
    let _serial = PG_TESTS.lock().await;
    let url = test_database_url();
    let pool = persistence::db::connect(&url).await.expect("connect");
    run_migrations(&pool).await.expect("migrate");
    let store = PgWorldStore::new(pool);

    let server = bootstrap(server_config(&url, 711))
        .await
        .expect("server holds writer lock");
    let before = store.load().await.expect("load baseline");
    assert!(before.is_some(), "bootstrap persists the baseline snapshot");
    server::admin::migrate_database(&url)
        .await
        .expect("migrations still run while the API holds the writer lock");

    let options = ResetOptions {
        data_dir: common::curated_data_dir(),
        database_url: url.clone(),
        seed: Some(888),
        demo_profile: None,
        difficulty: domain::Difficulty::Standard,
    };
    let err = reset_database(&options)
        .await
        .expect_err("reset while live API holds writer lock must fail safely");
    let message = format!("{err:#}");
    assert!(
        message.contains("writer advisory lock") || message.contains("writer lock"),
        "reset refusal should explain the held writer lock: {message}"
    );
    let after_refusal = store.load().await.expect("load after refusal");
    assert_eq!(
        after_refusal.map(|snapshot| (snapshot.revision, snapshot.state)),
        before.map(|snapshot| (snapshot.revision, snapshot.state)),
        "refused reset must not change the stored snapshot"
    );

    server
        .finalize_shutdown(Vec::new())
        .await
        .expect("server releases writer lock on shutdown");
    let summary = reset_database(&options)
        .await
        .expect("reset succeeds once the writer lock is free");
    assert_eq!(summary.seed, 888);
    let stored = store
        .load()
        .await
        .expect("load reset snapshot")
        .expect("row");
    assert_eq!(stored.revision, summary.revision);
    let stored_value = stored.decoded_value().expect("decode reset snapshot");
    assert_eq!(stored_value["seed"], serde_json::json!(888));

    // A second reset immediately after the first also acquires and releases
    // the lock cleanly.
    let second = reset_database(&options)
        .await
        .expect("repeated reset still works");
    assert_eq!(second.seed, 888);
}
