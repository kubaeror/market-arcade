//! Differential tests: new generic raw delta validation/apply vs the exact
//! pre-extraction (`validate_delta_payload_schema` + `World::apply_delta_value`)
//! rules and error messages.
//!
//! The reference helpers below are independent copies of the legacy logic
//! (no engine/persistence dependencies); every valid/invalid case asserts
//! identical results, error classifications, messages and mutated values.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use snapshot_codec::{
    CodecError, DELTA_FORMAT_VERSION, DELTA_MAGIC, RawDelta, SNAPSHOT_CODEC_ZSTD,
    SNAPSHOT_COMPRESSION_LEVEL, SchemaBounds, apply_delta_value, crc32, decode_delta_envelope,
    encode_delta_envelope, fnv1a, validate_delta_payload_schema,
};

const BOUNDS: SchemaBounds = SchemaBounds::new(1, 2);
const SCHEMA: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
enum OldClass {
    InvalidPayload,
    SchemaMismatch,
}

type OldValidationError = (OldClass, String);

fn old_validate_delta_payload_schema(
    delta: &RawDelta,
    schema_version: u32,
) -> Result<(), OldValidationError> {
    if delta.removes.iter().any(|name| name == "schema_version") {
        return Err((
            OldClass::InvalidPayload,
            "delta must not remove schema_version".to_string(),
        ));
    }
    if let Some(raw) = delta.sets.get("schema_version") {
        let payload = raw
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| {
                (
                    OldClass::InvalidPayload,
                    "delta schema_version must be a positive integer".to_string(),
                )
            })?;
        if payload != schema_version {
            return Err((
                OldClass::SchemaMismatch,
                format!("{schema_version}:{payload}"),
            ));
        }
    }
    Ok(())
}

fn new_validate_as_old(
    delta: &RawDelta,
    schema_version: u32,
) -> (Result<(), OldValidationError>, Option<String>) {
    match validate_delta_payload_schema(delta, schema_version) {
        Ok(()) => (Ok(()), None),
        Err(error) => {
            let display = error.to_string();
            let classified = match error {
                CodecError::InvalidPayload(message) => Err((OldClass::InvalidPayload, message)),
                CodecError::SchemaMismatch { header, payload } => {
                    Err((OldClass::SchemaMismatch, format!("{header}:{payload}")))
                }
                other => panic!("unexpected validation error: {other:?}"),
            };
            (classified, Some(display))
        }
    }
}

fn old_validation_display((class, detail): &OldValidationError) -> String {
    match class {
        OldClass::InvalidPayload => format!("invalid snapshot payload field: {detail}"),
        OldClass::SchemaMismatch => {
            let (header, payload) = detail.split_once(':').expect("schema detail");
            format!("snapshot schema version mismatch: header {header}, payload {payload}")
        }
    }
}

fn assert_validation_matches_old(delta: &RawDelta, schema_version: u32, label: &str) {
    let old = old_validate_delta_payload_schema(delta, schema_version);
    let (new, display) = new_validate_as_old(delta, schema_version);
    assert_eq!(new, old, "validation mismatch for {label}");
    match (&old, display) {
        (Ok(()), None) => {}
        (Err(old_error), Some(display)) => {
            assert_eq!(
                display,
                old_validation_display(old_error),
                "display for {label}"
            );
        }
        _ => panic!("display/result mismatch for {label}"),
    }
}

// Reference copy of the legacy `World::apply_delta_value` rules/messages.
fn old_apply_delta_value(value: &mut Value, delta: &RawDelta) -> Result<(), String> {
    if delta.revision <= delta.base_revision {
        return Err(format!(
            "delta revision {} must be newer than base {}",
            delta.revision, delta.base_revision
        ));
    }
    if delta.removes.iter().any(|name| name == "revision") {
        return Err("delta must not remove the revision field".to_string());
    }
    let patched_revision = delta
        .sets
        .get("revision")
        .and_then(Value::as_u64)
        .ok_or_else(|| "delta must set its integer revision field".to_string())?;
    if patched_revision != delta.revision {
        return Err(format!(
            "delta revision patch {patched_revision} disagrees with header {}",
            delta.revision
        ));
    }
    let Some(object) = value.as_object_mut() else {
        return Err("delta base snapshot is not a JSON object".to_string());
    };
    let current_revision = object.get("revision").and_then(Value::as_u64);
    if current_revision != Some(delta.base_revision) {
        return Err(format!(
            "delta base revision mismatch: snapshot has {current_revision:?}, delta expects {}",
            delta.base_revision
        ));
    }
    for name in &delta.removes {
        object.remove(name);
    }
    for (name, patch) in &delta.sets {
        object.insert(name.clone(), patch.clone());
    }
    Ok(())
}

