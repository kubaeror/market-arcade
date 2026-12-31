//! World snapshot/delta codec parity tests moved from persistence in B4-3a.
//!
//! Exercises the engine `snapshot` World wrappers over `snapshot-codec`:
//! golden current snapshot roundtrip, deterministic zstd encoding, schema
//! bounds/error parity, v1 migration and `WorldDelta` encode/decode/apply.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use domain::enums::Difficulty;
use engine::sim::bots::BotFirm;
use engine::snapshot::{
    CodecError, DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, SNAPSHOT_CODEC_ZSTD,
    SNAPSHOT_COMPRESSION_LEVEL, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN,
    SNAPSHOT_SIZE_TARGET_BYTES, SnapshotError, apply_world_delta_to_value,
    canonical_world_snapshot, decode_snapshot_value, decode_world_delta, decode_world_snapshot,
    encode_snapshot_value, encode_world_delta, encode_world_snapshot, inspect_delta,
    inspect_snapshot, snapshot_within_size_target,
};
use engine::world::{WORLD_SCHEMA_VERSION, World, WorldDelta, initialize_new_world};
use serde_json::{Value, json};

const T0: i64 = 1_700_000_000_000;

fn full_world() -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::repository_data_dir());
    initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world initializes")
}

fn fixture_value(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/snapshots")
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

fn codec_err(err: SnapshotError) -> CodecError {
    match err {
        SnapshotError::Codec(err) => err,
        other => panic!("expected SnapshotError::Codec, got {other:?}"),
    }
}

fn encode_raw_payload(uncompressed: &[u8], schema_version: u32, revision: u64) -> Vec<u8> {
    snapshot_codec::encode_canonical_envelope(
        uncompressed,
        fnv1a(uncompressed),
        schema_version,
        revision,
    )
    .expect("encode raw payload envelope")
    .0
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

    let first = encode_snapshot_value(&value).expect("encode golden");
    let second = encode_snapshot_value(&value).expect("encode golden again");
    assert_eq!(first, second, "encode must be deterministic");
    let meta = inspect_snapshot(&first).expect("inspect envelope");
    let revision = value["revision"].as_u64().expect("fixture revision");
    assert_eq!(meta.revision, revision);
    assert_eq!(meta.schema_version, WORLD_SCHEMA_VERSION);
    assert_eq!(meta.format_version, SNAPSHOT_FORMAT_VERSION);
    assert_eq!(meta.codec, SNAPSHOT_CODEC_ZSTD);
    assert!(meta.uncompressed_len > 0);
    assert!(
        first.len() < usize::try_from(meta.uncompressed_len).expect("uncompressed fits"),
        "encoded envelope must be smaller than uncompressed JSON"
    );
    let uncompressed = serde_json::to_vec(&value).expect("canonical json");
    assert_eq!(meta.uncompressed_len, uncompressed.len() as u64);
    assert_eq!(meta.fingerprint, fnv1a(&uncompressed));
    assert!(meta.checksum != 0);
    assert!(first.len() >= SNAPSHOT_HEADER_LEN);
    assert_eq!(
        meta.compressed_len,
        first.len() as u64 - SNAPSHOT_HEADER_LEN as u64
    );

    let decoded_value = decode_snapshot_value(&first).expect("decode golden value");
    assert_eq!(decoded_value, value);
    let world = decode_world_snapshot(&first).expect("decode golden world");
    let expected = World::from_snapshot_value(value.clone()).expect("decode expected world");
    assert_eq!(world, expected);
    let reencoded = encode_world_snapshot(&world).expect("re-encode decoded world");
    assert_eq!(reencoded, first, "re-encode must be byte-identical");
}

#[test]
fn zstd_level_1_encoding_is_deterministic_and_roundtrips() {
    assert_eq!(SNAPSHOT_COMPRESSION_LEVEL, 1);
    let value = fixture_value("v2_current.json");
    let first = encode_snapshot_value(&value).expect("encode level 1");
    let second = encode_snapshot_value(&value).expect("encode level 1 again");
    assert_eq!(
        first, second,
        "fixed zstd level 1 encoding must be byte-deterministic"
    );
    assert_eq!(
        decode_snapshot_value(&first).expect("decode level 1 value"),
        value
    );
    let world = decode_world_snapshot(&first).expect("decode level 1 world");
    let reencoded = encode_world_snapshot(&world).expect("re-encode level 1 world");
    assert_eq!(reencoded, first);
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
    let canonical = canonical_world_snapshot(&world).expect("canonical snapshot");
    let value_bytes = serde_json::to_vec(&value).expect("legacy value bytes");
    assert_eq!(canonical.bytes, value_bytes);
    assert_eq!(canonical.fingerprint, fnv1a(&value_bytes));
    assert!(
        value.get("armory_offer_cache").is_some(),
        "fresh full world snapshot must carry armory_offer_cache"
    );
    let encoded = encode_world_snapshot(&world).expect("encode full world");
    let meta = inspect_snapshot(&encoded).expect("inspect full world");
    assert_eq!(meta.fingerprint, fnv1a(&value_bytes));
    assert_eq!(
        meta.uncompressed_len,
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
    assert!(matches!(err, SnapshotError::InvalidSnapshot(_)), "{err:?}");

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
    let crafted = encode_raw_payload(&uncompressed, WORLD_SCHEMA_VERSION, revision);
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
        let raw_error =
            decode_snapshot_value(&encoded).expect_err("raw decode must match legacy rejection");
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
    let err = encode_snapshot_value(&value).expect_err("dual invalid value");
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
    assert!(matches!(err, SnapshotError::InvalidSnapshot(_)), "{err:?}");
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
        let meta = inspect_snapshot(&encoded).expect("inspect synthetic world");
        let uncompressed = meta.uncompressed_len;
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
fn delta_envelope_encodes_deterministically_and_roundtrips() {
    let delta = sample_delta(7, 8);
    let (first_state, first_meta) = encode_world_delta(&delta, WORLD_SCHEMA_VERSION).unwrap();
    let (second_state, _) = encode_world_delta(&delta, WORLD_SCHEMA_VERSION).unwrap();
    assert_eq!(
        first_state, second_state,
        "envelope bytes must be deterministic"
    );
    assert_eq!(first_meta.base_revision, 7);
    assert_eq!(first_meta.revision, 8);
    assert!(first_meta.uncompressed_len > 0);
    let stored_bytes = u64::try_from(first_state.len()).expect("len fits");
    assert!(stored_bytes > 0);
    assert!(stored_bytes <= first_meta.uncompressed_len + DELTA_HEADER_LEN as u64);
    assert_eq!(decode_world_delta(&first_state).unwrap(), delta);
    let meta = inspect_delta(&first_state).unwrap();
    assert_eq!(meta.format_version, DELTA_FORMAT_VERSION);
    assert_eq!(meta.base_revision, 7);
    assert_eq!(meta.revision, 8);
    assert_eq!(meta.fingerprint, first_meta.fingerprint);
    assert_eq!(meta.checksum, first_meta.checksum);
    assert_eq!(&first_state[..8], DELTA_MAGIC);
    assert!(first_state.len() > DELTA_HEADER_LEN);
    let decoded = decode_world_delta(&first_state).unwrap();
    assert_eq!(decoded, delta);

    let mut value = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 7,
        "snapshot_meta": {"catalog_version": "old"}
    });
    World::apply_delta_value(&mut value, &decoded).unwrap();
    assert_eq!(value["revision"], json!(8));
    assert_eq!(value["world_time_ms"], json!(123_456_i64));
    assert!(value.get("snapshot_meta").is_none());

    let mut via_helper = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 7,
        "snapshot_meta": {"catalog_version": "old"}
    });
    apply_world_delta_to_value(&mut via_helper, &decoded).unwrap();
    assert_eq!(via_helper, value);

    let stale = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 6
    });
    let mut stale = stale;
    assert!(World::apply_delta_value(&mut stale, &decoded).is_err());
}

