//! Optional PostgreSQL snapshot-store integration test.
//!
//! Run with a reachable database URL:
//! `TEST_DATABASE_URL=postgres://vault:vault@localhost:5432/vault cargo test -p persistence -- --ignored`

use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use persistence::{
    PgWorldStore, PgWriterLock, StoreError, StoredWorld, WRITER_ADVISORY_LOCK_KEY, WorldStore,
    run_migrations,
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

/// Serializes the ignored lock tests: they exercise the same database-scoped
/// application advisory key and rely on exclusive ownership.
static LOCK_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn test_database_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL")
}

async fn test_pool() -> sqlx::PgPool {
    let url = test_database_url();
    persistence::db::connect(&url).await.expect("connect")
}

async fn acquire_with_retry(pool: &sqlx::PgPool) -> Result<PgWriterLock, StoreError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        match PgWriterLock::acquire(pool).await {
            Ok(lock) => return Ok(lock),
            Err(StoreError::WriterLockHeld { .. }) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(err) => return Err(err),
        }
    }
}

fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos())
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn postgres_roundtrip_conflict_and_clear() {
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL");
    let pool = persistence::db::connect(&url).await.expect("connect");
    run_migrations(&pool).await.expect("migrate");
    let store = PgWorldStore::new(pool);
    store.clear().await.expect("clear");
    assert!(store.load().await.expect("load").is_none());

    let first = StoredWorld::from_world_value(
        serde_json::json!({ "schema_version": 2, "revision": 2, "hello": "world" }),
        1_700_000_000_000,
    )
    .unwrap();
    store.save(first.clone()).await.expect("save first");
    let loaded = store.load().await.expect("load").expect("row");
    assert_eq!(loaded.revision, 2);
    assert_eq!(loaded.state, first.state);
    assert_eq!(
        loaded.decoded_value().expect("decode stored snapshot"),
        first.decoded_value().expect("decode first snapshot")
    );
    assert_eq!(loaded.schema_version, 2);
    assert!(loaded.uncompressed_bytes > loaded.state.len() as u64);

    let stale = StoredWorld::from_world_value(
        serde_json::json!({ "schema_version": 2, "revision": 2 }),
        1_700_000_000_000,
    )
    .unwrap();
    assert!(matches!(
        store.save(stale).await,
        Err(persistence::StoreError::RevisionConflict { .. })
    ));

    let newer = StoredWorld::from_world_value(
        serde_json::json!({ "schema_version": 2, "revision": 3 }),
        1_700_000_000_001,
    )
    .unwrap();
    store.save(newer).await.expect("save newer");
    assert_eq!(store.load().await.expect("load").unwrap().revision, 3);
    store.clear().await.expect("clear");
    assert!(store.load().await.expect("load").is_none());
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn writer_lock_serializes_release_reacquire_and_drop() {
    let _serial = LOCK_TESTS.lock().await;
    let pool = test_pool().await;

    let first = PgWriterLock::acquire(&pool)
        .await
        .expect("first lock succeeds");
    assert!(first.is_healthy());
    assert_eq!(first.key(), WRITER_ADVISORY_LOCK_KEY);
    first.check_health().await.expect("lock health ok");

    let err = PgWriterLock::acquire(&pool)
        .await
        .expect_err("second lock must be refused");
    match err {
        StoreError::WriterLockHeld { key } => assert_eq!(key, WRITER_ADVISORY_LOCK_KEY),
        other => panic!("expected WriterLockHeld, got {other:?}"),
    }
    assert!(
        err_message().contains("already holds the PostgreSQL writer advisory lock"),
        "actionable held-lock error message is missing"
    );

    first.release().await.expect("release lock");
    assert!(!first.is_healthy());
    assert!(matches!(
        first.check_health().await,
        Err(StoreError::WriterLockLost(_))
    ));
    first.release().await.expect("release is idempotent");

    let second = PgWriterLock::acquire(&pool)
        .await
        .expect("reacquire after explicit release");
    drop(second);
    let third = acquire_with_retry(&pool)
        .await
        .expect("drop releases session lock by closing its connection");
    third.release().await.expect("release third lock");
}

fn err_message() -> String {
    StoreError::WriterLockHeld {
        key: WRITER_ADVISORY_LOCK_KEY,
    }
    .to_string()
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn writer_lock_connection_close_without_unlock_releases_session_lock() {
    let _serial = LOCK_TESTS.lock().await;
    let pool = test_pool().await;

    let mut raw = pool.acquire().await.expect("checkout raw connection");
    let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(WRITER_ADVISORY_LOCK_KEY)
        .fetch_one(&mut *raw)
        .await
        .expect("raw lock query");
    assert!(acquired);
    raw.close()
        .await
        .expect("close connection without unlocking");

    let guard = acquire_with_retry(&pool)
        .await
        .expect("session close without unlock releases advisory lock");
    guard.release().await.expect("release");
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn writer_lock_is_database_scoped_not_schema_scoped() {
    let _serial = LOCK_TESTS.lock().await;
    let url = test_database_url();
    let pool = test_pool().await;
    let guard = PgWriterLock::acquire(&pool)
        .await
        .expect("base database lock");
    let suffix = unique_suffix();

    // Advisory locks include the database OID but not the schema/search_path:
    // a distinct schema in the same database still contends for the lock.
    let schema = format!("writer_lock_scope_{}_{suffix}", std::process::id());
    sqlx::query(&format!("CREATE SCHEMA {schema}"))
        .execute(&pool)
        .await
        .expect("create temporary schema");
    let schema_options = PgConnectOptions::from_str(&url)
        .expect("parse database URL")
        .options([("search_path", schema.as_str())]);
    let schema_pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(schema_options)
        .await
        .expect("connect with alternate schema");
    let schema_result = PgWriterLock::acquire(&schema_pool).await;
    schema_pool.close().await;
    sqlx::query(&format!("DROP SCHEMA {schema}"))
        .execute(&pool)
        .await
        .expect("drop temporary schema before assertions");
    let err = schema_result.expect_err("different schema in same database must still conflict");
    assert!(matches!(err, StoreError::WriterLockHeld { .. }));

    // Distinct databases isolate the advisory lock (when the role permits
    // creating a temporary scratch database).
    let can_create: bool = sqlx::query_scalar(
        "SELECT rolcreatedb OR rolsuper FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&pool)
    .await
    .unwrap_or(false);
    if can_create {
        let db_name = format!("writer_lock_scope_{}_{suffix}", std::process::id());
        sqlx::query(&format!("CREATE DATABASE {db_name}"))
            .execute(&pool)
            .await
            .expect("create temporary database");
        let other_options = PgConnectOptions::from_str(&url)
            .expect("parse database URL")
            .database(&db_name);
        let other_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(other_options)
            .await
            .expect("connect to temporary database");
        let other_result = PgWriterLock::acquire(&other_pool).await;
        let other_healthy = other_result.as_ref().is_ok_and(PgWriterLock::is_healthy);
        if let Ok(other) = &other_result {
            other
                .release()
                .await
                .expect("release distinct database lock");
        }
        other_pool.close().await;
        sqlx::query(&format!("DROP DATABASE {db_name} WITH (FORCE)"))
            .execute(&pool)
            .await
            .expect("drop temporary database before assertions");
        assert!(
            other_result.is_ok(),
            "distinct database must acquire an independent writer lock"
        );
        assert!(other_healthy);
    } else {
        eprintln!("skipping distinct-database check: current role lacks CREATEDB");
    }

    guard.release().await.expect("release base lock");
}