fn assert_apply_matches_old(base: &Value, delta: &RawDelta, label: &str) -> Value {
    let mut old_value = base.clone();
    let old_result = old_apply_delta_value(&mut old_value, delta);
    let mut new_value = base.clone();
    let new_result = apply_delta_value(&mut new_value, delta).map_err(|err| err.to_string());
    assert_eq!(new_result, old_result, "apply result mismatch for {label}");
    assert_eq!(new_value, old_value, "applied value mismatch for {label}");
    if old_result.is_err() {
        assert_eq!(
            &new_value, base,
            "error must leave base untouched for {label}"
        );
    }
    new_value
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

fn fixture_value(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/fixtures/snapshots")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {name}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse {name}: {err}"))
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct OldWorldDelta {
    base_revision: u64,
    revision: u64,
    sets: BTreeMap<String, Value>,
    removes: Vec<String>,
}

fn craft_delta_envelope(
    payload: &[u8],
    schema_version: u32,
    revision: u64,
    base_revision: u64,
) -> Vec<u8> {
    let compressed = zstd::bulk::compress(payload, SNAPSHOT_COMPRESSION_LEVEL).expect("compress");
    let mut out = Vec::new();
    out.extend_from_slice(DELTA_MAGIC);
    out.extend_from_slice(&DELTA_FORMAT_VERSION.to_be_bytes());
    out.push(SNAPSHOT_CODEC_ZSTD);
    out.push(0);
    out.extend_from_slice(&schema_version.to_be_bytes());
    out.extend_from_slice(&revision.to_be_bytes());
    out.extend_from_slice(&base_revision.to_be_bytes());
    out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    out.extend_from_slice(&(compressed.len() as u64).to_be_bytes());
    out.extend_from_slice(&fnv1a(payload).to_be_bytes());
    out.extend_from_slice(&crc32(&compressed).to_be_bytes());
    out.extend_from_slice(&compressed);
    out
}

#[test]
fn raw_patch_validation_matches_old_path_for_valid_and_invalid_cases() {
    let valid = sample_delta(7, 8);
    assert_validation_matches_old(&valid, SCHEMA, "valid without schema set");

    let mut valid_with_schema = sample_delta(7, 8);
    valid_with_schema
        .sets
        .insert("schema_version".to_string(), json!(SCHEMA));
    assert_validation_matches_old(&valid_with_schema, SCHEMA, "valid schema set");
    let (old_ok, _) = new_validate_as_old(&valid_with_schema, SCHEMA);
    assert!(old_ok.is_ok());

    let mut invalid_payload_schema = sample_delta(7, 8);
    invalid_payload_schema
        .sets
        .insert("schema_version".to_string(), json!("two"));
    assert_validation_matches_old(&invalid_payload_schema, SCHEMA, "non-integer schema");
    assert_eq!(
        validate_delta_payload_schema(&invalid_payload_schema, SCHEMA).unwrap_err(),
        CodecError::InvalidPayload("delta schema_version must be a positive integer".to_string())
    );

    let mut huge_schema = sample_delta(7, 8);
    huge_schema
        .sets
        .insert("schema_version".to_string(), json!(u64::from(u32::MAX) + 1));
    assert_validation_matches_old(&huge_schema, SCHEMA, "u64 schema overflow");

    let mut negative_schema = sample_delta(7, 8);
    negative_schema
        .sets
        .insert("schema_version".to_string(), json!(-1));
    assert_validation_matches_old(&negative_schema, SCHEMA, "negative schema");
    assert_eq!(
        validate_delta_payload_schema(&negative_schema, SCHEMA).unwrap_err(),
        CodecError::InvalidPayload("delta schema_version must be a positive integer".to_string())
    );

    let mut zero_schema = sample_delta(7, 8);
    zero_schema
        .sets
        .insert("schema_version".to_string(), json!(0));
    assert_validation_matches_old(&zero_schema, SCHEMA, "zero schema");
    assert_eq!(
        validate_delta_payload_schema(&zero_schema, SCHEMA).unwrap_err(),
        CodecError::SchemaMismatch {
            header: SCHEMA,
            payload: 0,
        }
    );

    let mut mismatched_schema = sample_delta(7, 8);
    mismatched_schema
        .sets
        .insert("schema_version".to_string(), json!(1));
    assert_validation_matches_old(&mismatched_schema, SCHEMA, "schema mismatch");
    let err = validate_delta_payload_schema(&mismatched_schema, SCHEMA).unwrap_err();
    assert_eq!(
        err,
        CodecError::SchemaMismatch {
            header: SCHEMA,
            payload: 1,
        }
    );
    assert_eq!(
        err.to_string(),
        "snapshot schema version mismatch: header 2, payload 1"
    );

    let mut removes_schema = sample_delta(7, 8);
    removes_schema.removes.push("schema_version".to_string());
    assert_validation_matches_old(&removes_schema, SCHEMA, "remove schema_version");
    let err = validate_delta_payload_schema(&removes_schema, SCHEMA).unwrap_err();
    assert_eq!(
        err,
        CodecError::InvalidPayload("delta must not remove schema_version".to_string())
    );
    assert_eq!(
        err.to_string(),
        "invalid snapshot payload field: delta must not remove schema_version"
    );

    let mut removes_other = sample_delta(7, 8);
    removes_other.removes.push("snapshot_meta".to_string());
    assert_validation_matches_old(&removes_other, SCHEMA, "remove other allowed");
}

