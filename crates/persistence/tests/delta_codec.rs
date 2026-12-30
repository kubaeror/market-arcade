//! T47 delta journal envelope codec tests: generic raw-value deterministic
//! encoding, strict validation and corruption errors. WorldDelta/World apply
//! tests moved to `crates/engine/tests/snapshot_codec_parity.rs` in B4-3a.

use std::collections::BTreeMap;

use engine::world::WORLD_SCHEMA_VERSION;
use persistence::delta::{
    DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, StoredDelta, inspect_delta,
};
use persistence::{CodecError, StoreError};
use serde_json::{Value, json};
use snapshot_codec::{
    RawDelta, SchemaBounds, apply_delta_value, decode_delta_envelope, encode_delta_envelope,
};

fn schema_bounds() -> SchemaBounds {
    SchemaBounds::new(1, WORLD_SCHEMA_VERSION)
}

fn sample_delta(base: u64, revision: u64) -> RawDelta {
    let mut sets = BTreeMap::new();
    sets.insert("revision".to_string(), json!(revision));
    sets.insert("world_time_ms".to_string(), json!(123_456_i64));
    sets.insert(
        "trade_journal".to_string(),
        json!({"profiles": {"p_1": {"tape-1": {"note": "deterministic"}}}}),
    );
    RawDelta {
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
    let (first, meta) =
        encode_delta_envelope(&delta, WORLD_SCHEMA_VERSION).expect("encode raw delta");
    let (second, _) =
        encode_delta_envelope(&delta, WORLD_SCHEMA_VERSION).expect("encode raw delta again");
    assert_eq!(first, second, "envelope bytes must be deterministic");
    let stored = StoredDelta::from_encoded(first.clone(), 1_000, Some(WORLD_SCHEMA_VERSION))
        .expect("stored raw delta");
    assert_eq!(stored.base_revision, 7);
    assert_eq!(stored.revision, 8);
    assert!(stored.uncompressed_bytes > 0);
    assert!(stored.stored_bytes() > 0);
    assert!(stored.stored_bytes() <= stored.uncompressed_bytes + DELTA_HEADER_LEN as u64);
    let inspected = inspect_delta(&first).unwrap();
    assert_eq!(inspected.format_version, DELTA_FORMAT_VERSION);
    assert_eq!(inspected.base_revision, 7);
    assert_eq!(inspected.revision, 8);
    assert_eq!(inspected.fingerprint, stored.fingerprint);
    assert_eq!(inspected.checksum, stored.checksum);
    assert_eq!(inspected, meta);
    assert_eq!(&first[..8], DELTA_MAGIC);
    assert!(first.len() > DELTA_HEADER_LEN);
    let decoded = decode_delta_envelope(&first, schema_bounds()).unwrap();
    assert_eq!(decoded, delta);

    let mut value = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 7,
        "snapshot_meta": {"catalog_version": "old"}
    });
    apply_delta_value(&mut value, &decoded).unwrap();
    assert_eq!(value["revision"], json!(8));
    assert_eq!(value["world_time_ms"], json!(123_456_i64));
    assert!(value.get("snapshot_meta").is_none());

    let stale = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 6
    });
    let mut stale = stale;
    assert!(apply_delta_value(&mut stale, &decoded).is_err());
}

#[test]
fn delta_envelope_rejects_corruption_truncation_and_bad_revisions() {
    let delta = sample_delta(2, 3);
    let (encoded, _) =
        encode_delta_envelope(&delta, WORLD_SCHEMA_VERSION).expect("encode raw delta");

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

    let invalid_order = RawDelta {
        base_revision: 5,
        revision: 5,
        sets: BTreeMap::new(),
        removes: Vec::new(),
    };
    let Err(err) = encode_delta_envelope(&invalid_order, WORLD_SCHEMA_VERSION) else {
        panic!("equal base/revision must be rejected");
    };
    assert!(matches!(err, CodecError::InvalidRevision(_)));

    let mut empty_sets = BTreeMap::new();
    empty_sets.insert("revision".to_string(), json!(2));
    let empty = RawDelta {
        base_revision: 1,
        revision: 2,
        sets: empty_sets,
        removes: Vec::new(),
    };
    let (stored, _) =
        encode_delta_envelope(&empty, WORLD_SCHEMA_VERSION).expect("empty overwrite still encodes");
    assert_eq!(
        decode_delta_envelope(&stored, schema_bounds()).unwrap(),
        empty
    );
    let mut base = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 1
    });
    apply_delta_value(&mut base, &empty).unwrap();
    assert_eq!(base["revision"], json!(2));
}

#[test]
fn delta_schema_mismatch_and_invalid_apply_leave_base_untouched() {
    let mut mismatched_payload = sample_delta(1, 2);
    mismatched_payload
        .sets
        .insert("schema_version".to_string(), json!(1));
    let err = encode_delta_envelope(&mismatched_payload, WORLD_SCHEMA_VERSION)
        .expect_err("payload schema mismatch must be rejected");
    assert!(matches!(err, CodecError::SchemaMismatch { .. }));

    let mut valid_payload = sample_delta(1, 2);
    valid_payload.sets.insert("revision".to_string(), json!(2));
    valid_payload
        .sets
        .insert("schema_version".to_string(), json!(WORLD_SCHEMA_VERSION));
    let (encoded, _) = encode_delta_envelope(&valid_payload, WORLD_SCHEMA_VERSION)
        .expect("matching payload schema encodes");
    assert_eq!(
        decode_delta_envelope(&encoded, schema_bounds()).unwrap(),
        valid_payload
    );

    let mut base: Value = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 2,
        "world_time_ms": 5
    });
    let untouched = base.clone();
    let bad_order = RawDelta {
        base_revision: 2,
        revision: 2,
        sets: sample_delta(2, 2).sets,
        removes: Vec::new(),
    };
    assert!(apply_delta_value(&mut base, &bad_order).is_err());
    assert_eq!(base, untouched);
    let missing_revision = RawDelta {
        base_revision: 2,
        revision: 3,
        sets: BTreeMap::new(),
        removes: Vec::new(),
    };
    assert!(apply_delta_value(&mut base, &missing_revision).is_err());
    assert_eq!(base, untouched);
    let removes_revision = RawDelta {
        base_revision: 2,
        revision: 3,
        sets: BTreeMap::new(),
        removes: vec!["revision".to_string()],
    };
    assert!(apply_delta_value(&mut base, &removes_revision).is_err());
    assert_eq!(base, untouched);
}
