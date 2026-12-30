//! T46 compact versioned snapshot codec tests: golden roundtrip, determinism,
//! structured corruption errors, legacy v1 migration and 1k/2k size budgets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use domain::catalog::parse_catalog;
use domain::content::{CONTENT_FILES, ContentBundle, parse_content};
use domain::enums::Difficulty;
use engine::sim::bots::BotFirm;
use engine::world::{WORLD_SCHEMA_VERSION, World, initialize_new_world};
use persistence::codec::{
    CodecError, MAX_SNAPSHOT_UNCOMPRESSED_BYTES, SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL,
    SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN, SNAPSHOT_SIZE_TARGET_BYTES,
    decode_snapshot_value, decode_world_snapshot, encode_snapshot_value, encode_world_snapshot,
    inspect_snapshot, snapshot_within_size_target,
};
use persistence::{StoreError, StoredWorld};
use serde_json::{Value, json};

const T0: i64 = 1_700_000_000_000;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_full_data() -> (domain::catalog::Catalog, ContentBundle) {
    let data_dir = repo_root().join("data");
    let catalog_text = std::fs::read_to_string(data_dir.join("catalog.json")).expect("catalog");
    let catalog = parse_catalog(&catalog_text).expect("parse catalog");
    let content_dir = data_dir.join("content");
    let documents = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let text = std::fs::read_to_string(content_dir.join(format!("{stem}.json")))
                .unwrap_or_else(|err| panic!("read content {stem}: {err}"));
            (stem.to_string(), text)
        })
        .collect::<BTreeMap<_, _>>();
    let content = parse_content(&documents).expect("parse content");
    (catalog, content)
}

fn full_world() -> World {
    let (catalog, content) = load_full_data();
    initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world initializes")
}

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

fn codec_err(err: StoreError) -> CodecError {
    match err {
        StoreError::SnapshotCodec(err) => err,
        other => panic!("expected StoreError::SnapshotCodec, got {other:?}"),
    }
}

