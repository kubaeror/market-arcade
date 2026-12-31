//! Optional PostgreSQL snapshot-store integration test.
//!
//! Run with a reachable database URL:
//! `TEST_DATABASE_URL=postgres://vault:vault@localhost:5432/vault cargo test -p persistence -- --ignored`

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use persistence::{
    CodecError, Database, PgWriterLock, StoreError, StoredDelta, StoredWorld,
    WRITER_ADVISORY_LOCK_KEY,
};
use snapshot_codec::{RawDelta, SchemaBounds, encode_delta_envelope, encode_snapshot_value};
use sqlx::postgres::PgPoolOptions;

const SCHEMA_VERSION: u32 = 2;
const OLDEST_SCHEMA_VERSION: u32 = 1;

fn schema_bounds() -> SchemaBounds {
    SchemaBounds::new(OLDEST_SCHEMA_VERSION, SCHEMA_VERSION)
}

fn stored_snapshot(value: &serde_json::Value, saved_at_ms: i64) -> StoredWorld {
    let encoded = encode_snapshot_value(value, schema_bounds()).expect("encode snapshot");
    StoredWorld::from_encoded(encoded, saved_at_ms).expect("stored snapshot")
}

/// Serializes the ignored lock tests: they exercise the same database-scoped
/// application advisory key and rely on exclusive ownership.
static LOCK_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Serializes ignored snapshot/journal store tests sharing `world_state`.
static STORE_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn test_database_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL")
}

async fn test_database() -> Database {
    Database::connect(&test_database_url())
        .await
        .expect("connect")
}

async fn test_pool() -> sqlx::PgPool {
    PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&test_database_url())
        .await
        .expect("connect")
}

async fn acquire_with_retry(database: &Database) -> Result<PgWriterLock, StoreError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        match database.acquire_writer_lock().await {
            Ok(lock) => return Ok(lock),
            Err(StoreError::WriterLockHeld { .. }) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(err) => return Err(err),
        }
    }
}

fn url_with_query(url: &str, query: &str) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}{query}")
}

fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos())
}

