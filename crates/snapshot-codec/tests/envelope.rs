//! Pure snapshot/delta envelope tests pinned to the B4-1 golden literals.
//!
//! These tests use only raw JSON values and synthetic deltas (no engine or
//! persistence types) and compare against the hardcoded characterization
//! literals frozen before the B4 extraction.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};
use snapshot_codec::{
    CodecError, DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, DeltaEnvelopeMeta,
    MAX_SNAPSHOT_UNCOMPRESSED_BYTES, RawDelta, SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL,
    SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN, SNAPSHOT_MAGIC, SchemaBounds,
    SnapshotEnvelopeMeta, apply_delta_value, canonical_json, crc32, decode_delta_envelope,
    decode_snapshot_value, encode_delta_envelope, encode_snapshot_value, fnv1a, inspect_delta,
    inspect_snapshot, inspect_snapshot_header, snapshot_within_size_target,
};

const BOUNDS: SchemaBounds = SchemaBounds::new(1, 2);

// --- Snapshot golden literals (v2_current.json) ---

const SNAPSHOT_REVISION: u64 = 1;
const SNAPSHOT_SCHEMA_VERSION: u32 = 2;
const SNAPSHOT_UNCOMPRESSED_BYTES: u64 = 46_458;
const SNAPSHOT_FINGERPRINT: u64 = 0xef87_f345_b09f_5615;
const SNAPSHOT_ENVELOPE_LEN: usize = 14_625;
const SNAPSHOT_COMPRESSED_LEN: u64 = 14_573;
const SNAPSHOT_CHECKSUM: u32 = 0xd86c_b83f;
const SNAPSHOT_ENVELOPE_FNV: u64 = 14_340_677_643_215_844_532;
const SNAPSHOT_ENVELOPE_CRC: u32 = 1_936_266_862;
const SNAPSHOT_HEADER_HEX: &str = "56373330534e415000010100000000020000000000000001000000000000b57a00000000000038edef87f345b09f5615d86cb83f";
const SNAPSHOT_PAYLOAD_PREFIX_HEX: &str =
    "28b52ffd607ab41dc701ea7c5e693d506992e6303333333393f03393945c8bcd";
const SNAPSHOT_ENVELOPE_SUFFIX_HEX: &str =
    "56ab1b952d545db1ab8200a45e2f6481d95db8bc95c1c08c7fe6e53f030dc40e";
const SNAPSHOT_UNCOMPRESSED_PREFIX: &str =
    "{\"active_session\":null,\"active_trade_lock_multiplier_bps\":10000,";
const SNAPSHOT_UNCOMPRESSED_SUFFIX: &str =
    "l_id\":1,\"signals\":[]},\"wires\":[]},\"world_time_ms\":1000000000000}";

// --- Delta golden literals (sample_delta(7, 8)) ---

const DELTA_BASE_REVISION: u64 = 7;
const DELTA_REVISION: u64 = 8;
const DELTA_UNCOMPRESSED_BYTES: u64 = 178;
const DELTA_FINGERPRINT: u64 = 0xc4d4_0f7c_4f11_0bbf;
const DELTA_COMPRESSED_LEN: u64 = 139;
const DELTA_CHECKSUM: u32 = 0x2168_b134;
const DELTA_ENVELOPE_LEN: usize = 199;
const DELTA_ENVELOPE_FNV: u64 = 8_390_649_145_549_732_584;
const DELTA_ENVELOPE_CRC: u32 = 4_217_953_365;
const DELTA_HEADER_HEX: &str = "56373330444c544100010100000000020000000000000008000000000000000700000000000000b2000000000000008bc4d40f7c4f110bbf2168b134";
const DELTA_PAYLOAD_PREFIX_HEX: &str =
    "28b52ffd20b215040002891c1d6055da066e19366bad8574c8edcbaa11370c53";
const DELTA_ENVELOPE_SUFFIX_HEX: &str =
    "046db33b37f20de2e670579a9c0bee41468bb304002d9268ea1a386507f06402";
