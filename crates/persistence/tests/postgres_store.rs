//! Optional PostgreSQL snapshot-store integration test.
//!
//! Run with a reachable database URL:
//! `TEST_DATABASE_URL=postgres://vault:vault@localhost:5432/vault cargo test -p persistence -- --ignored`

use persistence::{PgWorldStore, StoredWorld, WorldStore, run_migrations};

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
        serde_json::json!({ "revision": 2, "hello": "world" }),
        1_700_000_000_000,
    )
    .unwrap();
    store.save(first.clone()).await.expect("save first");
    let loaded = store.load().await.expect("load").expect("row");
    assert_eq!(loaded.revision, 2);
    assert_eq!(loaded.state, first.state);

    let stale =
        StoredWorld::from_world_value(serde_json::json!({ "revision": 2 }), 1_700_000_000_000)
            .unwrap();
    assert!(matches!(
        store.save(stale).await,
        Err(persistence::StoreError::RevisionConflict { .. })
    ));

    let newer =
        StoredWorld::from_world_value(serde_json::json!({ "revision": 3 }), 1_700_000_000_001)
            .unwrap();
    store.save(newer).await.expect("save newer");
    assert_eq!(store.load().await.expect("load").unwrap().revision, 3);
    store.clear().await.expect("clear");
    assert!(store.load().await.expect("load").is_none());
}
