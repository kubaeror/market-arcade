//! T46 compact versioned snapshot codec tests: generic raw-value corruption
//! and stored-world wrapper coverage. World-specific golden/migration/size
//! tests moved to `crates/engine/tests/snapshot_codec_parity.rs` in B4-3a.

use std::path::Path;

use engine::world::WORLD_SCHEMA_VERSION;
use persistence::codec::{
    CodecError, MAX_SNAPSHOT_UNCOMPRESSED_BYTES, SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL,
    SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN, decode_snapshot_value, encode_snapshot_value,
    inspect_snapshot,
};
use persistence::{StoreError, StoredWorld};
use serde_json::{Value, json};

fn fixture_value(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/fixtures/snapshots")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {name}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse {name}: {err}"))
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