#[test]
fn delta_envelope_rejects_corruption_truncation_and_bad_revisions() {
    let delta = sample_delta(2, 3);
    let (encoded, _) = encode_world_delta(&delta, WORLD_SCHEMA_VERSION).unwrap();

    let mut bad_magic = encoded.clone();
    bad_magic[0] ^= 0xFF;
    assert!(matches!(
        inspect_delta(&bad_magic).unwrap_err(),
        CodecError::InvalidMagic
    ));

    assert!(matches!(
        inspect_delta(&encoded[..DELTA_HEADER_LEN - 1]).unwrap_err(),
        CodecError::TruncatedHeader { .. }
    ));
    assert!(matches!(
        inspect_delta(&encoded[..DELTA_HEADER_LEN]).unwrap_err(),
        CodecError::LengthMismatch { .. }
    ));

    let mut bad_checksum = encoded.clone();
    let last = bad_checksum.len() - 1;
    bad_checksum[last] ^= 0x01;
    assert!(matches!(
        inspect_delta(&bad_checksum).unwrap_err(),
        CodecError::ChecksumMismatch { .. }
    ));

    let mut future_schema = encoded.clone();
    future_schema[12..16].copy_from_slice(&u32::MAX.to_be_bytes());
    // Recompute checksum isn't needed to observe header schema rejection.
    assert!(matches!(
        inspect_delta(&future_schema).unwrap_err(),
        CodecError::UnsupportedSchemaVersion { .. }
    ));

    let invalid_order = WorldDelta {
        base_revision: 5,
        revision: 5,
        sets: BTreeMap::new(),
        removes: Vec::new(),
    };
    let Err(err) = encode_world_delta(&invalid_order, WORLD_SCHEMA_VERSION) else {
        panic!("equal base/revision must be rejected");
    };
    assert!(matches!(err, CodecError::InvalidRevision(_)));

    let mut empty_sets = BTreeMap::new();
    empty_sets.insert("revision".to_string(), json!(2));
    let empty = WorldDelta {
        base_revision: 1,
        revision: 2,
        sets: empty_sets,
        removes: Vec::new(),
    };
    let (stored_state, _) =
        encode_world_delta(&empty, WORLD_SCHEMA_VERSION).expect("empty overwrite still encodes");
    assert_eq!(decode_world_delta(&stored_state).unwrap(), empty);
    let mut base = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 1
    });
    World::apply_delta_value(&mut base, &empty).unwrap();
    assert_eq!(base["revision"], json!(2));
}