#[test]
#[allow(clippy::too_many_lines)]
fn raw_patch_apply_matches_old_path_for_valid_and_invalid_cases() {
    let base = json!({
        "schema_version": 2,
        "revision": 7,
        "world_time_ms": 1,
        "snapshot_meta": {"catalog_version": "old"},
        "untouched": ["keep", 1]
    });
    let valid = sample_delta(7, 8);
    let applied = assert_apply_matches_old(&base, &valid, "valid sample delta");
    assert_eq!(
        applied,
        json!({
            "schema_version": 2,
            "revision": 8,
            "world_time_ms": 123_456,
            "trade_journal": {"profiles": {"p_1": {"tape-1": {"note": "deterministic"}}}},
            "untouched": ["keep", 1]
        })
    );

    let mut empty_sets = BTreeMap::new();
    empty_sets.insert("revision".to_string(), json!(8));
    let empty_overwrite = RawDelta {
        base_revision: 7,
        revision: 8,
        sets: empty_sets,
        removes: Vec::new(),
    };
    assert_apply_matches_old(&base, &empty_overwrite, "overwrite-only delta");

    let invalid_cases: Vec<(&str, Value, RawDelta, &str)> = vec![
        (
            "non-newer revision equal",
            base.clone(),
            RawDelta {
                base_revision: 7,
                revision: 7,
                sets: BTreeMap::new(),
                removes: Vec::new(),
            },
            "delta revision 7 must be newer than base 7",
        ),
        (
            "non-newer revision lower",
            base.clone(),
            RawDelta {
                base_revision: 7,
                revision: 6,
                sets: BTreeMap::new(),
                removes: Vec::new(),
            },
            "delta revision 6 must be newer than base 7",
        ),
        (
            "remove revision",
            base.clone(),
            RawDelta {
                base_revision: 7,
                revision: 8,
                sets: BTreeMap::new(),
                removes: vec!["revision".to_string()],
            },
            "delta must not remove the revision field",
        ),
        (
            "missing revision set",
            base.clone(),
            RawDelta {
                base_revision: 7,
                revision: 8,
                sets: BTreeMap::new(),
                removes: Vec::new(),
            },
            "delta must set its integer revision field",
        ),
        (
            "non-integer revision set",
            base.clone(),
            RawDelta {
                base_revision: 7,
                revision: 8,
                sets: BTreeMap::from([("revision".to_string(), json!("8"))]),
                removes: Vec::new(),
            },
            "delta must set its integer revision field",
        ),
        (
            "revision patch disagrees header",
            base.clone(),
            RawDelta {
                base_revision: 7,
                revision: 8,
                sets: BTreeMap::from([("revision".to_string(), json!(9))]),
                removes: Vec::new(),
            },
            "delta revision patch 9 disagrees with header 8",
        ),
        (
            "base not object",
            json!([1, 2, 3]),
            RawDelta {
                base_revision: 7,
                revision: 8,
                sets: BTreeMap::from([("revision".to_string(), json!(8))]),
                removes: Vec::new(),
            },
            "delta base snapshot is not a JSON object",
        ),
        (
            "wrong base revision",
            base.clone(),
            RawDelta {
                base_revision: 8,
                revision: 9,
                sets: BTreeMap::from([("revision".to_string(), json!(9))]),
                removes: Vec::new(),
            },
            "delta base revision mismatch: snapshot has Some(7), delta expects 8",
        ),
        (
            "missing base revision",
            json!({"schema_version": 2}),
            RawDelta {
                base_revision: 7,
                revision: 8,
                sets: BTreeMap::from([("revision".to_string(), json!(8))]),
                removes: Vec::new(),
            },
            "delta base revision mismatch: snapshot has None, delta expects 7",
        ),
    ];
    for (label, base_value, delta, expected_message) in invalid_cases {
        let mut old_value = base_value.clone();
        let old_result = old_apply_delta_value(&mut old_value, &delta);
        assert_eq!(
            old_result.as_ref().expect_err("old case must fail"),
            expected_message,
            "reference message mismatch for {label}"
        );
        let mut new_value = base_value.clone();
        let new_error =
            apply_delta_value(&mut new_value, &delta).expect_err("new apply must fail for {label}");
        assert_eq!(
            new_error.to_string(),
            *expected_message,
            "new message mismatch for {label}"
        );
        assert_eq!(
            new_value, base_value,
            "new must leave base untouched for {label}"
        );
        assert_eq!(
            old_value, base_value,
            "old must leave base untouched for {label}"
        );
    }
}

