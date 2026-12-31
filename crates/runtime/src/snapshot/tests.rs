use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use serde_json::json;

use super::{
    PersistenceStats, PreparedSnapshot, patch_idempotency_snapshot, snapshot_fingerprint,
    snapshot_fingerprint_with_len, stored_world_from_value, stored_world_from_world,
};

fn load_catalog_for_test(data_dir: &Path) -> Catalog {
    let text = std::fs::read_to_string(data_dir.join("catalog.json")).expect("read catalog");
    domain::catalog::parse_catalog(&text).expect("parse catalog")
}

fn load_content_for_test(content_dir: &Path) -> ContentBundle {
    let mut documents = BTreeMap::new();
    for stem in domain::content::CONTENT_FILES {
        let text = std::fs::read_to_string(content_dir.join(format!("{stem}.json")))
            .expect("read content document");
        documents.insert(stem.to_string(), text);
    }
    domain::content::parse_content(&documents).expect("parse content")
}

#[test]
fn streaming_fingerprint_matches_vec_fnv_and_byte_len() {
    let value = json!({
        "a": [1, 2, 3],
        "b": {"text": "hello", "null": null, "flag": true},
        "revision": 42
    });
    let bytes = serde_json::to_vec(&value).expect("encode");
    let mut expected = 0xCBF2_9CE4_8422_2325_u64;
    for &byte in &bytes {
        expected ^= u64::from(byte);
        expected = expected.wrapping_mul(0x0000_0100_0000_01B3);
    }
    assert_eq!(snapshot_fingerprint(&value).expect("fingerprint"), expected);
    assert_eq!(
        snapshot_fingerprint_with_len(&value).expect("fingerprint + len"),
        (expected, u64::try_from(bytes.len()).unwrap())
    );
}

#[test]
fn stored_world_from_value_preserves_revision_guard_and_default_schema() {
    for invalid in [
        json!({}),
        json!({ "revision": 0 }),
        json!({ "revision": "x" }),
    ] {
        let err = stored_world_from_value(invalid, 0).expect_err("revision must be positive");
        assert!(
            matches!(
                err,
                persistence::StoreError::InvalidSnapshot(ref message)
                    if message == "snapshot has no positive integer revision"
            ),
            "unexpected error: {err:?}"
        );
    }

    let stored = stored_world_from_value(json!({ "revision": 3, "payload": "x" }), 42)
        .expect("missing schema defaults to engine max");
    assert_eq!(stored.schema_version, engine::world::WORLD_SCHEMA_VERSION);
    assert_eq!(stored.revision, 3);
    assert_eq!(stored.saved_at_ms, 42);
    assert_eq!(
        stored.decoded_value().expect("decode stored"),
        json!({ "revision": 3, "payload": "x" })
    );
}

#[test]
fn patching_idempotency_snapshot_matches_full_value_fingerprint() {
    let mut idempotency = engine::idempotency::IdempotencyState::default();
    idempotency.insert(
        engine::idempotency::IdempotencyState::map_key("p_1", "scope", "key"),
        engine::idempotency::IdempotencyEntry {
            profile_id: "p_1".to_string(),
            scope: "scope".to_string(),
            request_hash: 42,
            status: 200,
            response: json!({"ok": true}),
            revision: 5,
            world_time_ms: 1234,
            created_at_ms: 5678,
        },
    );
    let base = json!({
        "schema_version": engine::world::WORLD_SCHEMA_VERSION,
        "revision": 5,
        "idempotency": {"entries": {}}
    });
    let expected_value = json!({
        "schema_version": engine::world::WORLD_SCHEMA_VERSION,
        "revision": 5,
        "idempotency": serde_json::to_value(&idempotency).expect("idempotency value"),
    });
    let snapshot = stored_world_from_value(base, 1000).expect("snapshot");
    let mut prepared = PreparedSnapshot {
        revision: 5,
        fingerprint: snapshot.fingerprint,
        stored_bytes: snapshot.stored_bytes(),
        serialized_bytes: snapshot.uncompressed_bytes,
        snapshot,
        serialize_ms: 0,
        bumped_revision: true,
    };
    patch_idempotency_snapshot(&mut prepared, &idempotency).expect("patch");
    assert_eq!(
        prepared.snapshot.decoded_value().expect("decoded patch"),
        expected_value
    );
    let (fingerprint, bytes) =
        snapshot_fingerprint_with_len(&expected_value).expect("expected fingerprint");
    assert_eq!(prepared.fingerprint, fingerprint);
    assert_eq!(prepared.fingerprint, prepared.snapshot.fingerprint);
    assert_eq!(prepared.serialized_bytes, bytes);
    assert_eq!(
        prepared.stored_bytes,
        u64::try_from(prepared.snapshot.state.len()).expect("length fits")
    );
    assert_eq!(
        prepared.snapshot.decoded_value().expect("decoded"),
        expected_value
    );
}