#[test]
fn delta_schema_mismatch_and_invalid_apply_leave_base_untouched() {
    let mut mismatched_payload = sample_delta(1, 2);
    mismatched_payload
        .sets
        .insert("schema_version".to_string(), json!(1));
    let err = encode_world_delta(&mismatched_payload, WORLD_SCHEMA_VERSION)
        .expect_err("payload schema mismatch must be rejected");
    assert!(matches!(err, CodecError::SchemaMismatch { .. }));

    let mut valid_payload = sample_delta(1, 2);
    valid_payload.sets.insert("revision".to_string(), json!(2));
    valid_payload
        .sets
        .insert("schema_version".to_string(), json!(WORLD_SCHEMA_VERSION));
    let (stored_state, _) = encode_world_delta(&valid_payload, WORLD_SCHEMA_VERSION)
        .expect("matching payload schema encodes");
    assert_eq!(decode_world_delta(&stored_state).unwrap(), valid_payload);

    let mut base = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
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
    assert!(World::apply_delta_value(&mut base, &bad_order).is_err());
    assert_eq!(base, untouched);
    let missing_revision = engine::world::WorldDelta {
        base_revision: 2,
        revision: 3,
        sets: BTreeMap::new(),
        removes: Vec::new(),
    };
    assert!(World::apply_delta_value(&mut base, &missing_revision).is_err());
    assert_eq!(base, untouched);
    let removes_revision = engine::world::WorldDelta {
        base_revision: 2,
        revision: 3,
        sets: BTreeMap::new(),
        removes: vec!["revision".to_string()],
    };
    assert!(World::apply_delta_value(&mut base, &removes_revision).is_err());
    assert_eq!(base, untouched);
}
