//! T47 delta journal envelope codec tests: deterministic encoding, strict
//! validation and corruption errors.

use std::collections::BTreeMap;

use engine::world::WorldDelta;
use persistence::delta::{
    DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, StoredDelta, decode_delta_envelope,
    inspect_delta,
};
use persistence::{CodecError, StoreError};
use serde_json::json;

fn sample_delta(base: u64, revision: u64) -> WorldDelta {
    let mut sets = BTreeMap::new();
    sets.insert("revision".to_string(), json!(revision));
    sets.insert("world_time_ms".to_string(), json!(123_456_i64));
    sets.insert(
        "trade_journal".to_string(),
        json!({"profiles": {"p_1": {"tape-1": {"note": "deterministic"}}}}),
    );
    WorldDelta {
        base_revision: base,
        revision,
        sets,
        removes: vec!["snapshot_meta".to_string()],
    }
}

fn codec_err(err: StoreError) -> CodecError {
    match err {
        StoreError::SnapshotCodec(err) => err,
        other => panic!("expected StoreError::SnapshotCodec, got {other:?}"),
    }
}

#[test]
fn delta_envelope_encodes_deterministically_and_roundtrips() {
    let delta = sample_delta(7, 8);
    let first =
        StoredDelta::from_world_delta(&delta, engine::world::WORLD_SCHEMA_VERSION, 1_000).unwrap();
    let second =
        StoredDelta::from_world_delta(&delta, engine::world::WORLD_SCHEMA_VERSION, 2_000).unwrap();
    assert_eq!(
        first.state, second.state,
        "envelope bytes must be deterministic"
    );
    assert_eq!(first.base_revision, 7);
    assert_eq!(first.revision, 8);
    assert!(first.uncompressed_bytes > 0);
    assert!(first.stored_bytes() > 0);
    assert!(first.stored_bytes() <= first.uncompressed_bytes + DELTA_HEADER_LEN as u64);
    assert_eq!(first.decoded_delta().unwrap(), delta);
    let meta = inspect_delta(&first.state).unwrap();
    assert_eq!(meta.format_version, DELTA_FORMAT_VERSION);
    assert_eq!(meta.base_revision, 7);
    assert_eq!(meta.revision, 8);
    assert_eq!(meta.fingerprint, first.fingerprint);
    assert_eq!(meta.checksum, first.checksum);
    assert_eq!(&first.state[..8], DELTA_MAGIC);
    assert!(first.state.len() > DELTA_HEADER_LEN);
    let decoded = decode_delta_envelope(&first.state).unwrap();
    assert_eq!(decoded, delta);

    let mut value = json!({
        "schema_version": engine::world::WORLD_SCHEMA_VERSION,
        "revision": 7,
        "snapshot_meta": {"catalog_version": "old"}
    });
    engine::world::World::apply_delta_value(&mut value, &decoded).unwrap();
    assert_eq!(value["revision"], json!(8));
    assert_eq!(value["world_time_ms"], json!(123_456_i64));
    assert!(value.get("snapshot_meta").is_none());

    let stale = json!({
        "schema_version": engine::world::WORLD_SCHEMA_VERSION,
        "revision": 6
    });
    let mut stale = stale;
    assert!(engine::world::World::apply_delta_value(&mut stale, &decoded).is_err());
}