fn encode_raw_payload(uncompressed: &[u8], schema_version: u32, revision: u64) -> Vec<u8> {
    let compressed = zstd::bulk::compress(uncompressed, SNAPSHOT_COMPRESSION_LEVEL)
        .expect("compress raw payload");
    let mut crafted = Vec::new();
    crafted.extend_from_slice(b"V730SNAP");
    crafted.extend_from_slice(&SNAPSHOT_FORMAT_VERSION.to_be_bytes());
    crafted.push(SNAPSHOT_CODEC_ZSTD);
    crafted.push(0);
    crafted.extend_from_slice(&schema_version.to_be_bytes());
    crafted.extend_from_slice(&revision.to_be_bytes());
    crafted.extend_from_slice(&(uncompressed.len() as u64).to_be_bytes());
    crafted.extend_from_slice(&(compressed.len() as u64).to_be_bytes());
    crafted.extend_from_slice(&fnv1a(uncompressed).to_be_bytes());
    crafted.extend_from_slice(&crc32(&compressed).to_be_bytes());
    crafted.extend_from_slice(&compressed);
    crafted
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

#[test]
fn golden_current_snapshot_roundtrips_byte_identically_and_deterministically() {
    let value = fixture_value("v2_current.json");
    assert_eq!(value["schema_version"], json!(WORLD_SCHEMA_VERSION));
    for key in [
        "bots",
        "venue_accounts",
        "inventory",
        "credit",
        "leagues",
        "rules",
        "snapshot_meta",
    ] {
        assert!(value.get(key).is_some(), "current golden missing `{key}`");
    }

    let first = StoredWorld::from_world_value(value.clone(), T0).expect("encode golden");
    let second = StoredWorld::from_world_value(value.clone(), T0).expect("encode golden again");
    assert_eq!(first.state, second.state, "encode must be deterministic");
    assert_eq!(first.schema_version, WORLD_SCHEMA_VERSION);
    assert_eq!(first.format_version, SNAPSHOT_FORMAT_VERSION);
    assert_eq!(first.codec, SNAPSHOT_CODEC_ZSTD);
    assert!(first.uncompressed_bytes > 0);
    assert!(
        first.state.len() < usize::try_from(first.uncompressed_bytes).expect("uncompressed fits")
    );
    let uncompressed = serde_json::to_vec(&value).expect("canonical json");
    assert_eq!(first.uncompressed_bytes, uncompressed.len() as u64);
    assert_eq!(first.fingerprint, fnv1a(&uncompressed));
    assert!(first.checksum != 0);
    assert!(first.state.len() >= SNAPSHOT_HEADER_LEN);

    let meta = inspect_snapshot(&first.state).expect("inspect envelope");
    assert_eq!(meta.revision, first.revision);
    assert_eq!(meta.schema_version, first.schema_version);
    assert_eq!(meta.fingerprint, first.fingerprint);
    assert_eq!(meta.uncompressed_len, first.uncompressed_bytes);
    assert_eq!(
        meta.compressed_len,
        first.state.len() as u64 - SNAPSHOT_HEADER_LEN as u64
    );

    let decoded_value = decode_snapshot_value(&first.state).expect("decode golden value");
    assert_eq!(decoded_value, value);
    let world = decode_world_snapshot(&first.state).expect("decode golden world");
    let expected = World::from_snapshot_value(value.clone()).expect("decode expected world");
    assert_eq!(world, expected);
    let reencoded = encode_world_snapshot(&world).expect("re-encode decoded world");
    assert_eq!(reencoded, first.state, "re-encode must be byte-identical");
}

#[test]
fn zstd_level_1_encoding_is_deterministic_and_roundtrips() {
    assert_eq!(SNAPSHOT_COMPRESSION_LEVEL, 1);
    let value = fixture_value("v2_current.json");
    let first = StoredWorld::from_world_value(value.clone(), T0).expect("encode level 1");
    let second = StoredWorld::from_world_value(value.clone(), T0).expect("encode level 1 again");
    assert_eq!(
        first.state, second.state,
        "fixed zstd level 1 encoding must be byte-deterministic"
    );
    assert_eq!(
        decode_snapshot_value(&first.state).expect("decode level 1 value"),
        value
    );
    let world = decode_world_snapshot(&first.state).expect("decode level 1 world");
    let reencoded = encode_world_snapshot(&world).expect("re-encode level 1 world");
    assert_eq!(reencoded, first.state);
}

#[test]
fn full_and_curated_worlds_reencode_deterministically_after_hydration() {
    let mut world = full_world();
    world.ensure_bots_initialized(T0);
    let value = world.to_snapshot_value().expect("snapshot value");
    assert_eq!(value["schema_version"], json!(WORLD_SCHEMA_VERSION));
    assert!(
        value["bots"]["bots"]
            .as_object()
            .is_some_and(|bots| !bots.is_empty()),
        "full-like state must carry agent/bot accounts"
    );
    for key in [
        "bots",
        "market",
        "venue_accounts",
        "inventory",
        "economy",
        "supply_ledger",
    ] {
        assert!(
            value.get(key).is_some(),
            "populated full-like state missing `{key}`"
        );
    }
    let canonical = persistence::canonical_world_snapshot(&world).expect("canonical snapshot");
    let value_bytes = serde_json::to_vec(&value).expect("legacy value bytes");
    assert_eq!(canonical.bytes, value_bytes);
    assert_eq!(canonical.fingerprint, fnv1a(&value_bytes));
    assert!(
        value.get("armory_offer_cache").is_some(),
        "fresh full world snapshot must carry armory_offer_cache"
    );
    let encoded = encode_world_snapshot(&world).expect("encode full world");
    let stored = StoredWorld::from_world(&world, T0).expect("stored full world");
    assert_eq!(stored.state, encoded);
    assert_eq!(stored.fingerprint, fnv1a(&value_bytes));
    assert_eq!(
        stored.uncompressed_bytes,
        u64::try_from(value_bytes.len()).expect("length fits")
    );
    let decoded = decode_world_snapshot(&encoded).expect("decode full world");
    assert_eq!(decoded.revision, world.revision);
    assert_eq!(decoded.world_time_ms, world.world_time_ms);
    assert_eq!(decoded.armory_offer_cache, world.armory_offer_cache);
    assert_eq!(decoded.to_snapshot_value().expect("decoded value"), value);
    let reencoded = encode_world_snapshot(&decoded).expect("re-encode full world");
    assert_eq!(reencoded, encoded);
    let encoded_again = encode_snapshot_value(&value).expect("encode value directly");
    assert_eq!(encoded_again, encoded);
}

#[test]
#[allow(clippy::too_many_lines)]
fn corrupt_truncated_and_unknown_envelopes_return_structured_errors() {
    let value = fixture_value("v2_current.json");
    let bytes = encode_snapshot_value(&value).expect("encode");
    let payload_offset = SNAPSHOT_HEADER_LEN;

    assert!(matches!(
        codec_err(decode_snapshot_value(&[]).expect_err("empty")),
        CodecError::TruncatedHeader { .. }
    ));
    assert!(matches!(
        codec_err(decode_snapshot_value(&bytes[..SNAPSHOT_HEADER_LEN - 1]).expect_err("short")),
        CodecError::TruncatedHeader { .. }
    ));

    let mut bad_magic = bytes.clone();
    bad_magic[0] ^= 0xFF;
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_magic).expect_err("magic")),
        CodecError::InvalidMagic
    ));

    let mut bad_format = bytes.clone();
    put_u16(&mut bad_format, 8, 99);
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_format).expect_err("format")),
        CodecError::UnsupportedFormatVersion { found: 99, .. }
    ));

    let mut bad_codec = bytes.clone();
    bad_codec[10] = 99;
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_codec).expect_err("codec")),
        CodecError::UnsupportedCodec { found: 99 }
    ));

    let mut bad_flags = bytes.clone();
    bad_flags[11] = 1;
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_flags).expect_err("flags")),
        CodecError::UnsupportedFlags { flags: 1 }
    ));

    let mut bad_schema = bytes.clone();
    put_u32(&mut bad_schema, 12, 99);
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_schema).expect_err("schema")),
        CodecError::UnsupportedSchemaVersion { found: 99, .. }
    ));

    let mut bomb = bytes.clone();
    put_u64(&mut bomb, 24, MAX_SNAPSHOT_UNCOMPRESSED_BYTES + 1);
    assert!(matches!(
        codec_err(decode_snapshot_value(&bomb).expect_err("bomb")),
        CodecError::DecompressionBomb { .. }
    ));

    let mut bad_len = bytes.clone();
    put_u64(&mut bad_len, 32, (bytes.len() - payload_offset) as u64 + 1);
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_len).expect_err("length")),
        CodecError::LengthMismatch { .. }
    ));

    let short = &bytes[..bytes.len() - 1];
    assert!(matches!(
        codec_err(decode_snapshot_value(short).expect_err("short payload")),
        CodecError::LengthMismatch { .. }
    ));

    let mut truncated_payload = bytes[..bytes.len() - 1].to_vec();
    put_u64(
        &mut truncated_payload,
        32,
        (bytes.len() - 1 - payload_offset) as u64,
    );
    let truncated_error = codec_err(
        decode_snapshot_value(&truncated_payload).expect_err("truncated payload checksum"),
    );
    assert!(
        matches!(truncated_error, CodecError::ChecksumMismatch { .. }),
        "unexpected truncated payload error: {truncated_error:?}"
    );

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(
        codec_err(decode_snapshot_value(&trailing).expect_err("trailing")),
        CodecError::LengthMismatch { .. }
    ));

    let mut bad_checksum = bytes.clone();
    bad_checksum[payload_offset] ^= 0x01;
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_checksum).expect_err("checksum")),
        CodecError::ChecksumMismatch { .. }
    ));

    let mut bad_fingerprint = bytes.clone();
    put_u64(&mut bad_fingerprint, 40, 0);
    assert!(matches!(
        codec_err(decode_snapshot_value(&bad_fingerprint).expect_err("fingerprint")),
        CodecError::FingerprintMismatch { .. }
    ));

    let mut header_schema_mismatch = bytes.clone();
    put_u32(&mut header_schema_mismatch, 12, 1);
    assert!(matches!(
        codec_err(decode_snapshot_value(&header_schema_mismatch).expect_err("schema mismatch")),
        CodecError::SchemaMismatch { .. }
    ));

    let mut revision_mismatch = bytes.clone();
    put_u64(&mut revision_mismatch, 16, 999);
    assert!(matches!(
        codec_err(decode_snapshot_value(&revision_mismatch).expect_err("revision mismatch")),
        CodecError::RevisionMismatch { .. }
    ));

    // A structurally valid envelope whose compressed payload is not zstd.
    let bad_payload = b"not-zstd".to_vec();
    let mut crafted = Vec::new();
    crafted.extend_from_slice(b"V730SNAP");
    crafted.extend_from_slice(&SNAPSHOT_FORMAT_VERSION.to_be_bytes());
    crafted.push(SNAPSHOT_CODEC_ZSTD);
    crafted.push(0);
    crafted.extend_from_slice(&WORLD_SCHEMA_VERSION.to_be_bytes());
    crafted.extend_from_slice(&1_u64.to_be_bytes());
    crafted.extend_from_slice(&10_u64.to_be_bytes());
    crafted.extend_from_slice(&(bad_payload.len() as u64).to_be_bytes());
    crafted.extend_from_slice(&0_u64.to_be_bytes());
    crafted.extend_from_slice(&crc32(&bad_payload).to_be_bytes());
    crafted.extend_from_slice(&bad_payload);
    assert!(matches!(
        codec_err(decode_snapshot_value(&crafted).expect_err("decompress")),
        CodecError::DecompressionFailed(_)
    ));
}