#[test]
fn raw_patch_fixture_replay_matches_pinned_b4_1_results() {
    let fixture = fixture_value("v2_current.json");
    let fixture_delta = sample_delta(1, 2);
    let applied = assert_apply_matches_old(&fixture, &fixture_delta, "v2 fixture delta");
    let applied_bytes = serde_json::to_vec(&applied).expect("applied json");
    assert_eq!(applied_bytes.len(), 46_249);
    assert_eq!(fnv1a(&applied_bytes), 5_824_072_861_504_842_756);
    assert_eq!(applied["revision"], json!(2));
    assert_eq!(applied["world_time_ms"], json!(123_456));
    assert!(applied.get("snapshot_meta").is_none());

    let minimal = json!({
        "schema_version": 2,
        "revision": 7,
        "world_time_ms": 1,
        "snapshot_meta": {"catalog_version": "old"},
        "untouched": ["keep", 1]
    });
    let delta = sample_delta(7, 8);
    let (state, _) = encode_delta_envelope(&delta, SCHEMA).expect("encode delta");
    let decoded = decode_delta_envelope(&state, BOUNDS).expect("decode delta");
    let applied = assert_apply_matches_old(&minimal, &decoded, "decoded sample delta");
    let applied_bytes = serde_json::to_vec(&applied).expect("applied json");
    assert_eq!(
        String::from_utf8_lossy(&applied_bytes),
        "{\"revision\":8,\"schema_version\":2,\"trade_journal\":{\"profiles\":{\"p_1\":{\"tape-1\":{\"note\":\"deterministic\"}}}},\"untouched\":[\"keep\",1],\"world_time_ms\":123456}"
    );
    assert_eq!(fnv1a(&applied_bytes), 9_871_835_419_068_773_893);
}

#[test]
fn malformed_delta_payloads_match_legacy_serde_error_strings() {
    let malformed_cases: &[(&str, &[u8])] = &[
        ("truncated json", br#"{"base_revision":2,"revision":3,"#),
        (
            "sets wrong type",
            br#"{"base_revision":2,"revision":3,"sets":[],"removes":[]}"#,
        ),
        (
            "removes wrong type",
            br#"{"base_revision":2,"revision":3,"sets":{},"removes":7}"#,
        ),
        (
            "missing base_revision",
            br#"{"revision":3,"sets":{},"removes":[]}"#,
        ),
        (
            "missing revision",
            br#"{"base_revision":2,"sets":{},"removes":[]}"#,
        ),
        (
            "missing sets",
            br#"{"base_revision":2,"revision":3,"removes":[]}"#,
        ),
        (
            "missing removes",
            br#"{"base_revision":2,"revision":3,"sets":{}}"#,
        ),
    ];
    for (label, payload) in malformed_cases {
        let old_error =
            serde_json::from_slice::<OldWorldDelta>(payload).expect_err("legacy parse must fail");
        let crafted = craft_delta_envelope(payload, SCHEMA, 3, 2);
        let new_error =
            decode_delta_envelope(&crafted, BOUNDS).expect_err("generic decode must fail");
        match new_error {
            CodecError::InvalidJson(message) => {
                assert_eq!(message, old_error.to_string(), "error string for {label}");
            }
            other => panic!("case {label}: expected InvalidJson, got {other:?}"),
        }
    }

    // Structurally valid JSON with mismatched header fields/revisions.
    let payload_schema_mismatch =
        br#"{"base_revision":2,"revision":3,"sets":{"revision":3,"schema_version":1},"removes":[]}"#;
    let crafted = craft_delta_envelope(payload_schema_mismatch, SCHEMA, 3, 2);
    assert_eq!(
        decode_delta_envelope(&crafted, BOUNDS).expect_err("schema mismatch"),
        CodecError::SchemaMismatch {
            header: 2,
            payload: 1,
        }
    );

    let payload_base_mismatch =
        br#"{"base_revision":1,"revision":3,"sets":{"revision":3},"removes":[]}"#;
    let crafted = craft_delta_envelope(payload_base_mismatch, SCHEMA, 3, 2);
    assert_eq!(
        decode_delta_envelope(&crafted, BOUNDS).expect_err("base mismatch"),
        CodecError::RevisionMismatch {
            header: 3,
            payload: 3,
        }
    );
}
