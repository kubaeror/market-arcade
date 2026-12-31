//! B4-2 persistence-boundary differential/parity tests.
//!
//! Verifies the persistence wrappers delegating to `snapshot-codec` preserve
//! the legacy engine/delta path behavior, schema bounds errors and journal
//! replay results byte-for-byte.

use std::collections::BTreeMap;
use std::path::Path;

use engine::snapshot::decode_world_delta;
use engine::world::{OLDEST_SUPPORTED_SCHEMA_VERSION, WORLD_SCHEMA_VERSION, World, WorldDelta};
use persistence::delta::{DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, StoredDelta};
use persistence::{CodecError, StoreError};
use runtime::snapshot::{
    apply_delta_to_value, decode_snapshot_value, decoded_delta as decoded_stored_delta,
    encode_snapshot_value, inspect_delta, inspect_snapshot, inspect_snapshot_header,
    stored_delta_from_world_delta, stored_world_from_value,
};
use serde_json::{Value, json};

fn fixture_value(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/fixtures/snapshots")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {name}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse {name}: {err}"))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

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
fn persistence_apply_matches_engine_legacy_apply_and_journal_errors() {
    let fixture = fixture_value("v2_current.json");
    let delta = sample_delta(1, 2);

    let mut legacy = fixture.clone();
    World::apply_delta_value(&mut legacy, &delta).expect("legacy engine apply");
    let mut delegated = fixture.clone();
    apply_delta_to_value(&mut delegated, &delta).expect("persistence delegated apply");
    assert_eq!(delegated, legacy);

    let mut base = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 7,
        "world_time_ms": 1,
        "snapshot_meta": {"catalog_version": "old"},
        "untouched": ["keep", 1]
    });
    let sample = sample_delta(7, 8);
    let mut legacy_base = base.clone();
    World::apply_delta_value(&mut legacy_base, &sample).expect("legacy apply sample");
    apply_delta_to_value(&mut base, &sample).expect("persistence apply sample");
    assert_eq!(base, legacy_base);
    let applied_bytes = serde_json::to_vec(&base).expect("applied json");
    assert_eq!(applied_bytes.len(), 152);
    assert_eq!(fnv1a(&applied_bytes), 9_871_835_419_068_773_893);

    let invalid_cases = [
        (
            json!({
                "schema_version": WORLD_SCHEMA_VERSION,
                "revision": 6,
                "world_time_ms": 5
            }),
            sample_delta(7, 8),
            "snapshot error: delta base revision mismatch: snapshot has Some(6), delta expects 7",
        ),
        (
            json!({"schema_version": WORLD_SCHEMA_VERSION, "revision": 7}),
            WorldDelta {
                base_revision: 7,
                revision: 7,
                sets: BTreeMap::new(),
                removes: Vec::new(),
            },
            "snapshot error: delta revision 7 must be newer than base 7",
        ),
        (
            json!({"schema_version": WORLD_SCHEMA_VERSION, "revision": 7}),
            WorldDelta {
                base_revision: 7,
                revision: 8,
                sets: BTreeMap::from([("revision".to_string(), json!(8))]),
                removes: vec!["revision".to_string()],
            },
            "snapshot error: delta must not remove the revision field",
        ),
    ];
    for (base_value, delta, expected_message) in invalid_cases {
        let mut legacy_value = base_value.clone();
        let legacy_message = World::apply_delta_value(&mut legacy_value, &delta)
            .expect_err("legacy apply must fail")
            .to_string();
        assert_eq!(legacy_message, expected_message);
        assert_eq!(legacy_value, base_value);

        let mut delegated_value = base_value.clone();
        let err = apply_delta_to_value(&mut delegated_value, &delta)
            .expect_err("persistence apply must fail");
        match err {
            StoreError::Journal(message) => assert_eq!(message, expected_message),
            other => panic!("expected StoreError::Journal, got {other:?}"),
        }
        assert_eq!(delegated_value, base_value);
    }
}