#[test]
fn delta_envelope_rejects_corruption_truncation_and_bad_revisions() {
    let delta = sample_delta(2, 3);
    let stored =
        StoredDelta::from_world_delta(&delta, engine::world::WORLD_SCHEMA_VERSION, 1_000).unwrap();
    let encoded = stored.state;

    let mut bad_magic = encoded.clone();
    bad_magic[0] ^= 0xFF;
    assert!(matches!(
        codec_err(inspect_delta(&bad_magic).unwrap_err()),
        CodecError::InvalidMagic
    ));

    assert!(matches!(
        codec_err(inspect_delta(&encoded[..DELTA_HEADER_LEN - 1]).unwrap_err()),
        CodecError::TruncatedHeader { .. }
    ));
    assert!(matches!(
        codec_err(inspect_delta(&encoded[..DELTA_HEADER_LEN]).unwrap_err()),
        CodecError::LengthMismatch { .. }
    ));

    let mut bad_checksum = encoded.clone();
    let last = bad_checksum.len() - 1;
    bad_checksum[last] ^= 0x01;
    assert!(matches!(
        codec_err(inspect_delta(&bad_checksum).unwrap_err()),
        CodecError::ChecksumMismatch { .. }
    ));

    let mut future_schema = encoded.clone();
    future_schema[12..16].copy_from_slice(&u32::MAX.to_be_bytes());
    // Recompute checksum isn't needed to observe header schema rejection.
    assert!(matches!(
        codec_err(inspect_delta(&future_schema).unwrap_err()),
        CodecError::UnsupportedSchemaVersion { .. }
    ));

    let invalid_order = WorldDelta {
        base_revision: 5,
        revision: 5,
        sets: BTreeMap::new(),
        removes: Vec::new(),
    };
    let Err(err) =
        StoredDelta::from_world_delta(&invalid_order, engine::world::WORLD_SCHEMA_VERSION, 1_000)
    else {
        panic!("equal base/revision must be rejected");
    };
    assert!(matches!(codec_err(err), CodecError::InvalidRevision(_)));

    let mut empty_sets = BTreeMap::new();
    empty_sets.insert("revision".to_string(), json!(2));
    let empty = WorldDelta {
        base_revision: 1,
        revision: 2,
        sets: empty_sets,
        removes: Vec::new(),
    };
    let stored = StoredDelta::from_world_delta(&empty, engine::world::WORLD_SCHEMA_VERSION, 1)
        .expect("empty overwrite still encodes");
    assert_eq!(stored.decoded_delta().unwrap(), empty);
    let mut base = json!({
        "schema_version": engine::world::WORLD_SCHEMA_VERSION,
        "revision": 1
    });
    engine::world::World::apply_delta_value(&mut base, &empty).unwrap();
    assert_eq!(base["revision"], json!(2));
}

#[test]
fn delta_schema_mismatch_and_invalid_apply_leave_base_untouched() {
    let mut mismatched_payload = sample_delta(1, 2);
    mismatched_payload
        .sets
        .insert("schema_version".to_string(), json!(1));
    let err = StoredDelta::from_world_delta(
        &mismatched_payload,
        engine::world::WORLD_SCHEMA_VERSION,
        1_000,
    )
    .expect_err("payload schema mismatch must be rejected");
    assert!(matches!(codec_err(err), CodecError::SchemaMismatch { .. }));

    let mut valid_payload = sample_delta(1, 2);
    valid_payload.sets.insert("revision".to_string(), json!(2));
    valid_payload.sets.insert(
        "schema_version".to_string(),
        json!(engine::world::WORLD_SCHEMA_VERSION),
    );
    let stored =
        StoredDelta::from_world_delta(&valid_payload, engine::world::WORLD_SCHEMA_VERSION, 1_000)
            .expect("matching payload schema encodes");
    assert_eq!(stored.decoded_delta().unwrap(), valid_payload);

    let mut base = json!({
        "schema_version": engine::world::WORLD_SCHEMA_VERSION,
        "revision": 2,
        "world_time_ms": 5
    });
    let untouched = base.clone();
    let bad_order = engine::world::WorldDelta {
        base_revision: 2,
        revision: 2,
        sets: sample_delta(2, 2).sets,
        removes: Vec::new(),
    };
    assert!(engine::world::World::apply_delta_value(&mut base, &bad_order).is_err());
    assert_eq!(base, untouched);
    let missing_revision = engine::world::WorldDelta {
        base_revision: 2,
        revision: 3,
        sets: std::collections::BTreeMap::new(),
        removes: Vec::new(),
    };
    assert!(engine::world::World::apply_delta_value(&mut base, &missing_revision).is_err());
    assert_eq!(base, untouched);
    let removes_revision = engine::world::WorldDelta {
        base_revision: 2,
        revision: 3,
        sets: std::collections::BTreeMap::new(),
        removes: vec!["revision".to_string()],
    };
    assert!(engine::world::World::apply_delta_value(&mut base, &removes_revision).is_err());
    assert_eq!(base, untouched);
}