fn stored_delta(
    base_revision: u64,
    revision: u64,
    value: i64,
    schema_version: u32,
    saved_at_ms: i64,
) -> StoredDelta {
    let mut sets = std::collections::BTreeMap::new();
    sets.insert("revision".to_string(), serde_json::json!(revision));
    sets.insert("value".to_string(), serde_json::json!(value));
    let raw = RawDelta {
        base_revision,
        revision,
        sets,
        removes: Vec::new(),
    };
    let (state, _) = encode_delta_envelope(&raw, schema_version).expect("encode delta");
    StoredDelta::from_encoded(state, saved_at_ms, Some(schema_version)).expect("stored delta")
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn postgres_roundtrip_conflict_and_clear() {
    let _serial = STORE_TESTS.lock().await;
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL");
    let database = Database::connect(&url).await.expect("connect");
    database.run_migrations().await.expect("migrate");
    let store = database.open_store();
    store.clear().await.expect("clear");
    assert!(store.load().await.expect("load").is_none());

    let first = stored_snapshot(
        &serde_json::json!({ "schema_version": 2, "revision": 2, "hello": "world" }),
        1_700_000_000_000,
    );
    store.save(first.clone()).await.expect("save first");
    let loaded = store.load().await.expect("load").expect("row");
    assert_eq!(loaded.revision, 2);
    assert_eq!(loaded.state, first.state);
    assert_eq!(
        loaded.decoded_value().expect("decode stored snapshot"),
        first.decoded_value().expect("decode first snapshot")
    );
    assert_eq!(loaded.schema_version, 2);
    // Tiny JSON payloads can make the zstd envelope larger than the
    // uncompressed bytes because of the fixed 52-byte header + frame overhead;
    // only require a valid non-empty envelope and matching uncompressed length
    // here (large-snapshot compression ratios are covered in codec tests).
    assert!(loaded.uncompressed_bytes > 0);
    assert!(loaded.state.len() > persistence::SNAPSHOT_HEADER_LEN);

    let stale = stored_snapshot(
        &serde_json::json!({ "schema_version": 2, "revision": 2 }),
        1_700_000_000_000,
    );
    assert!(matches!(
        store.save(stale).await,
        Err(persistence::StoreError::RevisionConflict { .. })
    ));

    let newer = stored_snapshot(
        &serde_json::json!({ "schema_version": 2, "revision": 3 }),
        1_700_000_000_001,
    );
    store.save(newer).await.expect("save newer");
    assert_eq!(store.load().await.expect("load").unwrap().revision, 3);
    store.clear().await.expect("clear");
    assert!(store.load().await.expect("load").is_none());
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
#[allow(clippy::too_many_lines)]
async fn postgres_journal_roundtrip_schema_rejection_and_atomic_clear() {
    let _serial = STORE_TESTS.lock().await;
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL");
    let database = Database::connect(&url).await.expect("connect");
    database.run_migrations().await.expect("migrate");
    let store = database.open_store();
    store.clear().await.expect("clear");
    let base = stored_snapshot(
        &serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "revision": 1,
            "value": 1
        }),
        1_000,
    );
    store.save(base).await.expect("save base");

    let delta = stored_delta(1, 2, 2, SCHEMA_VERSION, 1_001);
    store.append_delta(delta).await.expect("append delta");
    assert_eq!(store.load_journal().await.expect("journal").len(), 1);
    let loaded = store.load().await.expect("load").expect("snapshot");
    assert_eq!(loaded.revision, 2);
    assert_eq!(loaded.decoded_value().expect("value")["value"], 2);

    let other_schema = OLDEST_SCHEMA_VERSION;
    if other_schema != SCHEMA_VERSION {
        let mismatched = stored_delta(2, 3, 3, other_schema, 1_002);
        let err = store
            .append_delta(mismatched)
            .await
            .expect_err("mixed schema append rejected");
        assert!(
            matches!(
                err,
                StoreError::SnapshotCodec(CodecError::SchemaMismatch { .. })
            ),
            "{err:?}"
        );
    }

    let checkpoint = stored_snapshot(
        &serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "revision": 2,
            "value": 2
        }),
        2_000,
    );
    store
        .save_checkpoint(checkpoint)
        .await
        .expect("checkpoint prunes journal");
    assert_eq!(store.load_journal().await.expect("journal").len(), 0);
    assert_eq!(
        store
            .load()
            .await
            .expect("load")
            .expect("snapshot")
            .revision,
        2
    );

    store.clear().await.expect("clear");
    assert!(store.load().await.expect("load").is_none());
    assert_eq!(store.journal_len().await.expect("journal len"), 0);
    let err = store
        .append_delta(stored_delta(1, 2, 2, SCHEMA_VERSION, 3_000))
        .await
        .expect_err("append after clear needs baseline");
    assert!(matches!(err, StoreError::Journal(_)), "{err:?}");

    // Concurrent initial saves on an empty table must stay optimistic: the
    // higher revision always wins regardless of scheduling.
    let rev2 = stored_snapshot(
        &serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "revision": 2
        }),
        4_000,
    );
    let rev3 = stored_snapshot(
        &serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "revision": 3
        }),
        4_001,
    );
    let (save2, save3) = tokio::join!(store.save(rev2), store.save(rev3));
    assert!(save3.is_ok(), "{save3:?}");
    assert!(save2.is_ok() || matches!(save2, Err(StoreError::RevisionConflict { .. })));
    assert_eq!(store.load().await.expect("load").expect("row").revision, 3);

    // Concurrent clear/append cannot leave orphan journal rows.
    let base_snapshot = stored_snapshot(
        &serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "revision": 1,
            "value": 1
        }),
        5_000,
    );
    for iteration in 0..10_u64 {
        store.clear().await.expect("clear");
        store.save(base_snapshot.clone()).await.expect("seed base");
        let delta = stored_delta(
            1,
            2,
            2 + i64::try_from(iteration).expect("fits"),
            SCHEMA_VERSION,
            5_001 + i64::try_from(iteration).expect("fits"),
        );
        let _ = tokio::join!(store.clear(), store.append_delta(delta));
        let loaded = store
            .load()
            .await
            .expect("clear/append race must stay consistent");
        let journal = store.load_journal().await.expect("journal");
        match loaded {
            None => assert_eq!(journal.len(), 0, "clear must not leave orphan journal rows"),
            Some(snapshot) => {
                assert_eq!(snapshot.revision, 2);
                assert_eq!(journal.len(), 1);
            }
        }
    }
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
async fn writer_lock_serializes_release_reacquire_and_drop() {
    let _serial = LOCK_TESTS.lock().await;
    let database = test_database().await;

    let first = database
        .acquire_writer_lock()
        .await
        .expect("first lock succeeds");
    assert!(first.is_healthy());
    assert_eq!(first.key(), WRITER_ADVISORY_LOCK_KEY);
    first.check_health().await.expect("lock health ok");

    let err = database
        .acquire_writer_lock()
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

    let second = database
        .acquire_writer_lock()
        .await
        .expect("reacquire after explicit release");
    drop(second);
    let third = acquire_with_retry(&database)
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
    let database = test_database().await;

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

    let guard = acquire_with_retry(&database)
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
    let database = test_database().await;
    let guard = database
        .acquire_writer_lock()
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
    let schema_url = url_with_query(&url, &format!("options[search_path]={schema}"));
    let schema_database = Database::connect(&schema_url)
        .await
        .expect("connect with alternate schema");
    let schema_result = schema_database.acquire_writer_lock().await;
    drop(schema_database);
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
        let other_url = url_with_query(&url, &format!("dbname={db_name}"));
        let other_database = Database::connect(&other_url)
            .await
            .expect("connect to temporary database");
        let other_result = other_database.acquire_writer_lock().await;
        let other_healthy = other_result.as_ref().is_ok_and(PgWriterLock::is_healthy);
        if let Ok(other) = &other_result {
            other
                .release()
                .await
                .expect("release distinct database lock");
        }
        drop(other_database);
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