#[test]
fn invalid_json_with_bad_fingerprint_reports_fingerprint_mismatch_first() {
    let uncompressed = b"not valid json";
    let compressed =
        zstd::bulk::compress(uncompressed, SNAPSHOT_COMPRESSION_LEVEL).expect("compress");
    let mut crafted = Vec::new();
    crafted.extend_from_slice(b"V730SNAP");
    crafted.extend_from_slice(&SNAPSHOT_FORMAT_VERSION.to_be_bytes());
    crafted.push(SNAPSHOT_CODEC_ZSTD);
    crafted.push(0);
    crafted.extend_from_slice(&WORLD_SCHEMA_VERSION.to_be_bytes());
    crafted.extend_from_slice(&1_u64.to_be_bytes());
    crafted.extend_from_slice(&(uncompressed.len() as u64).to_be_bytes());
    crafted.extend_from_slice(&(compressed.len() as u64).to_be_bytes());
    crafted.extend_from_slice(&0_u64.to_be_bytes());
    crafted.extend_from_slice(&crc32(&compressed).to_be_bytes());
    crafted.extend_from_slice(&compressed);
    assert!(matches!(
        codec_err(decode_snapshot_value(&crafted).expect_err("bad json + bad fp")),
        CodecError::FingerprintMismatch { .. }
    ));
}

