//! Snapshot fixture bootstrap, drift acceptance and runtime data validation
//! tests (audit P2-2: M-3/M-4).

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use domain::DomainError;
use engine::WorldError;
use engine::world::{SnapshotMetadata, snapshot_metadata_for};
use persistence::{MemoryWorldStore, WorldStore};
use runtime::snapshot::stored_world_from_value;
use serde_json::Value;
use server::bootstrap::{BootstrapError, bootstrap_with_store, load_content_data};
use server::state::now_ms;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/fixtures/snapshots")
        .join(name)
}

fn load_fixture(name: &str) -> Value {
    let text = std::fs::read_to_string(fixture_path(name))
        .unwrap_or_else(|err| panic!("read fixture {name}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse fixture {name}: {err}"))
}

fn store_with_fixture(name: &str) -> Arc<MemoryWorldStore> {
    let value = load_fixture(name);
    let stored = stored_world_from_value(value, now_ms()).expect("stored fixture");
    Arc::new(MemoryWorldStore::with_snapshot(stored))
}

#[tokio::test]
async fn legacy_snapshot_fixture_boots_attaches_metadata_and_hydrates() {
    let store = store_with_fixture("legacy_v1_minimal.json");
    let state = bootstrap_with_store(common::test_config(999), store.clone())
        .await
        .expect("legacy snapshot boots");
    let expected = snapshot_metadata_for(&state.catalog, &state.content, &state.config)
        .expect("expected metadata");
    {
        let world = state.world.lock().await;
        assert_eq!(world.snapshot_meta.as_ref(), Some(&expected));
        assert_eq!(world.revision, 1);
        assert!(!world.catalog.skus.is_empty());
        assert!(world.vault.seeded);
        assert!(!world.quiet.counterparties.is_empty());
        assert!(!world.progression.content.quests.is_empty());
        assert!(!world.world_events.content.world_events.is_empty());
        assert!(world.office.initialized);
    }
    // The idle legacy load is revision-neutral and does not write; metadata is
    // attached in memory and persisted with the next snapshot write.
    let before_write = store.load().await.expect("load").expect("stored snapshot");
    assert_eq!(before_write.revision, 1);
    let before_value = before_write
        .decoded_value()
        .expect("decode stored snapshot");
    assert!(before_value.get("snapshot_meta").is_none());

    let app = server::app::build_router(state.clone());
    let profile = common::create_profile(&app, "Legacy", "standard").await;
    assert_eq!(profile, "p_0001");
    let after_write = store.load().await.expect("load").expect("stored snapshot");
    assert!(after_write.revision > 1);
    assert_eq!(
        after_write.schema_version,
        engine::world::WORLD_SCHEMA_VERSION,
        "legacy snapshot baseline must be replaced by a current-schema full snapshot before journaling"
    );
    let after_value = after_write
        .decoded_value()
        .expect("decode written snapshot");
    assert_eq!(
        after_value.get("snapshot_meta"),
        Some(&serde_json::to_value(&expected).expect("metadata json"))
    );
}

#[tokio::test]
async fn drifted_snapshot_metadata_is_accepted_and_attached_in_memory() {
    let mut value = load_fixture("v2_current.json");
    let metadata = value
        .get_mut("snapshot_meta")
        .and_then(Value::as_object_mut)
        .expect("fixture metadata");
    metadata.insert("content_version".to_string(), Value::from("0.0.0"));
    metadata.insert(
        "content_fingerprint".to_string(),
        Value::from("deadbeefdeadbeef"),
    );
    let stored = stored_world_from_value(value, now_ms()).expect("stored fixture");
    let store = Arc::new(MemoryWorldStore::with_snapshot(stored));
    let state = bootstrap_with_store(common::test_config(999), store)
        .await
        .expect("drifted snapshot still boots via hydration");
    let expected = snapshot_metadata_for(&state.catalog, &state.content, &state.config)
        .expect("expected metadata");
    let world = state.world.lock().await;
    assert_eq!(world.snapshot_meta.as_ref(), Some(&expected));
    assert_ne!(
        world.snapshot_meta.as_ref(),
        Some(&SnapshotMetadata {
            content_version: "0.0.0".to_string(),
            content_fingerprint: "deadbeefdeadbeef".to_string(),
            ..expected.clone()
        })
    );
}

#[tokio::test]
async fn future_and_malformed_snapshots_fail_bootstrapping() {
    for (fixture, needle) in [
        ("future_v99.json", "unsupported snapshot schema version 99"),
        ("malformed_missing_version.json", "missing schema_version"),
        ("malformed_v1_truncated.json", "missing field"),
    ] {
        let store = store_with_fixture(fixture);
        let result = bootstrap_with_store(common::test_config(999), store).await;
        let Err(err) = result else {
            panic!("fixture {fixture} should fail bootstrap");
        };
        match err {
            BootstrapError::Store(persistence::StoreError::SnapshotCodec(
                persistence::CodecError::UnsupportedSchemaVersion { found, .. },
            )) => {
                assert_eq!(fixture, "future_v99.json");
                assert_eq!(found, 99);
            }
            BootstrapError::World(WorldError::Snapshot(message)) => {
                assert!(
                    message.contains(needle),
                    "fixture {fixture}: expected `{needle}` in `{message}`"
                );
            }
            other => panic!("fixture {fixture}: unexpected error {other:?}"),
        }
    }
}

#[tokio::test]
async fn startup_validation_rejects_corrupt_catalog_and_content() {
    let temp = tempfile::tempdir().expect("tempdir");
    let repo_catalog = std::fs::read_to_string(common::curated_data_dir().join("catalog.json"))
        .expect("read repo catalog");
    let mut catalog: Value = serde_json::from_str(&repo_catalog).expect("catalog json");
    catalog["skus"][0]["base_id"] = Value::from("skin-missing");
    std::fs::write(
        temp.path().join("catalog.json"),
        serde_json::to_vec(&catalog).expect("serialize catalog"),
    )
    .expect("write corrupt catalog");
    let mut config = common::test_config(1);
    config.data_dir = temp.path().to_path_buf();
    let result = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new())).await;
    let Err(err) = result else {
        panic!("corrupt catalog should fail startup");
    };
    match &err {
        BootstrapError::Domain(DomainError::Load { message, .. })
            if message.contains("unknown base item") => {}
        other => panic!("unexpected error: {other:?}"),
    }

    let content_temp = tempfile::tempdir().expect("content tempdir");
    let repo_content = common::curated_data_dir().join("content");
    for stem in domain::content::CONTENT_FILES {
        let source = repo_content.join(format!("{stem}.json"));
        std::fs::copy(&source, content_temp.path().join(format!("{stem}.json")))
            .unwrap_or_else(|err| panic!("copy {}: {err}", source.display()));
    }
    let events_path = content_temp.path().join("events.json");
    let mut events: Value =
        serde_json::from_str(&std::fs::read_to_string(&events_path).expect("read events"))
            .expect("events json");
    events["news"] = serde_json::json!({});
    std::fs::write(
        &events_path,
        serde_json::to_vec(&events).expect("serialize events"),
    )
    .expect("write corrupt events");
    let err = load_content_data(content_temp.path()).expect_err("corrupt events rejected");
    assert!(
        err.to_string().contains("news.channels"),
        "unexpected error: {err}"
    );
}
