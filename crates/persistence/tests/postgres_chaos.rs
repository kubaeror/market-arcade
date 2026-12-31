//! Optional T62 PostgreSQL chaos/restore-drill integration test.
//!
//! Requires a throwaway PostgreSQL database (`TEST_DATABASE_URL`), clears
//! `world_state`/`world_journal` like the other ignored persistence tests, and
//! runs sequentially with them in the nightly `rust-slow` job.
//! `TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
//!   cargo test --locked -p persistence --test postgres_chaos -- --ignored --nocapture`

use std::collections::BTreeMap;
use std::time::Duration;

use persistence::{Database, StoredDelta, StoredWorld};
use snapshot_codec::{RawDelta, SchemaBounds, encode_delta_envelope, encode_snapshot_value};

const SCHEMA_VERSION: u32 = 2;
const OLDEST_SCHEMA_VERSION: u32 = 1;

fn schema_bounds() -> SchemaBounds {
    SchemaBounds::new(OLDEST_SCHEMA_VERSION, SCHEMA_VERSION)
}

fn stored_snapshot(value: &serde_json::Value, saved_at_ms: i64) -> StoredWorld {
    let encoded = encode_snapshot_value(value, schema_bounds()).expect("encode snapshot");
    StoredWorld::from_encoded(encoded, saved_at_ms).expect("stored snapshot")
}

fn snapshot_value(revision: u64, marker: &str) -> serde_json::Value {
    serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "revision": revision,
        "marker": marker,
    })
}

fn delta(base: u64, revision: u64, marker: &str) -> StoredDelta {
    let mut sets = BTreeMap::new();
    sets.insert("revision".to_string(), serde_json::json!(revision));
    sets.insert("marker".to_string(), serde_json::json!(marker));
    let raw = RawDelta {
        base_revision: base,
        revision,
        sets,
        removes: Vec::new(),
    };
    let (state, _) = encode_delta_envelope(&raw, SCHEMA_VERSION).expect("encode delta");
    StoredDelta::from_encoded(
        state,
        5_000 + i64::try_from(revision).unwrap_or(0),
        Some(SCHEMA_VERSION),
    )
    .expect("delta")
}

async fn connect_pool(url: &str) -> sqlx::PgPool {
    let mut last_err = None;
    for _ in 0..20 {
        match sqlx::postgres::PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(5))
            .connect(url)
            .await
        {
            Ok(pool) => return pool,
            Err(err) => {
                last_err = Some(err);
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
    panic!("could not connect to throwaway test database: {last_err:?}");
}

async fn connect_database(url: &str) -> Database {
    let mut last_err = None;
    for _ in 0..20 {
        match Database::connect(url).await {
            Ok(database) => return database,
            Err(err) => {
                last_err = Some(err);
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
    panic!("could not connect to throwaway test database: {last_err:?}");
}

#[tokio::test]
#[ignore = "requires a reachable PostgreSQL database (TEST_DATABASE_URL)"]
#[allow(clippy::too_many_lines)]
async fn postgres_crash_mid_commit_and_restore_from_backup_equality() {
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL or DATABASE_URL");
    let pool = connect_pool(&url).await;
    let database = connect_database(&url).await;
    database.run_migrations().await.expect("migrate");
    let store = database.open_store();
    store.clear().await.expect("clear prior world");

    let base = stored_snapshot(&snapshot_value(1, "base"), 1_000);
    store.save(base).await.expect("save base");
    let backup_bytes = store
        .load()
        .await
        .expect("load base")
        .expect("base row")
        .state;

    // Commit a golden journal delta at rev 2, then checkpoint rev 3.
    store
        .append_delta(delta(1, 2, "journal-2"))
        .await
        .expect("append delta");
    let rev2 = store.load().await.expect("load rev2").expect("row rev2");
    assert_eq!(rev2.revision, 2);
    assert_eq!(rev2.decoded_value().expect("decode")["marker"], "journal-2");
    let checkpoint = stored_snapshot(&snapshot_value(3, "checkpoint-3"), 3_000);
    store
        .save_checkpoint(checkpoint)
        .await
        .expect("checkpoint rev3");
    assert_eq!(store.journal_len().await.expect("journal len"), 0);
    assert_eq!(
        store
            .load()
            .await
            .expect("load rev3")
            .expect("row")
            .revision,
        3
    );

    // Simulate a crash mid-commit: a transaction that inserts a journal row
    // and then loses its connection (rollback on drop) must leave no partial
    // row and the last committed revision unchanged.
    {
        let mut tx = pool.begin().await.expect("begin tx");
        sqlx::query(
            "INSERT INTO world_journal (revision, base_revision, saved_at, state) \
             VALUES ($1, $2, now(), $3)",
        )
        .bind(4_i64)
        .bind(3_i64)
        .bind(vec![0xDE_u8, 0xAD_u8])
        .execute(&mut *tx)
        .await
        .expect("insert uncommitted journal row");
        drop(tx); // rollback simulates connection loss before COMMIT
    }
    assert_eq!(
        store
            .load()
            .await
            .expect("load after crash")
            .expect("row")
            .revision,
        3,
        "uncommitted journal row must not advance durable state"
    );
    let ready_after_crash = store.load().await.expect("load").expect("row");
    assert_eq!(
        ready_after_crash.decoded_value().expect("decode")["marker"],
        "checkpoint-3"
    );

    // Simulate a client connection loss/reconnect cycle: close every pooled
    // connection and establish a fresh pool against the same database (the
    // server-side PostgreSQL process/state is intentionally not restarted in
    // this test; true server restart is covered by the nightly service/runbook).
    pool.close().await;
    let pool2 = connect_pool(&url).await;
    let database2 = connect_database(&url).await;
    database2.run_migrations().await.expect("ensure migrations");
    let store2 = database2.open_store();
    let after_reconnect = store2
        .load()
        .await
        .expect("load after reconnect")
        .expect("row after reconnect");
    assert_eq!(after_reconnect.revision, 3);
    assert_eq!(
        after_reconnect.decoded_value().expect("decode")["marker"],
        "checkpoint-3"
    );

    // Restore the original backup envelope byte-for-byte into the target DB
    // and verify decoded state equality with the pre-mutation source.
    let restored = StoredWorld::from_encoded(backup_bytes.clone(), 4_000).expect("restore");
    store2.replace(restored).await.expect("replace with backup");
    let loaded = store2
        .load()
        .await
        .expect("load restored")
        .expect("restored row");
    assert_eq!(loaded.state, backup_bytes);
    assert_eq!(
        loaded.decoded_value().expect("decode restored"),
        snapshot_value(1, "base")
    );
    store2.clear().await.expect("cleanup");
    pool2.close().await;
}