#[test]
fn current_schema_malformed_and_mismatch_return_structured_errors() {
    let mut value = fixture_value("v2_current.json");
    value
        .as_object_mut()
        .expect("fixture object")
        .remove("rules");
    let encoded = encode_snapshot_value(&value).expect("encode malformed current");
    assert!(
        decode_snapshot_value(&encoded).is_ok(),
        "raw value decode still exposes JSON value"
    );
    let err = decode_world_snapshot(&encoded).expect_err("malformed current rejected");
    assert!(matches!(err, StoreError::InvalidSnapshot(_)), "{err:?}");

    let valid = encode_snapshot_value(&fixture_value("v2_current.json")).expect("encode valid");
    let mut bad_revision = valid;
    put_u64(&mut bad_revision, 16, 999);
    assert!(matches!(
        codec_err(decode_world_snapshot(&bad_revision).expect_err("revision mismatch")),
        CodecError::RevisionMismatch { .. }
    ));

    let mut mismatched = fixture_value("v2_current.json");
    mismatched["schema_version"] = json!(1);
    let revision = mismatched["revision"].as_u64().expect("fixture revision");
    let uncompressed = serde_json::to_vec(&mismatched).expect("encode mismatched payload");
    let compressed =
        zstd::bulk::compress(&uncompressed, SNAPSHOT_COMPRESSION_LEVEL).expect("compress");
    let mut crafted = Vec::new();
    crafted.extend_from_slice(b"V730SNAP");
    crafted.extend_from_slice(&SNAPSHOT_FORMAT_VERSION.to_be_bytes());
    crafted.push(SNAPSHOT_CODEC_ZSTD);
    crafted.push(0);
    crafted.extend_from_slice(&WORLD_SCHEMA_VERSION.to_be_bytes());
    crafted.extend_from_slice(&revision.to_be_bytes());
    crafted.extend_from_slice(&(uncompressed.len() as u64).to_be_bytes());
    crafted.extend_from_slice(&(compressed.len() as u64).to_be_bytes());
    crafted.extend_from_slice(&fnv1a(&uncompressed).to_be_bytes());
    crafted.extend_from_slice(&crc32(&compressed).to_be_bytes());
    crafted.extend_from_slice(&compressed);
    assert!(matches!(
        codec_err(decode_world_snapshot(&crafted).expect_err("payload schema mismatch")),
        CodecError::SchemaMismatch { header, payload }
            if header == WORLD_SCHEMA_VERSION && payload == 1
    ));
}

