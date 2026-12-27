//! Optional PostgreSQL snapshot-store integration test.
//!
//! Run with a reachable database URL:
//! `TEST_DATABASE_URL=postgres://vault:vault@localhost:5432/vault cargo test -p persistence -- --ignored`

use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use persistence::{
    CodecError, PgWorldStore, PgWriterLock, StoreError, StoredDelta, StoredWorld,
    WRITER_ADVISORY_LOCK_KEY, WorldStore, run_migrations,
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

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
    let _serial = STORE_TESTS.lock().await;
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
    // Tiny JSON payloads can make the zstd envelope larger than the
    // uncompressed bytes because of the fixed 52-byte header + frame overhead;
    // only require a valid non-empty envelope and matching uncompressed length
    // here (large-snapshot compression ratios are covered in codec tests).
    assert!(loaded.uncompressed_bytes > 0);
    assert!(loaded.state.len() > persistence::SNAPSHOT_HEADER_LEN);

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
#[allow(clippy::too_many_lines)]
async fn postgres_journal_roundtrip_schema_rejection_and_atomic_clear() {
    let _serial = STORE_TESTS.lock().await;
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL");
    let pool = persistence::db::connect(&url).await.expect("connect");
    run_migrations(&pool).await.expect("migrate");
    let store = PgWorldStore::new(pool);
    store.clear().await.expect("clear");
    let base = StoredWorld::from_world_value(
        serde_json::json!({
            "schema_version": engine::world::WORLD_SCHEMA_VERSION,
            "revision": 1,
            "value": 1
        }),
        1_000,
    )
    .expect("base snapshot");
    store.save(base).await.expect("save base");

    let delta_value = |base_revision: u64, revision: u64, value: i64| {
        let mut sets = std::collections::BTreeMap::new();
        sets.insert("revision".to_string(), serde_json::json!(revision));
        sets.insert("value".to_string(), serde_json::json!(value));
        engine::world::WorldDelta {
            base_revision,
            revision,
            sets,
            removes: Vec::new(),
        }
    };
    let delta = StoredDelta::from_world_delta(
        &delta_value(1, 2, 2),
        engine::world::WORLD_SCHEMA_VERSION,
        1_001,
    )
    .expect("delta");
    store.append_delta(delta).await.expect("append delta");
    assert_eq!(store.load_journal().await.expect("journal").len(), 1);
    let loaded = store.load().await.expect("load").expect("snapshot");
    assert_eq!(loaded.revision, 2);
    assert_eq!(loaded.decoded_value().expect("value")["value"], 2);

    let other_schema = engine::world::OLDEST_SUPPORTED_SCHEMA_VERSION;
    if other_schema != engine::world::WORLD_SCHEMA_VERSION {
        let mismatched = StoredDelta::from_world_delta(&delta_value(2, 3, 3), other_schema, 1_002)
            .expect("mixed-schema envelope");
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

    let checkpoint = StoredWorld::from_world_value(
        serde_json::json!({
            "schema_version": engine::world::WORLD_SCHEMA_VERSION,
            "revision": 2,
            "value": 2
        }),
        2_000,
    )
    .expect("checkpoint");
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
        .append_delta(
            StoredDelta::from_world_delta(
                &delta_value(1, 2, 2),
                engine::world::WORLD_SCHEMA_VERSION,
                3_000,
            )
            .expect("delta"),
        )
        .await
        .expect_err("append after clear needs baseline");
    assert!(matches!(err, StoreError::Journal(_)), "{err:?}");

    // Concurrent initial saves on an empty table must stay optimistic: the
    // higher revision always wins regardless of scheduling.
    let rev2 = StoredWorld::from_world_value(
        serde_json::json!({
            "schema_version": engine::world::WORLD_SCHEMA_VERSION,
            "revision": 2
        }),
        4_000,
    )
    .expect("rev2");
    let rev3 = StoredWorld::from_world_value(
        serde_json::json!({
            "schema_version": engine::world::WORLD_SCHEMA_VERSION,
            "revision": 3
        }),
        4_001,
    )
    .expect("rev3");
    let (save2, save3) = tokio::join!(store.save(rev2), store.save(rev3));
    assert!(save3.is_ok(), "{save3:?}");
    assert!(save2.is_ok() || matches!(save2, Err(StoreError::RevisionConflict { .. })));
    assert_eq!(store.load().await.expect("load").expect("row").revision, 3);

    // Concurrent clear/append cannot leave orphan journal rows.
    let base_snapshot = StoredWorld::from_world_value(
        serde_json::json!({
            "schema_version": engine::world::WORLD_SCHEMA_VERSION,
            "revision": 1,
            "value": 1
        }),
        5_000,
    )
    .expect("base snapshot");
    for iteration in 0..10_u64 {
        store.clear().await.expect("clear");
        store.save(base_snapshot.clone()).await.expect("seed base");
        let delta = StoredDelta::from_world_delta(
            &delta_value(1, 2, 2 + i64::try_from(iteration).expect("fits")),
            engine::world::WORLD_SCHEMA_VERSION,
            5_001 + i64::try_from(iteration).expect("fits"),
        )
        .expect("delta");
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