#[tokio::test]
async fn newer_revision_prepare_matches_direct_encode_bytes_and_fingerprint() {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog = load_catalog_for_test(&data_dir);
    let content = load_content_for_test(&data_dir.join("content"));
    let world =
        engine::world::initialize_new_world(&catalog, &content, &content.config, 730, 1_000)
            .expect("world");
    let revision = world.revision;
    assert!(revision >= 1);
    let outcome = crate::snapshot::prepare_snapshot_off_executor(world.clone(), revision - 1, None)
        .await
        .expect("prepare snapshot");
    assert_eq!(outcome.world.revision, revision);
    let prepared = outcome.prepared.expect("newer revision must prepare");
    let direct_value = world.to_snapshot_value().expect("direct value");
    let direct = stored_world_from_value(direct_value, prepared.snapshot.saved_at_ms)
        .expect("direct encode");
    assert_eq!(prepared.revision, revision);
    assert_eq!(prepared.snapshot.revision, revision);
    assert!(!prepared.bumped_revision);
    assert_eq!(prepared.fingerprint, direct.fingerprint);
    assert_eq!(prepared.fingerprint, prepared.snapshot.fingerprint);
    assert_eq!(prepared.serialized_bytes, direct.uncompressed_bytes);
    assert_eq!(prepared.stored_bytes, direct.stored_bytes());
    assert_eq!(prepared.snapshot.state, direct.state);
}

#[test]
fn newer_revision_prepare_skips_streaming_fingerprint_pass() {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog = load_catalog_for_test(&data_dir);
    let content = load_content_for_test(&data_dir.join("content"));
    let world =
        engine::world::initialize_new_world(&catalog, &content, &content.config, 730, 1_000)
            .expect("world");
    let revision = world.revision;
    let mut fingerprint_calls = 0_u32;
    let outcome = super::prepare::prepare_snapshot_blocking_with(
        world.clone(),
        revision - 1,
        None,
        1_000,
        |value| {
            fingerprint_calls += 1;
            snapshot_fingerprint_with_len(value).map_err(|err| err.to_string())
        },
    )
    .expect("newer revision prepare");
    assert!(
        outcome.prepared.is_some(),
        "newer revision must prepare a snapshot"
    );
    assert_eq!(
        fingerprint_calls, 0,
        "newer revision must not run the streaming fingerprint pass"
    );

    let value = world.to_snapshot_value().expect("snapshot value");
    let (fingerprint, _) = snapshot_fingerprint_with_len(&value).expect("fingerprint");
    let mut unchanged_fingerprint_calls = 0_u32;
    let unchanged = super::prepare::prepare_snapshot_blocking_with(
        world,
        revision,
        Some(fingerprint),
        1_000,
        |value| {
            unchanged_fingerprint_calls += 1;
            snapshot_fingerprint_with_len(value).map_err(|err| err.to_string())
        },
    )
    .expect("unchanged prepare");
    assert!(unchanged.prepared.is_none(), "unchanged world must skip");
    assert_eq!(
        unchanged_fingerprint_calls, 1,
        "same-revision path still needs the streaming fingerprint check"
    );
}

#[tokio::test]
async fn checkpoint_prepare_matches_direct_encode_and_tracks_unchanged_payloads() {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog = load_catalog_for_test(&data_dir);
    let content = load_content_for_test(&data_dir.join("content"));
    let world =
        engine::world::initialize_new_world(&catalog, &content, &content.config, 730, 1_000)
            .expect("world");
    let revision = world.revision;
    let prepared = crate::snapshot::prepare_checkpoint_snapshot_off_executor(
        world.clone(),
        revision - 1,
        None,
    )
    .await
    .expect("checkpoint prepare")
    .expect("newer revision checkpoint");
    let direct =
        stored_world_from_world(&world, prepared.snapshot.saved_at_ms).expect("direct encode");
    assert_eq!(prepared.revision, revision);
    assert_eq!(prepared.snapshot.revision, revision);
    assert!(!prepared.bumped_revision);
    assert_eq!(prepared.fingerprint, direct.fingerprint);
    assert_eq!(prepared.serialized_bytes, direct.uncompressed_bytes);
    assert_eq!(prepared.stored_bytes, direct.stored_bytes());
    assert_eq!(prepared.snapshot.state, direct.state);

    let unchanged = crate::snapshot::prepare_checkpoint_snapshot_off_executor(
        world.clone(),
        revision,
        Some(prepared.fingerprint),
    )
    .await
    .expect("unchanged checkpoint");
    assert!(unchanged.is_none(), "unchanged payload must skip");

    let mut changed = world.clone();
    changed.world_time_ms = changed.world_time_ms.saturating_add(1);
    let changed_prepared = crate::snapshot::prepare_checkpoint_snapshot_off_executor(
        changed.clone(),
        revision,
        Some(prepared.fingerprint),
    )
    .await
    .expect("changed checkpoint")
    .expect("same-revision changed payload");
    assert_eq!(changed_prepared.revision, revision);
    assert!(!changed_prepared.bumped_revision);
    let changed_direct = stored_world_from_world(&changed, changed_prepared.snapshot.saved_at_ms)
        .expect("changed direct encode");
    assert_eq!(changed_prepared.fingerprint, changed_direct.fingerprint);
    assert_ne!(changed_prepared.fingerprint, prepared.fingerprint);
    assert_eq!(changed_prepared.snapshot.state, changed_direct.state);
}