#[test]
fn current_schema_decode_matches_legacy_value_rejections_for_unknown_values() {
    let fixture = fixture_value("v2_current.json");
    let revision = fixture["revision"].as_u64().expect("fixture revision");
    let base = serde_json::to_string(&fixture).expect("fixture JSON");
    let with_extra = |extra: &str| -> Vec<u8> {
        let mut payload = base.clone();
        assert_eq!(payload.pop(), Some('}'));
        payload.push_str(",\"unknown_extra\":");
        payload.push_str(extra);
        payload.push('}');
        payload.into_bytes()
    };
    let deep = {
        let mut nested = String::from("0");
        for _ in 0..200 {
            nested = format!("[{nested}]");
        }
        nested
    };
    let cases = [
        ("exponent_1e400", with_extra("1e400")),
        ("huge_integer", with_extra(&"9".repeat(400))),
        ("deep_nesting", with_extra(&deep)),
        (
            "malformed_json",
            br#"{"schema_version":2,"revision":1,"#.to_vec(),
        ),
    ];
    for (label, payload) in cases {
        let legacy_error = serde_json::from_slice::<Value>(&payload)
            .expect_err("legacy Value parser must reject payload");
        let encoded = encode_raw_payload(&payload, WORLD_SCHEMA_VERSION, revision);
        let raw_error = codec_err(
            decode_snapshot_value(&encoded).expect_err("raw decode must match legacy rejection"),
        );
        let world_error = codec_err(
            decode_world_snapshot(&encoded).expect_err("world decode must match legacy rejection"),
        );
        for error in [&raw_error, &world_error] {
            match error {
                CodecError::InvalidJson(message) => {
                    assert_eq!(message, &legacy_error.to_string(), "case {label}");
                }
                other => panic!("case {label}: expected InvalidJson, got {other:?}"),
            }
        }
    }

    let valid_unknown = with_extra("{\"ok\":[1,2,3]}");
    let encoded = encode_raw_payload(&valid_unknown, WORLD_SCHEMA_VERSION, revision);
    let decoded = decode_world_snapshot(&encoded).expect("valid unknown field still decodes");
    let legacy_value = serde_json::from_slice::<Value>(&valid_unknown).expect("legacy value");
    let expected = World::from_snapshot_value(legacy_value).expect("legacy world");
    assert_eq!(decoded, expected);

    let mut duplicate_revision = base.clone();
    assert_eq!(duplicate_revision.pop(), Some('}'));
    duplicate_revision.push_str(",\"revision\":");
    duplicate_revision.push_str(&revision.to_string());
    duplicate_revision.push('}');
    let encoded = encode_raw_payload(
        duplicate_revision.as_bytes(),
        WORLD_SCHEMA_VERSION,
        revision,
    );
    let decoded = decode_world_snapshot(&encoded).expect("duplicate last-wins revision decodes");
    let legacy_value =
        serde_json::from_slice::<Value>(duplicate_revision.as_bytes()).expect("legacy value");
    let expected = World::from_snapshot_value(legacy_value).expect("legacy world");
    assert_eq!(decoded, expected);
}