const DELTA_UNCOMPRESSED_JSON: &str = "{\"base_revision\":7,\"revision\":8,\"sets\":{\"revision\":8,\"trade_journal\":{\"profiles\":{\"p_1\":{\"tape-1\":{\"note\":\"deterministic\"}}}},\"world_time_ms\":123456},\"removes\":[\"snapshot_meta\"]}";
const DELTA_APPLIED_MINIMAL_JSON: &str = "{\"revision\":8,\"schema_version\":2,\"trade_journal\":{\"profiles\":{\"p_1\":{\"tape-1\":{\"note\":\"deterministic\"}}}},\"untouched\":[\"keep\",1],\"world_time_ms\":123456}";
const DELTA_APPLIED_MINIMAL_FINGERPRINT: u64 = 9_871_835_419_068_773_893;
const DELTA_FIXTURE_UNCOMPRESSED_LEN: usize = 178;
const DELTA_FIXTURE_FINGERPRINT: u64 = 9_642_861_253_763_772_193;
const DELTA_FIXTURE_APPLIED_LEN: usize = 46_249;
const DELTA_FIXTURE_APPLIED_FINGERPRINT: u64 = 5_824_072_861_504_842_756;

fn fixture_value(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/fixtures/snapshots")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {name}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse {name}: {err}"))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(out, "{byte:02x}").expect("hex write");
    }
    out
}

fn slice_hex(bytes: &[u8], start: usize, len: usize) -> String {
    hex(&bytes[start..start + len])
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

fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

fn put_u64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_be_bytes());
}