#[test]
fn journal_replay_equivalent_fixture_matches_pinned_b4_1_results() {
    let value = fixture_value("v2_current.json");
    let stored_world =
        stored_world_from_value(value.clone(), 1_700_000_000_000).expect("stored golden snapshot");
    let decoded_snapshot =
        decode_snapshot_value(&stored_world.state).expect("decode through persistence");
    assert_eq!(decoded_snapshot, value);
    assert_eq!(
        encode_snapshot_value(&decoded_snapshot).expect("re-encode through persistence"),
        stored_world.state
    );
    let bounds =
        snapshot_codec::SchemaBounds::new(OLDEST_SUPPORTED_SCHEMA_VERSION, WORLD_SCHEMA_VERSION);
    let generic_meta =
        snapshot_codec::inspect_snapshot(&stored_world.state, bounds).expect("generic inspect");
    assert_eq!(
        generic_meta,
        inspect_snapshot(&stored_world.state).expect("persistence inspect")
    );
    assert_eq!(
        generic_meta,
        inspect_snapshot_header(&stored_world.state[..persistence::SNAPSHOT_HEADER_LEN])
            .expect("persistence header inspect")
    );

    let delta = sample_delta(1, 2);
    let stored_delta =
        stored_delta_from_world_delta(&delta, WORLD_SCHEMA_VERSION, 1_000).expect("stored delta");
    assert_eq!(stored_delta.uncompressed_bytes, 178);
    assert_eq!(stored_delta.fingerprint, 9_642_861_253_763_772_193);
    let delta_meta = inspect_delta(&stored_delta.state).expect("inspect delta meta");
    assert_eq!(delta_meta.format_version, DELTA_FORMAT_VERSION);
    assert_eq!(
        stored_delta.state.len(),
        DELTA_HEADER_LEN
            + usize::try_from(delta_meta.compressed_len).expect("compressed len fits usize")
    );

    let decoded_delta = decode_world_delta(&stored_delta.state).expect("decode delta");
    assert_eq!(decoded_delta, delta);
    assert_eq!(
        decoded_stored_delta(&stored_delta).expect("stored decode"),
        delta
    );
    let mut applied = decoded_snapshot;
    apply_delta_to_value(&mut applied, &decoded_delta).expect("apply persisted delta");
    let applied_bytes = serde_json::to_vec(&applied).expect("applied json");
    assert_eq!(applied_bytes.len(), 46_249);
    assert_eq!(fnv1a(&applied_bytes), 5_824_072_861_504_842_756);
    assert_eq!(applied["revision"], json!(2));
    assert_eq!(applied["world_time_ms"], json!(123_456));
    assert!(applied.get("snapshot_meta").is_none());
}

#[test]
fn schema_bounds_and_schema_mismatch_parity_match_existing_expectations() {
    // Equivalent of api_snapshot_migrations.rs:126-128: future snapshot schema
    // is reported as persistence::CodecError::UnsupportedSchemaVersion { found, .. }.
    let mut future = fixture_value("v2_current.json");
    future["schema_version"] = json!(99);
    let encoded = encode_snapshot_value(&future).expect("encode future schema allowed");
    for err in [
        inspect_snapshot(&encoded).expect_err("future inspect"),
        decode_snapshot_value(&encoded).expect_err("future decode"),
    ] {
        match err {
            StoreError::SnapshotCodec(CodecError::UnsupportedSchemaVersion {
                found,
                minimum,
                maximum,
            }) => {
                assert_eq!(found, 99);
                assert_eq!(minimum, OLDEST_SUPPORTED_SCHEMA_VERSION);
                assert_eq!(maximum, WORLD_SCHEMA_VERSION);
            }
            other => panic!("unexpected future schema error: {other:?}"),
        }
        assert!(
            codec_err(err)
                .to_string()
                .contains("unsupported snapshot schema version 99")
        );
    }
    assert_eq!(
        codec_err(inspect_snapshot(&encoded).expect_err("future inspect")),
        CodecError::UnsupportedSchemaVersion {
            found: 99,
            minimum: OLDEST_SUPPORTED_SCHEMA_VERSION,
            maximum: WORLD_SCHEMA_VERSION,
        }
    );

    // Equivalent of postgres_store.rs:152-154: a delta encoded with a
    // different schema is rejected as CodecError::SchemaMismatch.
    let other_schema = OLDEST_SUPPORTED_SCHEMA_VERSION;
    if other_schema != WORLD_SCHEMA_VERSION {
        let mismatched = stored_delta_from_world_delta(&sample_delta(1, 2), other_schema, 1_000)
            .expect("mixed-schema envelope encodes");
        let err =
            StoredDelta::from_encoded(mismatched.state.clone(), 1_000, Some(WORLD_SCHEMA_VERSION))
                .expect_err("mixed schema row rejected");
        match codec_err(err) {
            CodecError::SchemaMismatch { header, payload } => {
                assert_eq!(header, other_schema);
                assert_eq!(payload, WORLD_SCHEMA_VERSION);
            }
            other => panic!("unexpected schema mismatch error: {other:?}"),
        }
        let meta = inspect_delta(&mismatched.state).expect("inspect mixed schema delta");
        assert_eq!(meta.schema_version, other_schema);
        let err = snapshot_codec::inspect_delta(
            &mismatched.state,
            snapshot_codec::SchemaBounds::new(WORLD_SCHEMA_VERSION, WORLD_SCHEMA_VERSION),
        )
        .expect_err("generic bounds reject old schema");
        assert_eq!(
            err,
            CodecError::UnsupportedSchemaVersion {
                found: other_schema,
                minimum: WORLD_SCHEMA_VERSION,
                maximum: WORLD_SCHEMA_VERSION,
            }
        );
    }

    // Future delta header schema is reported with engine bounds by persistence.
    let delta = stored_delta_from_world_delta(&sample_delta(1, 2), WORLD_SCHEMA_VERSION, 1_000)
        .expect("delta");
    let mut future_delta = delta.state.clone();
    future_delta[12..16].copy_from_slice(&99_u32.to_be_bytes());
    let err = inspect_delta(&future_delta).expect_err("future delta schema");
    assert_eq!(
        codec_err(err),
        CodecError::UnsupportedSchemaVersion {
            found: 99,
            minimum: OLDEST_SUPPORTED_SCHEMA_VERSION,
            maximum: WORLD_SCHEMA_VERSION,
        }
    );
}