#[test]
fn dual_invalid_encode_reports_invalid_revision_first() {
    let mut world = World::from_snapshot_value(fixture_value("v2_current.json"))
        .expect("fixture world decodes");
    world.schema_version = 0;
    world.revision = 0;
    let err = codec_err(encode_world_snapshot(&world).expect_err("dual invalid world"));
    assert!(
        matches!(err, CodecError::InvalidRevision(_)),
        "unexpected world error: {err:?}"
    );
    let value = json!({"schema_version": 0, "revision": 0});
    let err = codec_err(encode_snapshot_value(&value).expect_err("dual invalid value"));
    assert!(
        matches!(err, CodecError::InvalidRevision(_)),
        "unexpected value error: {err:?}"
    );
}

#[test]
fn legacy_v1_golden_fixture_migrates_through_codec_and_is_panic_free() {
    let value = fixture_value("v1_pre_bump.json");
    assert_eq!(value["schema_version"], json!(1));
    let encoded = encode_snapshot_value(&value).expect("encode v1");
    let raw_decoded = decode_snapshot_value(&encoded).expect("raw decode v1");
    assert_eq!(raw_decoded["schema_version"], json!(1));
    let world = decode_world_snapshot(&encoded).expect("decode v1 world");
    assert_eq!(world.schema_version, WORLD_SCHEMA_VERSION);
    assert!(world.catalog.skus.is_empty());

    // Old JSONB-style raw JSON bytes are rejected with a structured error.
    let raw_json = serde_json::to_vec(&value).expect("raw json");
    assert!(matches!(
        codec_err(decode_world_snapshot(&raw_json).expect_err("legacy raw json")),
        CodecError::InvalidMagic
    ));
    // Random garbage is rejected without panicking.
    assert!(decode_world_snapshot(b"goodbye").is_err());

    // Malformed payloads inside a valid envelope surface structured errors.
    let malformed = fixture_value("malformed_v1_truncated.json");
    let malformed_encoded = encode_snapshot_value(&malformed).expect("encode malformed");
    let err = decode_world_snapshot(&malformed_encoded).expect_err("malformed world rejected");
    assert!(matches!(err, StoreError::InvalidSnapshot(_)), "{err:?}");
}