#[test]
fn persistence_stats_records_counters_and_durations() {
    let stats = PersistenceStats::default();
    stats.record_attempt();
    stats.record_prepared(12, 345, 123);
    stats.record_store_save(Duration::from_millis(7));
    stats.record_success(Duration::from_millis(21), 1_000);
    stats.record_failure(Duration::from_millis(9), 2_000);
    stats.record_skipped_unchanged();
    stats.record_skipped_stale(Duration::from_millis(3));
    stats.record_tick_request();
    stats.record_tick_coalesced();
    stats.record_tick_flush();
    stats.record_save_lock_wait(Duration::from_millis(2));
    stats.record_world_lock_wait(Duration::from_millis(4));
    stats.record_world_lock_hold(Duration::from_millis(5));
    let snapshot = stats.snapshot();
    assert_eq!(snapshot.save_attempted, 1);
    assert_eq!(snapshot.save_succeeded, 1);
    assert_eq!(snapshot.save_failed, 1);
    assert_eq!(snapshot.save_skipped_unchanged, 1);
    assert_eq!(snapshot.save_skipped_stale, 1);
    assert_eq!(snapshot.tick_persist_requests, 1);
    assert_eq!(snapshot.tick_persist_coalesced, 1);
    assert_eq!(snapshot.tick_persist_flushes, 1);
    assert_eq!(snapshot.last_save_duration_ms, 3);
    assert_eq!(snapshot.last_serialize_ms, 12);
    assert_eq!(snapshot.last_store_save_ms, 7);
    assert_eq!(snapshot.last_serialized_bytes, 345);
    assert_eq!(snapshot.last_stored_bytes, 123);
    assert_eq!(snapshot.last_save_lock_wait_ms, 2);
    assert_eq!(snapshot.max_save_lock_wait_ms, 2);
    assert_eq!(snapshot.last_world_lock_wait_ms, 4);
    assert_eq!(snapshot.max_world_lock_wait_ms, 4);
    assert_eq!(snapshot.last_world_lock_hold_ms, 5);
    assert_eq!(snapshot.max_world_lock_hold_ms, 5);
    assert_eq!(snapshot.last_save_success_ms, 1_000);
    assert_eq!(snapshot.last_save_failure_ms, 2_000);

    let save_lock_wait = stats.save_lock_wait_histogram();
    assert_eq!(save_lock_wait.count, 1);
    assert_eq!(save_lock_wait.sum, 2);
    assert_eq!(save_lock_wait.min, 2);
    assert_eq!(save_lock_wait.max, 2);
    assert_eq!(save_lock_wait.p50, 2);

    let serialize = stats.serialize_histogram();
    assert_eq!(serialize.count, 1);
    assert_eq!(serialize.sum, 12);
    assert_eq!(serialize.max, 12);
    assert_eq!(serialize.p50, 25);

    let store_save = stats.store_save_histogram();
    assert_eq!(store_save.count, 1);
    assert_eq!(store_save.sum, 7);
    assert_eq!(store_save.max, 7);
    assert_eq!(store_save.p50, 10);

    let save_total = stats.save_total_histogram();
    assert_eq!(save_total.count, 2);
    assert_eq!(save_total.sum, 30);
    assert_eq!(save_total.min, 9);
    assert_eq!(save_total.max, 21);
    assert_eq!(save_total.p50, 10);
    assert_eq!(save_total.p95, 25);
}

#[test]
fn persistence_histograms_start_zeroed() {
    let stats = PersistenceStats::default();
    assert_eq!(stats.save_lock_wait_histogram().count, 0);
    assert_eq!(stats.serialize_histogram().count, 0);
    assert_eq!(stats.store_save_histogram().count, 0);
    assert_eq!(stats.save_total_histogram().count, 0);
}
