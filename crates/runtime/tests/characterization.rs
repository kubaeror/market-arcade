//! B4-1 golden characterization tests.
//!
//! These tests pin the exact concrete envelope bytes/metadata produced by the
//! current snapshot/delta codec so that the B4 extraction refactors
//! (`snapshot-codec`, runtime snapshot bridge, opaque persistence) cannot
//! silently drift canonical JSON, zstd output, header layout, fingerprints,
//! checksums or delta application results. All expected values are hardcoded
//! literals computed once from the frozen pre-refactor implementation; they
//! are deliberately not recomputed from the code under test.

use std::collections::BTreeMap;
use std::path::Path;

use engine::snapshot::{
    canonical_world_bytes, canonical_world_snapshot, decode_world_delta, decode_world_snapshot,
    encode_world_snapshot,
};
use engine::world::{WORLD_SCHEMA_VERSION, World, WorldDelta};
use persistence::StoredWorld;
use persistence::codec::{
    SNAPSHOT_CODEC_ZSTD, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN, SnapshotEnvelopeMeta,
    snapshot_within_size_target,
};
use persistence::delta::{
    DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, DeltaEnvelopeMeta, StoredDelta,
};
use runtime::snapshot::{
    apply_delta_to_value, decode_snapshot_value, decoded_delta, decoded_world,
    encode_snapshot_value, inspect_delta, inspect_snapshot, stored_delta_from_world_delta,
    stored_world_from_value, stored_world_from_world,
};
use serde_json::{Value, json};

const T0: i64 = 1_700_000_000_000;

// --- Snapshot golden literals (v2_current.json at saved_at_ms = T0) ---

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

// --- Delta golden literals (sample_delta(7, 8), saved_at_ms = 1000) ---

const DELTA_SAVED_AT_MS: i64 = 1_000;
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

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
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