fn craft_snapshot_envelope(
    payload: &[u8],
    compressed_override: Option<&[u8]>,
    schema_version: u32,
    revision: u64,
    fingerprint: u64,
) -> Vec<u8> {
    let compressed = match compressed_override {
        Some(bytes) => bytes.to_vec(),
        None => zstd::bulk::compress(payload, SNAPSHOT_COMPRESSION_LEVEL).expect("compress"),
    };
    let mut out = Vec::new();
    out.extend_from_slice(SNAPSHOT_MAGIC);
    out.extend_from_slice(&SNAPSHOT_FORMAT_VERSION.to_be_bytes());
    out.push(SNAPSHOT_CODEC_ZSTD);
    out.push(0);
    out.extend_from_slice(&schema_version.to_be_bytes());
    out.extend_from_slice(&revision.to_be_bytes());
    out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    out.extend_from_slice(&(compressed.len() as u64).to_be_bytes());
    out.extend_from_slice(&fingerprint.to_be_bytes());
    out.extend_from_slice(&crc32(&compressed).to_be_bytes());
    out.extend_from_slice(&compressed);
    out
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
#[allow(clippy::too_many_lines)]
fn golden_snapshot_envelope_matches_b4_1_literals() {
    let value = fixture_value("v2_current.json");
    assert_eq!(value["schema_version"], json!(SNAPSHOT_SCHEMA_VERSION));
    assert_eq!(value["revision"], json!(SNAPSHOT_REVISION));

    let encoded = encode_snapshot_value(&value, BOUNDS).expect("encode golden");
    assert_eq!(encoded.len(), SNAPSHOT_ENVELOPE_LEN);
    assert_eq!(
        encoded.len(),
        SNAPSHOT_HEADER_LEN
            + usize::try_from(SNAPSHOT_COMPRESSED_LEN).expect("compressed len fits usize")
    );
    assert!(snapshot_within_size_target(&encoded));

    let expected_meta = SnapshotEnvelopeMeta {
        format_version: SNAPSHOT_FORMAT_VERSION,
        codec: SNAPSHOT_CODEC_ZSTD,
        flags: 0,
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        revision: SNAPSHOT_REVISION,
        uncompressed_len: SNAPSHOT_UNCOMPRESSED_BYTES,
        compressed_len: SNAPSHOT_COMPRESSED_LEN,
        fingerprint: SNAPSHOT_FINGERPRINT,
        checksum: SNAPSHOT_CHECKSUM,
    };
    assert_eq!(
        inspect_snapshot(&encoded, BOUNDS).expect("inspect"),
        expected_meta
    );
    assert_eq!(
        inspect_snapshot_header(&encoded[..SNAPSHOT_HEADER_LEN], BOUNDS).expect("inspect header"),
        expected_meta
    );

    assert_eq!(
        slice_hex(&encoded, 0, SNAPSHOT_HEADER_LEN),
        SNAPSHOT_HEADER_HEX
    );
    assert_eq!(
        slice_hex(&encoded, SNAPSHOT_HEADER_LEN, 32),
        SNAPSHOT_PAYLOAD_PREFIX_HEX
    );
    assert_eq!(
        slice_hex(&encoded, encoded.len() - 32, 32),
        SNAPSHOT_ENVELOPE_SUFFIX_HEX
    );
    assert_eq!(fnv1a(&encoded), SNAPSHOT_ENVELOPE_FNV);
    assert_eq!(crc32(&encoded), SNAPSHOT_ENVELOPE_CRC);

    let uncompressed = serde_json::to_vec(&value).expect("canonical fixture bytes");
    assert_eq!(uncompressed.len() as u64, SNAPSHOT_UNCOMPRESSED_BYTES);
    assert_eq!(fnv1a(&uncompressed), SNAPSHOT_FINGERPRINT);
    assert_eq!(
        canonical_json(&value).expect("canonical json"),
        uncompressed
    );
    assert_eq!(
        String::from_utf8_lossy(&uncompressed[..64]),
        SNAPSHOT_UNCOMPRESSED_PREFIX
    );
    assert_eq!(
        String::from_utf8_lossy(&uncompressed[uncompressed.len() - 64..]),
        SNAPSHOT_UNCOMPRESSED_SUFFIX
    );

    assert_eq!(
        decode_snapshot_value(&encoded, BOUNDS).expect("decode"),
        value
    );
    assert_eq!(
        encode_snapshot_value(&value, BOUNDS).expect("re-encode"),
        encoded
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn golden_delta_envelope_and_applied_snapshot_match_b4_1_literals() {
    let delta = sample_delta(DELTA_BASE_REVISION, DELTA_REVISION);
    let (state, meta) = encode_delta_envelope(&delta, SNAPSHOT_SCHEMA_VERSION).expect("encode");
    assert_eq!(state.len(), DELTA_ENVELOPE_LEN);
    assert_eq!(
        state.len(),
        DELTA_HEADER_LEN
            + usize::try_from(DELTA_COMPRESSED_LEN).expect("compressed len fits usize")
    );
    assert_eq!(meta.uncompressed_len, DELTA_UNCOMPRESSED_BYTES);
    assert_eq!(meta.compressed_len, DELTA_COMPRESSED_LEN);
    assert_eq!(meta.fingerprint, DELTA_FINGERPRINT);
    assert_eq!(meta.checksum, DELTA_CHECKSUM);
    let expected_meta = DeltaEnvelopeMeta {
        format_version: DELTA_FORMAT_VERSION,
        codec: SNAPSHOT_CODEC_ZSTD,
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        revision: DELTA_REVISION,
        base_revision: DELTA_BASE_REVISION,
        uncompressed_len: DELTA_UNCOMPRESSED_BYTES,
        compressed_len: DELTA_COMPRESSED_LEN,
        fingerprint: DELTA_FINGERPRINT,
        checksum: DELTA_CHECKSUM,
    };
    assert_eq!(
        inspect_delta(&state, BOUNDS).expect("inspect delta"),
        expected_meta
    );
    assert_eq!(&state[..8], DELTA_MAGIC);
    assert_eq!(slice_hex(&state, 0, DELTA_HEADER_LEN), DELTA_HEADER_HEX);
    assert_eq!(
        slice_hex(&state, DELTA_HEADER_LEN, 32),
        DELTA_PAYLOAD_PREFIX_HEX
    );
    assert_eq!(
        slice_hex(&state, state.len() - 32, 32),
        DELTA_ENVELOPE_SUFFIX_HEX
    );
    assert_eq!(fnv1a(&state), DELTA_ENVELOPE_FNV);
    assert_eq!(crc32(&state), DELTA_ENVELOPE_CRC);

    let uncompressed = serde_json::to_vec(&delta).expect("delta json");
    assert_eq!(
        String::from_utf8_lossy(&uncompressed),
        DELTA_UNCOMPRESSED_JSON
    );
    assert_eq!(uncompressed.len() as u64, DELTA_UNCOMPRESSED_BYTES);
    assert_eq!(fnv1a(&uncompressed), DELTA_FINGERPRINT);
    assert_eq!(
        decode_delta_envelope(&state, BOUNDS).expect("decode"),
        delta
    );

    let mut applied = json!({
        "schema_version": SNAPSHOT_SCHEMA_VERSION,
        "revision": DELTA_BASE_REVISION,
        "world_time_ms": 1,
        "snapshot_meta": {"catalog_version": "old"},
        "untouched": ["keep", 1]
    });
    apply_delta_value(&mut applied, &delta).expect("apply golden delta");
    let applied_bytes = serde_json::to_vec(&applied).expect("applied json");
    assert_eq!(
        String::from_utf8_lossy(&applied_bytes),
        DELTA_APPLIED_MINIMAL_JSON
    );
    assert_eq!(fnv1a(&applied_bytes), DELTA_APPLIED_MINIMAL_FINGERPRINT);
    assert_eq!(
        applied,
        json!({
            "schema_version": SNAPSHOT_SCHEMA_VERSION,
            "revision": DELTA_REVISION,
            "world_time_ms": 123_456,
            "trade_journal": {"profiles": {"p_1": {"tape-1": {"note": "deterministic"}}}},
            "untouched": ["keep", 1]
        })
    );
    assert!(applied.get("snapshot_meta").is_none());

    let mut fixture_applied = fixture_value("v2_current.json");
    let fixture_delta = sample_delta(SNAPSHOT_REVISION, SNAPSHOT_REVISION + 1);
    let fixture_delta_json = serde_json::to_vec(&fixture_delta).expect("fixture delta json");
    assert_eq!(fixture_delta_json.len(), DELTA_FIXTURE_UNCOMPRESSED_LEN);
    assert_eq!(fnv1a(&fixture_delta_json), DELTA_FIXTURE_FINGERPRINT);
    apply_delta_value(&mut fixture_applied, &fixture_delta).expect("apply fixture delta");
    let fixture_applied_bytes = serde_json::to_vec(&fixture_applied).expect("fixture applied json");
    assert_eq!(fixture_applied_bytes.len(), DELTA_FIXTURE_APPLIED_LEN);
    assert_eq!(
        fnv1a(&fixture_applied_bytes),
        DELTA_FIXTURE_APPLIED_FINGERPRINT
    );
    assert_eq!(fixture_applied["revision"], json!(SNAPSHOT_REVISION + 1));
    assert_eq!(fixture_applied["world_time_ms"], json!(123_456));
    assert!(fixture_applied.get("snapshot_meta").is_none());
}

#[test]
#[allow(clippy::too_many_lines)]
fn schema_bounds_are_passed_through_and_pinned() {
    let value = json!({"schema_version": 2, "revision": 1, "payload": "x"});
    let encoded = encode_snapshot_value(&value, BOUNDS).expect("encode");
    assert!(inspect_snapshot(&encoded, BOUNDS).is_ok());
    assert_eq!(
        inspect_snapshot(&encoded, SchemaBounds::new(3, 5)).expect_err("too old"),
        CodecError::UnsupportedSchemaVersion {
            found: 2,
            minimum: 3,
            maximum: 5,
        }
    );
    assert_eq!(
        inspect_snapshot(&encoded, SchemaBounds::new(1, 1)).expect_err("too new"),
        CodecError::UnsupportedSchemaVersion {
            found: 2,
            minimum: 1,
            maximum: 1,
        }
    );
    assert_eq!(
        inspect_snapshot_header(&encoded[..SNAPSHOT_HEADER_LEN], SchemaBounds::new(3, 5))
            .expect_err("too old header"),
        CodecError::UnsupportedSchemaVersion {
            found: 2,
            minimum: 3,
            maximum: 5,
        }
    );
    assert_eq!(
        decode_snapshot_value(&encoded, SchemaBounds::new(3, 5)).expect_err("too old decode"),
        CodecError::UnsupportedSchemaVersion {
            found: 2,
            minimum: 3,
            maximum: 5,
        }
    );

    // Future schema rejection matches api_snapshot_migrations.rs:126-128 expectations.
    let mut future = encoded.clone();
    put_u32(&mut future, 12, 99);
    for error in [
        inspect_snapshot(&future, BOUNDS).expect_err("future inspect"),
        inspect_snapshot_header(&future[..SNAPSHOT_HEADER_LEN], BOUNDS).expect_err("future header"),
        decode_snapshot_value(&future, BOUNDS).expect_err("future decode"),
    ] {
        assert_eq!(
            error,
            CodecError::UnsupportedSchemaVersion {
                found: 99,
                minimum: 1,
                maximum: 2,
            }
        );
        assert_eq!(
            error.to_string(),
            "unsupported snapshot schema version 99 (supported 1..=2)"
        );
    }

    // Header zero-schema behavior differs between inspect_snapshot (range
    // error) and inspect_snapshot_header (positive schema error), preserved
    // from the legacy implementation.
    let mut zero_schema = encoded.clone();
    put_u32(&mut zero_schema, 12, 0);
    assert_eq!(
        inspect_snapshot(&zero_schema, BOUNDS).expect_err("zero schema"),
        CodecError::UnsupportedSchemaVersion {
            found: 0,
            minimum: 1,
            maximum: 2,
        }
    );
    assert_eq!(
        inspect_snapshot_header(&zero_schema[..SNAPSHOT_HEADER_LEN], BOUNDS)
            .expect_err("zero header schema"),
        CodecError::InvalidSchemaVersion("snapshot schema version must be positive".to_string())
    );

    // Missing schema_version defaults to the newest bound (bounds.max).
    let no_schema = json!({"revision": 1, "payload": "x"});
    let defaulted = encode_snapshot_value(&no_schema, SchemaBounds::new(1, 2)).expect("default");
    assert_eq!(
        inspect_snapshot(&defaulted, BOUNDS)
            .expect("inspect default")
            .schema_version,
        2
    );
    let custom_default =
        encode_snapshot_value(&no_schema, SchemaBounds::new(2, 4)).expect("custom default");
    assert_eq!(
        inspect_snapshot(&custom_default, SchemaBounds::new(2, 4))
            .expect("inspect custom default")
            .schema_version,
        4
    );
    assert_eq!(
        decode_snapshot_value(&custom_default, SchemaBounds::new(2, 4))
            .expect("decode custom default"),
        no_schema
    );

    // Delta schema bounds are applied identically.
    let delta = sample_delta(1, 2);
    let (delta_state, _) = encode_delta_envelope(&delta, 2).expect("delta");
    assert_eq!(
        inspect_delta(&delta_state, SchemaBounds::new(3, 5)).expect_err("delta too old"),
        CodecError::UnsupportedSchemaVersion {
            found: 2,
            minimum: 3,
            maximum: 5,
        }
    );
    assert_eq!(
        decode_delta_envelope(&delta_state, SchemaBounds::new(3, 5)).expect_err("decode delta"),
        CodecError::UnsupportedSchemaVersion {
            found: 2,
            minimum: 3,
            maximum: 5,
        }
    );
    let mut future_delta = delta_state.clone();
    put_u32(&mut future_delta, 12, u32::MAX);
    assert_eq!(
        inspect_delta(&future_delta, BOUNDS).expect_err("future delta"),
        CodecError::UnsupportedSchemaVersion {
            found: u32::MAX,
            minimum: 1,
            maximum: 2,
        }
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn snapshot_envelope_corruption_truncation_and_bounds_errors() {
    let value = json!({"schema_version": 2, "revision": 1, "payload": "x"});
    let bytes = encode_snapshot_value(&value, BOUNDS).expect("encode");
    let payload_offset = SNAPSHOT_HEADER_LEN;

    assert_eq!(
        inspect_snapshot(&[], BOUNDS).expect_err("empty"),
        CodecError::TruncatedHeader {
            expected: SNAPSHOT_HEADER_LEN,
            actual: 0,
        }
    );
    assert_eq!(
        inspect_snapshot(&bytes[..SNAPSHOT_HEADER_LEN - 1], BOUNDS).expect_err("short"),
        CodecError::TruncatedHeader {
            expected: SNAPSHOT_HEADER_LEN,
            actual: SNAPSHOT_HEADER_LEN - 1,
        }
    );

    let mut bad_magic = bytes.clone();
    bad_magic[0] ^= 0xFF;
    assert_eq!(
        inspect_snapshot(&bad_magic, BOUNDS).expect_err("magic"),
        CodecError::InvalidMagic
    );

    let mut bad_format = bytes.clone();
    put_u16(&mut bad_format, 8, 99);
    assert_eq!(
        inspect_snapshot(&bad_format, BOUNDS).expect_err("format"),
        CodecError::UnsupportedFormatVersion {
            found: 99,
            supported: SNAPSHOT_FORMAT_VERSION,
        }
    );

    let mut bad_codec = bytes.clone();
    bad_codec[10] = 99;
    assert_eq!(
        inspect_snapshot(&bad_codec, BOUNDS).expect_err("codec"),
        CodecError::UnsupportedCodec { found: 99 }
    );

    let mut bad_flags = bytes.clone();
    bad_flags[11] = 1;
    assert_eq!(
        inspect_snapshot(&bad_flags, BOUNDS).expect_err("flags"),
        CodecError::UnsupportedFlags { flags: 1 }
    );

    let mut zero_revision = bytes.clone();
    put_u64(&mut zero_revision, 16, 0);
    assert_eq!(
        inspect_snapshot(&zero_revision, BOUNDS).expect_err("revision"),
        CodecError::InvalidRevision("revision must be a positive integer".to_string())
    );

    let mut zero_uncompressed = bytes.clone();
    put_u64(&mut zero_uncompressed, 24, 0);
    assert_eq!(
        inspect_snapshot(&zero_uncompressed, BOUNDS).expect_err("zero uncompressed"),
        CodecError::InvalidPayload("uncompressed payload length must be positive".to_string())
    );

    let mut bomb = bytes.clone();
    put_u64(&mut bomb, 24, MAX_SNAPSHOT_UNCOMPRESSED_BYTES + 1);
    assert_eq!(
        inspect_snapshot(&bomb, BOUNDS).expect_err("bomb"),
        CodecError::DecompressionBomb {
            declared: MAX_SNAPSHOT_UNCOMPRESSED_BYTES + 1,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        }
    );

    let mut bad_len = bytes.clone();
    put_u64(&mut bad_len, 32, (bytes.len() - payload_offset) as u64 + 1);
    assert!(matches!(
        inspect_snapshot(&bad_len, BOUNDS).expect_err("length"),
        CodecError::LengthMismatch { .. }
    ));

    let mut bad_checksum = bytes.clone();
    bad_checksum[payload_offset] ^= 0x01;
    assert!(matches!(
        inspect_snapshot(&bad_checksum, BOUNDS).expect_err("checksum"),
        CodecError::ChecksumMismatch { .. }
    ));

    let mut bad_fingerprint = bytes.clone();
    put_u64(&mut bad_fingerprint, 40, 0);
    assert!(matches!(
        decode_snapshot_value(&bad_fingerprint, BOUNDS).expect_err("fingerprint"),
        CodecError::FingerprintMismatch { .. }
    ));

    let mut header_schema_mismatch = bytes.clone();
    put_u32(&mut header_schema_mismatch, 12, 1);
    assert_eq!(
        decode_snapshot_value(&header_schema_mismatch, BOUNDS).expect_err("schema mismatch"),
        CodecError::SchemaMismatch {
            header: 1,
            payload: 2,
        }
    );

    let mut revision_mismatch = bytes.clone();
    put_u64(&mut revision_mismatch, 16, 999);
    assert_eq!(
        decode_snapshot_value(&revision_mismatch, BOUNDS).expect_err("revision mismatch"),
        CodecError::RevisionMismatch {
            header: 999,
            payload: 1,
        }
    );

    let bad_payload = craft_snapshot_envelope(
        b"0123456789",
        Some(b"not-zstd"),
        SNAPSHOT_SCHEMA_VERSION,
        1,
        0,
    );
    assert!(matches!(
        decode_snapshot_value(&bad_payload, BOUNDS).expect_err("decompress"),
        CodecError::DecompressionFailed(_)
    ));

    let invalid_json = craft_snapshot_envelope(
        b"not valid json",
        None,
        SNAPSHOT_SCHEMA_VERSION,
        1,
        fnv1a(b"not valid json"),
    );
    let serde_error = serde_json::from_slice::<Value>(b"not valid json").expect_err("serde");
    assert_eq!(
        decode_snapshot_value(&invalid_json, BOUNDS).expect_err("invalid json"),
        CodecError::InvalidJson(serde_error.to_string())
    );

    let not_object = craft_snapshot_envelope(
        b"[1,2,3]",
        None,
        SNAPSHOT_SCHEMA_VERSION,
        1,
        fnv1a(b"[1,2,3]"),
    );
    assert_eq!(
        decode_snapshot_value(&not_object, BOUNDS).expect_err("not object"),
        CodecError::NotAnObject
    );
}

#[test]
fn snapshot_encode_validation_errors_match_legacy() {
    let bounds = BOUNDS;
    assert_eq!(
        encode_snapshot_value(&json!([1, 2]), bounds).expect_err("not object"),
        CodecError::NotAnObject
    );
    assert_eq!(
        encode_snapshot_value(&json!({"revision": 0}), bounds).expect_err("zero revision"),
        CodecError::InvalidRevision("revision must be a positive integer".to_string())
    );
    assert_eq!(
        encode_snapshot_value(&json!({"revision": "x"}), bounds).expect_err("bad revision"),
        CodecError::InvalidRevision("revision must be a positive integer".to_string())
    );
    assert_eq!(
        encode_snapshot_value(&json!({"revision": 1, "schema_version": 0}), bounds)
            .expect_err("zero schema"),
        CodecError::InvalidSchemaVersion("expected a positive integer, found 0".to_string())
    );
    assert_eq!(
        encode_snapshot_value(&json!({"revision": 1, "schema_version": "two"}), bounds)
            .expect_err("bad schema"),
        CodecError::InvalidSchemaVersion("expected a positive integer, found \"two\"".to_string())
    );
    // Dual-invalid revision/schema reports revision first.
    assert!(matches!(
        encode_snapshot_value(&json!({"schema_version": 0, "revision": 0}), bounds)
            .expect_err("dual invalid"),
        CodecError::InvalidRevision(_)
    ));
}

#[test]
#[allow(clippy::too_many_lines)]
fn delta_envelope_corruption_validation_and_bounds_errors() {
    let delta = sample_delta(2, 3);
    let (encoded, _) = encode_delta_envelope(&delta, SNAPSHOT_SCHEMA_VERSION).expect("encode");

    let mut bad_magic = encoded.clone();
    bad_magic[0] ^= 0xFF;
    assert_eq!(
        inspect_delta(&bad_magic, BOUNDS).expect_err("magic"),
        CodecError::InvalidMagic
    );

    assert_eq!(
        inspect_delta(&encoded[..DELTA_HEADER_LEN - 1], BOUNDS).expect_err("short header"),
        CodecError::TruncatedHeader {
            expected: DELTA_HEADER_LEN,
            actual: DELTA_HEADER_LEN - 1,
        }
    );
    assert!(matches!(
        inspect_delta(&encoded[..DELTA_HEADER_LEN], BOUNDS).expect_err("header only"),
        CodecError::LengthMismatch { .. }
    ));

    let mut bad_checksum = encoded.clone();
    let last = bad_checksum.len() - 1;
    bad_checksum[last] ^= 0x01;
    assert!(matches!(
        inspect_delta(&bad_checksum, BOUNDS).expect_err("checksum"),
        CodecError::ChecksumMismatch { .. }
    ));

    let mut bad_format = encoded.clone();
    put_u16(&mut bad_format, 8, 99);
    assert_eq!(
        inspect_delta(&bad_format, BOUNDS).expect_err("format"),
        CodecError::UnsupportedFormatVersion {
            found: 99,
            supported: DELTA_FORMAT_VERSION,
        }
    );

    let mut bad_codec = encoded.clone();
    bad_codec[10] = 99;
    assert_eq!(
        inspect_delta(&bad_codec, BOUNDS).expect_err("codec"),
        CodecError::UnsupportedCodec { found: 99 }
    );

    let mut bad_flags = encoded.clone();
    bad_flags[11] = 1;
    assert_eq!(
        inspect_delta(&bad_flags, BOUNDS).expect_err("flags"),
        CodecError::UnsupportedFlags { flags: 1 }
    );

    let mut zero_schema = encoded.clone();
    put_u32(&mut zero_schema, 12, 0);
    assert_eq!(
        inspect_delta(&zero_schema, BOUNDS).expect_err("zero schema"),
        CodecError::InvalidSchemaVersion("delta schema version must be positive".to_string())
    );

    let mut zero_revision = encoded.clone();
    put_u64(&mut zero_revision, 16, 0);
    assert_eq!(
        inspect_delta(&zero_revision, BOUNDS).expect_err("zero revision"),
        CodecError::InvalidRevision("delta revision must be positive".to_string())
    );

    let mut base_equal_revision = encoded.clone();
    put_u64(&mut base_equal_revision, 24, 3);
    assert_eq!(
        inspect_delta(&base_equal_revision, BOUNDS).expect_err("base >= revision"),
        CodecError::InvalidRevision(
            "delta base revision 3 must be positive and below 3".to_string()
        )
    );

    let mut zero_base = encoded.clone();
    put_u64(&mut zero_base, 24, 0);
    assert_eq!(
        inspect_delta(&zero_base, BOUNDS).expect_err("zero base"),
        CodecError::InvalidRevision(
            "delta base revision 0 must be positive and below 3".to_string()
        )
    );

    let mut zero_uncompressed = encoded.clone();
    put_u64(&mut zero_uncompressed, 32, 0);
    assert_eq!(
        inspect_delta(&zero_uncompressed, BOUNDS).expect_err("zero uncompressed"),
        CodecError::InvalidPayload("delta payload length must be positive".to_string())
    );

    let mut bomb = encoded.clone();
    put_u64(&mut bomb, 32, MAX_SNAPSHOT_UNCOMPRESSED_BYTES + 1);
    assert!(matches!(
        inspect_delta(&bomb, BOUNDS).expect_err("bomb"),
        CodecError::DecompressionBomb { .. }
    ));

    let mut bad_fingerprint = encoded.clone();
    put_u64(&mut bad_fingerprint, 48, 0);
    assert!(matches!(
        decode_delta_envelope(&bad_fingerprint, BOUNDS).expect_err("fingerprint"),
        CodecError::FingerprintMismatch { .. }
    ));

    let invalid_order = RawDelta {
        base_revision: 5,
        revision: 5,
        sets: BTreeMap::new(),
        removes: Vec::new(),
    };
    assert_eq!(
        encode_delta_envelope(&invalid_order, SNAPSHOT_SCHEMA_VERSION).expect_err("order"),
        CodecError::InvalidRevision("delta revision 5 must be newer than base 5".to_string())
    );
    let zero_ordered = RawDelta {
        base_revision: 0,
        revision: 1,
        sets: BTreeMap::new(),
        removes: Vec::new(),
    };
    assert_eq!(
        encode_delta_envelope(&zero_ordered, SNAPSHOT_SCHEMA_VERSION).expect_err("zero base"),
        CodecError::InvalidRevision("delta revisions must be positive".to_string())
    );
    assert_eq!(
        encode_delta_envelope(&sample_delta(1, 2), 0).expect_err("zero schema"),
        CodecError::InvalidSchemaVersion("delta schema_version must be positive".to_string())
    );

    // Delta schema validation / payload schema rules.
    let mut mismatched = sample_delta(1, 2);
    mismatched
        .sets
        .insert("schema_version".to_string(), json!(1));
    assert_eq!(
        validate_payload_error(&mismatched, SNAPSHOT_SCHEMA_VERSION),
        CodecError::SchemaMismatch {
            header: SNAPSHOT_SCHEMA_VERSION,
            payload: 1,
        }
    );
    let mut zero_payload_schema = sample_delta(1, 2);
    zero_payload_schema
        .sets
        .insert("schema_version".to_string(), json!(0));
    assert_eq!(
        validate_payload_error(&zero_payload_schema, SNAPSHOT_SCHEMA_VERSION),
        CodecError::SchemaMismatch {
            header: SNAPSHOT_SCHEMA_VERSION,
            payload: 0,
        }
    );
    let mut bad_payload_schema = sample_delta(1, 2);
    bad_payload_schema
        .sets
        .insert("schema_version".to_string(), json!("two"));
    assert_eq!(
        validate_payload_error(&bad_payload_schema, SNAPSHOT_SCHEMA_VERSION),
        CodecError::InvalidPayload("delta schema_version must be a positive integer".to_string())
    );
    let mut huge_payload_schema = sample_delta(1, 2);
    huge_payload_schema
        .sets
        .insert("schema_version".to_string(), json!(u64::from(u32::MAX) + 1));
    assert_eq!(
        validate_payload_error(&huge_payload_schema, SNAPSHOT_SCHEMA_VERSION),
        CodecError::InvalidPayload("delta schema_version must be a positive integer".to_string())
    );
    let mut removes_schema = sample_delta(1, 2);
    removes_schema.removes.push("schema_version".to_string());
    assert_eq!(
        validate_payload_error(&removes_schema, SNAPSHOT_SCHEMA_VERSION),
        CodecError::InvalidPayload("delta must not remove schema_version".to_string())
    );

    // Decode-time mismatches from crafted payloads.
    let payload_mismatch = br#"{"base_revision":2,"revision":3,"sets":{"revision":3,"schema_version":1},"removes":[]}"#;
    let crafted = craft_delta_envelope(payload_mismatch, SNAPSHOT_SCHEMA_VERSION, 3, 2);
    assert_eq!(
        decode_delta_envelope(&crafted, BOUNDS).expect_err("payload schema mismatch"),
        CodecError::SchemaMismatch {
            header: SNAPSHOT_SCHEMA_VERSION,
            payload: 1,
        }
    );

    let payload_revision_mismatch =
        br#"{"base_revision":2,"revision":9,"sets":{"revision":9},"removes":[]}"#;
    let crafted = craft_delta_envelope(payload_revision_mismatch, SNAPSHOT_SCHEMA_VERSION, 3, 2);
    assert_eq!(
        decode_delta_envelope(&crafted, BOUNDS).expect_err("payload revision mismatch"),
        CodecError::RevisionMismatch {
            header: 3,
            payload: 9,
        }
    );

    let payload_removes_schema =
        br#"{"base_revision":2,"revision":3,"sets":{"revision":3},"removes":["schema_version"]}"#;
    let crafted = craft_delta_envelope(payload_removes_schema, SNAPSHOT_SCHEMA_VERSION, 3, 2);
    assert_eq!(
        decode_delta_envelope(&crafted, BOUNDS).expect_err("remove schema"),
        CodecError::InvalidPayload("delta must not remove schema_version".to_string())
    );
}

fn validate_payload_error(delta: &RawDelta, schema_version: u32) -> CodecError {
    snapshot_codec::validate_delta_payload_schema(delta, schema_version)
        .expect_err("payload schema must be rejected")
}