#[test]
fn stored_world_preserves_metadata_and_decodes_after_encode() {
    let value = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 7,
        "payload": {"hello": "world"}
    });
    let stored = StoredWorld::from_world_value(value.clone(), 1234).expect("stored");
    assert_eq!(stored.revision, 7);
    assert_eq!(stored.saved_at_ms, 1234);
    assert_eq!(stored.schema_version, WORLD_SCHEMA_VERSION);
    assert_eq!(stored.format_version, SNAPSHOT_FORMAT_VERSION);
    assert_eq!(stored.codec, SNAPSHOT_CODEC_ZSTD);
    assert_eq!(
        stored.decoded_value().expect("decoded value"),
        value,
        "low-level value helper roundtrips"
    );
    let meta = inspect_snapshot(&stored.state).expect("meta");
    assert_eq!(meta.revision, 7);
    assert_eq!(meta.uncompressed_len, stored.uncompressed_bytes);
    assert_eq!(meta.fingerprint, stored.fingerprint);
    assert_eq!(meta.checksum, stored.checksum);
}

fn synthetic_world(base: &World, accounts: usize) -> World {
    let mut world = base.clone();
    world.profiles.clear();
    world.bots.bots.clear();
    let template = world
        .create_profile("Synthetic Template", Difficulty::Standard, None, T0)
        .expect("profile");
    world.profiles.clear();
    world.next_profile_serial = u64::try_from(accounts).expect("accounts fit") + 1;
    let skus: Vec<String> = world.catalog.skus.keys().take(4).cloned().collect();
    for index in 0..accounts {
        let mut profile = template.clone();
        profile.id = format!("synth_{index:05}");
        profile.name = format!("Synthetic Agent {index:05}");
        profile.balances.market_cents = 1_000_000 + i64::try_from(index).expect("fits") * 137;
        profile.balances.vault_cents = 500_000 + i64::try_from(index).expect("fits") * 113;
        for sku in &skus {
            profile.watchlist.insert(sku.clone());
        }
        profile.push_journal(
            T0,
            T0,
            "synthetic_birth",
            &format!("synthetic account {index:05} funded for codec scale"),
        );
        world.profiles.push(profile);

        let firm = BotFirm {
            id: format!("bot_{index:05}"),
            actor_id: format!("bot_actor_{index:05}"),
            name: format!("Synthetic Firm {index:05}"),
            archetype: "flipper".to_string(),
            status: "active".to_string(),
            capital_tier: 2,
            initial_capital_cents: 2_000_000,
            weekly_budget_cents: 1_000_000,
            weekly_spent_cents: i64::try_from(index).expect("fits") * 31,
            focus_skus: skus.clone(),
            home_categories: vec!["rifles".to_string(), "cases".to_string()],
            ..BotFirm::default()
        };
        world.bots.bots.insert(firm.id.clone(), firm);
    }
    world
}

#[test]
fn synthetic_1k_and_2k_account_snapshots_stay_under_32mb_compressed() {
    let base = full_world();
    for accounts in [1_000_usize, 2_000_usize] {
        let world = synthetic_world(&base, accounts);
        assert_eq!(world.profiles.len(), accounts);
        assert_eq!(world.bots.bots.len(), accounts);
        let encoded = encode_world_snapshot(&world).expect("encode synthetic world");
        let stored = StoredWorld::from_world(&world, T0).expect("stored synthetic");
        assert_eq!(encoded, stored.state);
        let uncompressed = stored.uncompressed_bytes;
        let compressed = u64::try_from(encoded.len()).expect("len fits");
        let ratio_bps = compressed.saturating_mul(10_000) / uncompressed.max(1);
        println!(
            "snapshot-size accounts={accounts} uncompressed_bytes={uncompressed} compressed_bytes={compressed} ratio_bps={ratio_bps}"
        );
        assert!(
            compressed < SNAPSHOT_SIZE_TARGET_BYTES,
            "{accounts} account snapshot compressed {compressed} bytes must be < {SNAPSHOT_SIZE_TARGET_BYTES}"
        );
        assert!(snapshot_within_size_target(&encoded));
        assert!(compressed < uncompressed, "codec must actually compress");
        let decoded = decode_snapshot_value(&encoded).expect("decode synthetic");
        assert_eq!(decoded["profiles"].as_array().map(Vec::len), Some(accounts));
    }
}