#[test]
#[allow(clippy::too_many_lines)]
fn golden_current_snapshot_envelope_and_uncompressed_bytes_are_pinned() {
    let value = fixture_value("v2_current.json");
    assert_eq!(value["schema_version"], json!(SNAPSHOT_SCHEMA_VERSION));
    assert_eq!(value["revision"], json!(SNAPSHOT_REVISION));

    let stored = stored_world_from_value(value.clone(), T0).expect("stored golden");
    let encoded_value = encode_snapshot_value(&value).expect("encode_snapshot_value golden");

    // `encode_snapshot_value` and `stored_world_from_value` share the
    // same envelope bytes and metadata.
    assert_eq!(encoded_value, stored.state);
    assert_eq!(stored.saved_at_ms, T0);

    // `encode_world_snapshot` and `stored_world_from_world` must produce the
    // exact same pinned bytes as the value path.
    let world = World::from_snapshot_value(value.clone()).expect("fixture world");
    let encoded_world = encode_world_snapshot(&world).expect("encode_world_snapshot golden");
    let stored_world = stored_world_from_world(&world, T0).expect("stored_world_from_world golden");
    assert_eq!(encoded_world, stored.state);
    assert_eq!(stored_world.state, stored.state);
    assert_eq!(stored_world, stored);

    // Pinned envelope metadata.
    assert_eq!(stored.revision, SNAPSHOT_REVISION);
    assert_eq!(stored.saved_at_ms, T0);
    assert_eq!(stored.format_version, SNAPSHOT_FORMAT_VERSION);
    assert_eq!(stored.codec, SNAPSHOT_CODEC_ZSTD);
    assert_eq!(stored.schema_version, SNAPSHOT_SCHEMA_VERSION);
    assert_eq!(stored.uncompressed_bytes, SNAPSHOT_UNCOMPRESSED_BYTES);
    assert_eq!(stored.fingerprint, SNAPSHOT_FINGERPRINT);
    assert_eq!(stored.checksum, SNAPSHOT_CHECKSUM);
    assert_eq!(stored.stored_bytes(), SNAPSHOT_ENVELOPE_LEN as u64);
    assert_eq!(stored.state.len(), SNAPSHOT_ENVELOPE_LEN);
    assert_eq!(
        stored.state.len(),
        SNAPSHOT_HEADER_LEN
            + usize::try_from(SNAPSHOT_COMPRESSED_LEN).expect("compressed len fits usize")
    );
    assert!(snapshot_within_size_target(&stored.state));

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
        inspect_snapshot(&stored.state).expect("inspect golden"),
        expected_meta
    );
    assert_eq!(
        StoredWorld::from_encoded(stored.state.clone(), T0).expect("from_encoded golden"),
        stored
    );

    // Pinned envelope header, payload prefix/suffix and whole-envelope digest.
    assert_eq!(
        slice_hex(&stored.state, 0, SNAPSHOT_HEADER_LEN),
        SNAPSHOT_HEADER_HEX
    );
    assert_eq!(
        slice_hex(&stored.state, SNAPSHOT_HEADER_LEN, 32),
        SNAPSHOT_PAYLOAD_PREFIX_HEX
    );
    assert_eq!(
        slice_hex(&stored.state, stored.state.len() - 32, 32),
        SNAPSHOT_ENVELOPE_SUFFIX_HEX
    );
    assert_eq!(fnv1a(&stored.state), SNAPSHOT_ENVELOPE_FNV);
    assert_eq!(crc32(&stored.state), SNAPSHOT_ENVELOPE_CRC);

    // Pinned uncompressed canonical JSON bytes (length, fingerprint, boundary
    // literals) and the exact same bytes produced by the direct world encoder.
    let uncompressed = serde_json::to_vec(&value).expect("canonical fixture bytes");
    assert_eq!(uncompressed.len() as u64, SNAPSHOT_UNCOMPRESSED_BYTES);
    assert_eq!(fnv1a(&uncompressed), SNAPSHOT_FINGERPRINT);
    assert_eq!(
        String::from_utf8_lossy(&uncompressed[..64]),
        SNAPSHOT_UNCOMPRESSED_PREFIX
    );
    assert_eq!(
        String::from_utf8_lossy(&uncompressed[uncompressed.len() - 64..]),
        SNAPSHOT_UNCOMPRESSED_SUFFIX
    );
    let canonical = canonical_world_snapshot(&world).expect("canonical snapshot");
    assert_eq!(canonical.bytes, uncompressed);
    assert_eq!(canonical.fingerprint, SNAPSHOT_FINGERPRINT);
    assert_eq!(
        canonical_world_bytes(&world).expect("canonical bytes"),
        uncompressed
    );

    // Decode and re-encode is byte-identical to the pinned envelope for both
    // the raw value and world paths.
    assert_eq!(
        decode_snapshot_value(&stored.state).expect("decode golden value"),
        value
    );
    let decoded_world = decoded_world(&stored).expect("decode golden world");
    assert_eq!(decoded_world, world);
    assert_eq!(
        decode_world_snapshot(&stored.state).expect("decode golden world via engine"),
        world
    );
    assert_eq!(
        encode_snapshot_value(
            &decode_snapshot_value(&stored.state).expect("decode golden value again")
        )
        .expect("re-encode golden value"),
        stored.state
    );
    assert_eq!(
        encode_world_snapshot(&decoded_world).expect("re-encode golden world"),
        stored.state
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn golden_sample_delta_envelope_and_applied_snapshot_are_pinned() {
    let delta = sample_delta(DELTA_BASE_REVISION, DELTA_REVISION);
    let stored = stored_delta_from_world_delta(&delta, WORLD_SCHEMA_VERSION, DELTA_SAVED_AT_MS)
        .expect("stored golden delta");
    let stored_again = stored_delta_from_world_delta(&delta, WORLD_SCHEMA_VERSION, 9_999)
        .expect("stored golden delta again");
    assert_eq!(
        stored.state, stored_again.state,
        "delta bytes deterministic"
    );

    // Pinned row metadata.
    assert_eq!(stored.base_revision, DELTA_BASE_REVISION);
    assert_eq!(stored.revision, DELTA_REVISION);
    assert_eq!(stored.saved_at_ms, DELTA_SAVED_AT_MS);
    assert_eq!(stored.schema_version, WORLD_SCHEMA_VERSION);
    assert_eq!(stored.uncompressed_bytes, DELTA_UNCOMPRESSED_BYTES);
    assert_eq!(stored.fingerprint, DELTA_FINGERPRINT);
    assert_eq!(stored.checksum, DELTA_CHECKSUM);
    assert_eq!(stored.stored_bytes(), DELTA_ENVELOPE_LEN as u64);
    assert_eq!(stored.state.len(), DELTA_ENVELOPE_LEN);
    assert_eq!(
        stored.state.len(),
        DELTA_HEADER_LEN
            + usize::try_from(DELTA_COMPRESSED_LEN).expect("compressed len fits usize")
    );

    let expected_meta = DeltaEnvelopeMeta {
        format_version: DELTA_FORMAT_VERSION,
        codec: SNAPSHOT_CODEC_ZSTD,
        schema_version: WORLD_SCHEMA_VERSION,
        revision: DELTA_REVISION,
        base_revision: DELTA_BASE_REVISION,
        uncompressed_len: DELTA_UNCOMPRESSED_BYTES,
        compressed_len: DELTA_COMPRESSED_LEN,
        fingerprint: DELTA_FINGERPRINT,
        checksum: DELTA_CHECKSUM,
    };
    assert_eq!(
        inspect_delta(&stored.state).expect("inspect golden delta"),
        expected_meta
    );
    assert_eq!(
        StoredDelta::from_encoded(
            stored.state.clone(),
            DELTA_SAVED_AT_MS,
            Some(WORLD_SCHEMA_VERSION)
        )
        .expect("from_encoded golden delta"),
        stored
    );

    // Pinned delta header, payload prefix/suffix and whole-envelope digest.
    assert_eq!(&stored.state[..8], DELTA_MAGIC);
    assert_eq!(
        slice_hex(&stored.state, 0, DELTA_HEADER_LEN),
        DELTA_HEADER_HEX
    );
    assert_eq!(
        slice_hex(&stored.state, DELTA_HEADER_LEN, 32),
        DELTA_PAYLOAD_PREFIX_HEX
    );
    assert_eq!(
        slice_hex(&stored.state, stored.state.len() - 32, 32),
        DELTA_ENVELOPE_SUFFIX_HEX
    );
    assert_eq!(fnv1a(&stored.state), DELTA_ENVELOPE_FNV);
    assert_eq!(crc32(&stored.state), DELTA_ENVELOPE_CRC);

    // Pinned uncompressed delta JSON bytes and roundtrip.
    let uncompressed = serde_json::to_vec(&delta).expect("delta json");
    assert_eq!(
        String::from_utf8_lossy(&uncompressed),
        DELTA_UNCOMPRESSED_JSON
    );
    assert_eq!(uncompressed.len() as u64, DELTA_UNCOMPRESSED_BYTES);
    assert_eq!(fnv1a(&uncompressed), DELTA_FINGERPRINT);
    assert_eq!(decoded_delta(&stored).expect("decoded golden delta"), delta);
    assert_eq!(
        decode_world_delta(&stored.state).expect("decode golden delta"),
        delta
    );

    // Pinned exact applied minimal snapshot JSON and fingerprint.
    let mut applied = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": DELTA_BASE_REVISION,
        "world_time_ms": 1,
        "snapshot_meta": {"catalog_version": "old"},
        "untouched": ["keep", 1]
    });
    apply_delta_to_value(&mut applied, &delta).expect("apply golden delta");
    let applied_bytes = serde_json::to_vec(&applied).expect("applied json");
    assert_eq!(
        String::from_utf8_lossy(&applied_bytes),
        DELTA_APPLIED_MINIMAL_JSON
    );
    assert_eq!(fnv1a(&applied_bytes), DELTA_APPLIED_MINIMAL_FINGERPRINT);
    assert_eq!(
        applied,
        json!({
            "schema_version": WORLD_SCHEMA_VERSION,
            "revision": DELTA_REVISION,
            "world_time_ms": 123_456,
            "trade_journal": {"profiles": {"p_1": {"tape-1": {"note": "deterministic"}}}},
            "untouched": ["keep", 1]
        })
    );
    assert!(applied.get("snapshot_meta").is_none());

    // Apply a same-shaped delta (revisions 1 -> 2) to the full golden fixture
    // snapshot and pin the resulting applied-snapshot digest and key changes.
    let mut fixture_applied = fixture_value("v2_current.json");
    let fixture_delta = sample_delta(SNAPSHOT_REVISION, SNAPSHOT_REVISION + 1);
    let fixture_delta_json = serde_json::to_vec(&fixture_delta).expect("fixture delta json");
    assert_eq!(fixture_delta_json.len(), DELTA_FIXTURE_UNCOMPRESSED_LEN);
    assert_eq!(fnv1a(&fixture_delta_json), DELTA_FIXTURE_FINGERPRINT);
    apply_delta_to_value(&mut fixture_applied, &fixture_delta).expect("apply fixture delta");
    let fixture_applied_bytes = serde_json::to_vec(&fixture_applied).expect("fixture applied json");
    assert_eq!(fixture_applied_bytes.len(), DELTA_FIXTURE_APPLIED_LEN);
    assert_eq!(
        fnv1a(&fixture_applied_bytes),
        DELTA_FIXTURE_APPLIED_FINGERPRINT
    );
    assert_eq!(fixture_applied["revision"], json!(SNAPSHOT_REVISION + 1));
    assert_eq!(fixture_applied["world_time_ms"], json!(123_456));
    assert!(fixture_applied.get("snapshot_meta").is_none());
    assert_eq!(
        fixture_applied["trade_journal"],
        json!({"profiles": {"p_1": {"tape-1": {"note": "deterministic"}}}})
    );
}
