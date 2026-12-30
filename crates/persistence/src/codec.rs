//! Deterministic compact snapshot codec (T46).
//!
//! The codec wraps the canonical serialized `engine::World` JSON snapshot in a
//! versioned binary envelope compressed with zstd. Persistence stays
//! independent of PostgreSQL storage representation: the codec owns the
//! envelope bytes, [`crate::StoredWorld`] carries them, and PostgreSQL stores
//! them in a `BYTEA` column.
//!
//! # Envelope format (format version 1)
//!
//! All multi-byte integers are big-endian.
//!
//! | Offset | Size | Field |
//! | ---: | ---: | --- |
//! | 0 | 8 | magic `V730SNAP` |
//! | 8 | 2 | envelope format version (`1`) |
//! | 10 | 1 | compression codec (`1` = zstd) |
//! | 11 | 1 | flags (`0`, reserved) |
//! | 12 | 4 | snapshot schema version (from `schema_version`) |
//! | 16 | 8 | snapshot revision (from `revision`) |
//! | 24 | 8 | uncompressed canonical JSON length in bytes |
//! | 32 | 8 | compressed payload length in bytes |
//! | 40 | 8 | FNV-1a 64-bit fingerprint of uncompressed canonical JSON |
//! | 48 | 4 | CRC-32 (IEEE) checksum of the compressed payload |
//! | 52 | N | zstd-compressed canonical JSON payload |
//!
//! Canonical JSON is `serde_json::to_vec(&Value)` (sorted object keys) so
//! repeated encodes are byte-identical and the fingerprint matches server
//! `snapshot_fingerprint` streaming output. Compression uses a fixed level
//! and no timestamps/random headers.

use engine::world::{OLDEST_SUPPORTED_SCHEMA_VERSION, WORLD_SCHEMA_VERSION, World};
use serde_json::Value;

use crate::error::StoreError;

/// Magic bytes at the start of every encoded snapshot envelope.
pub const SNAPSHOT_MAGIC: &[u8; 8] = b"V730SNAP";
/// Envelope format version written by this build.
pub const SNAPSHOT_FORMAT_VERSION: u16 = 1;
/// Envelope compression codec id for zstd.
pub const SNAPSHOT_CODEC_ZSTD: u8 = 1;
/// Fixed zstd compression level used for deterministic snapshots.
///
/// Level 1 favors encode speed while remaining deterministic and
/// format-compatible on decode.
pub const SNAPSHOT_COMPRESSION_LEVEL: i32 = 1;
/// Fixed envelope header length in bytes.
pub const SNAPSHOT_HEADER_LEN: usize = 52;
/// Maximum accepted uncompressed snapshot payload (`512 MiB`) to bound
/// decompression bombs before allocating/decompressing.
pub const MAX_SNAPSHOT_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum accepted compressed snapshot payload (`128 MiB`).
pub const MAX_SNAPSHOT_COMPRESSED_BYTES: u64 = 128 * 1024 * 1024;
/// Compressed stored-snapshot size target (`32 MiB`).
pub const SNAPSHOT_SIZE_TARGET_BYTES: u64 = 32 * 1024 * 1024;

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

const CRC32_TABLE: [u32; 256] = make_crc32_table();

#[allow(clippy::cast_possible_truncation)]
const fn make_crc32_table() -> [u32; 256] {
    let mut table = [0_u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            if crc & 1 == 1 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in bytes {
        let index = usize::try_from((crc ^ u32::from(byte)) & 0xFF).unwrap_or(0);
        crc = (crc >> 8) ^ CRC32_TABLE[index];
    }
    !crc
}

/// Structured codec errors; corrupted/truncated/unknown payloads never panic.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    /// Envelope shorter than the fixed header.
    #[error("snapshot header truncated: expected {expected} bytes, got {actual}")]
    TruncatedHeader {
        /// Required header size.
        expected: usize,
        /// Available bytes.
        actual: usize,
    },
    /// Envelope magic bytes are not `V730SNAP`.
    #[error("invalid snapshot magic")]
    InvalidMagic,
    /// Envelope format version is not supported by this build.
    #[error("unsupported snapshot envelope format version {found} (supported {supported})")]
    UnsupportedFormatVersion {
        /// Version found in the header.
        found: u16,
        /// Version supported by this build.
        supported: u16,
    },
    /// Compression codec id is unknown.
    #[error("unsupported snapshot compression codec {found}")]
    UnsupportedCodec {
        /// Codec id found in the header.
        found: u8,
    },
    /// Reserved header flags are non-zero.
    #[error("unsupported snapshot envelope flags 0x{flags:02x}")]
    UnsupportedFlags {
        /// Flags byte found in the header.
        flags: u8,
    },
    /// Snapshot schema version is outside the supported range.
    #[error("unsupported snapshot schema version {found} (supported {minimum}..={maximum})")]
    UnsupportedSchemaVersion {
        /// Schema version found in the header/payload.
        found: u32,
        /// Oldest supported schema version.
        minimum: u32,
        /// Newest supported schema version.
        maximum: u32,
    },
    /// Schema version field is not a valid positive integer.
    #[error("invalid snapshot schema_version: {0}")]
    InvalidSchemaVersion(String),
    /// Revision field is missing or not a positive integer.
    #[error("invalid snapshot revision: {0}")]
    InvalidRevision(String),
    /// Declared compressed length does not match available payload bytes.
    #[error("snapshot payload length mismatch: declared {declared} bytes, actual {actual} bytes")]
    LengthMismatch {
        /// Length declared in the header.
        declared: u64,
        /// Actual length observed.
        actual: u64,
    },
    /// Declared lengths exceed codec safety bounds.
    #[error("snapshot payload too large: {bytes} bytes exceeds limit {maximum}")]
    PayloadTooLarge {
        /// Declared or actual size.
        bytes: u64,
        /// Allowed maximum.
        maximum: u64,
    },
    /// Declared uncompressed length exceeds the decompression-bomb bound.
    #[error("snapshot decompression bomb rejected: declared {declared} bytes > limit {maximum}")]
    DecompressionBomb {
        /// Declared uncompressed length.
        declared: u64,
        /// Allowed maximum.
        maximum: u64,
    },
    /// CRC-32 checksum of compressed payload does not match the header.
    #[error("snapshot checksum mismatch: header 0x{expected:08x}, actual 0x{actual:08x}")]
    ChecksumMismatch {
        /// Checksum stored in the header.
        expected: u32,
        /// Checksum computed from compressed payload.
        actual: u32,
    },
    /// zstd compression failed.
    #[error("snapshot compression failed: {0}")]
    CompressionFailed(String),
    /// zstd decompression failed or payload was truncated/corrupt.
    #[error("snapshot decompression failed: {0}")]
    DecompressionFailed(String),
    /// FNV-1a fingerprint of uncompressed payload does not match the header.
    #[error("snapshot fingerprint mismatch: header 0x{expected:016x}, actual 0x{actual:016x}")]
    FingerprintMismatch {
        /// Fingerprint stored in the header.
        expected: u64,
        /// Fingerprint computed from uncompressed payload.
        actual: u64,
    },
    /// Payload JSON could not be serialized.
    #[error("snapshot serialization failed: {0}")]
    Serialization(String),
    /// Payload bytes were not valid UTF-8 JSON.
    #[error("snapshot payload is not valid JSON: {0}")]
    InvalidJson(String),
    /// Snapshot JSON payload must be an object.
    #[error("snapshot payload must be a JSON object")]
    NotAnObject,
    /// Required envelope payload field is missing or malformed.
    #[error("invalid snapshot payload field: {0}")]
    InvalidPayload(String),
    /// Envelope header schema version differs from the embedded payload.
    #[error("snapshot schema version mismatch: header {header}, payload {payload}")]
    SchemaMismatch {
        /// Schema version in the envelope header.
        header: u32,
        /// Schema version embedded in JSON.
        payload: u32,
    },
    /// Envelope header revision differs from the embedded payload.
    #[error("snapshot revision mismatch: header {header}, payload {payload}")]
    RevisionMismatch {
        /// Revision in the envelope header.
        header: u64,
        /// Revision embedded in JSON.
        payload: u64,
    },
}

/// Parsed and validated envelope header metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotEnvelopeMeta {
    /// Envelope format version.
    pub format_version: u16,
    /// Compression codec id.
    pub codec: u8,
    /// Reserved flags byte.
    pub flags: u8,
    /// Snapshot schema version.
    pub schema_version: u32,
    /// Snapshot revision.
    pub revision: u64,
    /// Uncompressed canonical JSON length in bytes.
    pub uncompressed_len: u64,
    /// Compressed payload length in bytes.
    pub compressed_len: u64,
    /// FNV-1a fingerprint of uncompressed JSON.
    pub fingerprint: u64,
    /// CRC-32 checksum of compressed payload.
    pub checksum: u32,
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

fn validate_supported_schema_version(version: u32) -> Result<(), StoreError> {
    if !(OLDEST_SUPPORTED_SCHEMA_VERSION..=WORLD_SCHEMA_VERSION).contains(&version) {
        return Err(CodecError::UnsupportedSchemaVersion {
            found: version,
            minimum: OLDEST_SUPPORTED_SCHEMA_VERSION,
            maximum: WORLD_SCHEMA_VERSION,
        }
        .into());
    }
    Ok(())
}

fn parse_header(bytes: &[u8]) -> Result<SnapshotEnvelopeMeta, StoreError> {
    if bytes.len() < SNAPSHOT_HEADER_LEN {
        return Err(CodecError::TruncatedHeader {
            expected: SNAPSHOT_HEADER_LEN,
            actual: bytes.len(),
        }
        .into());
    }
    if &bytes[..8] != SNAPSHOT_MAGIC {
        return Err(CodecError::InvalidMagic.into());
    }
    let format_version = read_u16(bytes, 8);
    if format_version != SNAPSHOT_FORMAT_VERSION {
        return Err(CodecError::UnsupportedFormatVersion {
            found: format_version,
            supported: SNAPSHOT_FORMAT_VERSION,
        }
        .into());
    }
    let codec = bytes[10];
    if codec != SNAPSHOT_CODEC_ZSTD {
        return Err(CodecError::UnsupportedCodec { found: codec }.into());
    }
    let flags = bytes[11];
    if flags != 0 {
        return Err(CodecError::UnsupportedFlags { flags }.into());
    }
    let schema_version = read_u32(bytes, 12);
    if schema_version == 0 {
        return Err(CodecError::UnsupportedSchemaVersion {
            found: schema_version,
            minimum: OLDEST_SUPPORTED_SCHEMA_VERSION,
            maximum: WORLD_SCHEMA_VERSION,
        }
        .into());
    }
    let revision = read_u64(bytes, 16);
    if revision == 0 {
        return Err(
            CodecError::InvalidRevision("revision must be a positive integer".to_string()).into(),
        );
    }
    let uncompressed_len = read_u64(bytes, 24);
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::DecompressionBomb {
            declared: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        }
        .into());
    }
    if uncompressed_len == 0 {
        return Err(CodecError::InvalidPayload(
            "uncompressed payload length must be positive".to_string(),
        )
        .into());
    }
    let compressed_len = read_u64(bytes, 32);
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        }
        .into());
    }
    let actual_payload_len = u64::try_from(bytes.len() - SNAPSHOT_HEADER_LEN).map_err(|_| {
        CodecError::PayloadTooLarge {
            bytes: u64::MAX,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        }
    })?;
    if compressed_len != actual_payload_len {
        return Err(CodecError::LengthMismatch {
            declared: compressed_len,
            actual: actual_payload_len,
        }
        .into());
    }
    let fingerprint = read_u64(bytes, 40);
    let checksum = read_u32(bytes, 48);
    let payload = &bytes[SNAPSHOT_HEADER_LEN..];
    let actual_checksum = crc32(payload);
    if checksum != actual_checksum {
        return Err(CodecError::ChecksumMismatch {
            expected: checksum,
            actual: actual_checksum,
        }
        .into());
    }
    Ok(SnapshotEnvelopeMeta {
        format_version,
        codec,
        flags,
        schema_version,
        revision,
        uncompressed_len,
        compressed_len,
        fingerprint,
        checksum,
    })
}

/// Parses and validates an envelope header (including schema range, lengths
/// and compressed-payload checksum) without decompressing the payload.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] for corrupt/truncated/
/// unknown envelopes.
pub fn inspect_snapshot(bytes: &[u8]) -> Result<SnapshotEnvelopeMeta, StoreError> {
    let meta = parse_header(bytes)?;
    validate_supported_schema_version(meta.schema_version)?;
    Ok(meta)
}

/// Parses and validates only the fixed 52-byte snapshot envelope header
/// prefix (used by PostgreSQL journal append to read the checkpoint schema
/// without transferring the compressed payload).
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] for a truncated or
/// invalid header prefix.
#[allow(clippy::too_many_lines)]
pub fn inspect_snapshot_header(bytes: &[u8]) -> Result<SnapshotEnvelopeMeta, StoreError> {
    if bytes.len() < SNAPSHOT_HEADER_LEN {
        return Err(CodecError::TruncatedHeader {
            expected: SNAPSHOT_HEADER_LEN,
            actual: bytes.len(),
        }
        .into());
    }
    if &bytes[..8] != SNAPSHOT_MAGIC {
        return Err(CodecError::InvalidMagic.into());
    }
    let format_version = read_u16(bytes, 8);
    if format_version != SNAPSHOT_FORMAT_VERSION {
        return Err(CodecError::UnsupportedFormatVersion {
            found: format_version,
            supported: SNAPSHOT_FORMAT_VERSION,
        }
        .into());
    }
    let codec = bytes[10];
    if codec != SNAPSHOT_CODEC_ZSTD {
        return Err(CodecError::UnsupportedCodec { found: codec }.into());
    }
    let flags = bytes[11];
    if flags != 0 {
        return Err(CodecError::UnsupportedFlags { flags }.into());
    }
    let schema_version = read_u32(bytes, 12);
    if schema_version == 0 {
        return Err(CodecError::InvalidSchemaVersion(
            "snapshot schema version must be positive".to_string(),
        )
        .into());
    }
    let revision = read_u64(bytes, 16);
    if revision == 0 {
        return Err(
            CodecError::InvalidRevision("snapshot revision must be positive".to_string()).into(),
        );
    }
    let uncompressed_len = read_u64(bytes, 24);
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::DecompressionBomb {
            declared: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        }
        .into());
    }
    let compressed_len = read_u64(bytes, 32);
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        }
        .into());
    }
    let fingerprint = read_u64(bytes, 40);
    let checksum = read_u32(bytes, 48);
    validate_supported_schema_version(schema_version)?;
    Ok(SnapshotEnvelopeMeta {
        format_version,
        codec,
        flags,
        schema_version,
        revision,
        uncompressed_len,
        compressed_len,
        fingerprint,
        checksum,
    })
}

/// Encodes a snapshot JSON value into the deterministic compressed envelope,
/// returning both bytes and header metadata.
///
/// Schema versions newer than this build are permitted at encode time only so
/// tests can construct future-schema fixtures; decoding rejects them.
pub(crate) fn encode_snapshot_envelope(
    value: &Value,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    let Some(object) = value.as_object() else {
        return Err(CodecError::NotAnObject.into());
    };
    let revision = object
        .get("revision")
        .and_then(Value::as_u64)
        .filter(|revision| *revision >= 1)
        .ok_or_else(|| {
            CodecError::InvalidRevision("revision must be a positive integer".to_string())
        })?;
    let schema_version = match object.get("schema_version") {
        Some(raw) => raw
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .filter(|version| *version >= 1)
            .ok_or_else(|| {
                CodecError::InvalidSchemaVersion(format!(
                    "expected a positive integer, found {raw}"
                ))
            })?,
        None => WORLD_SCHEMA_VERSION,
    };
    let uncompressed =
        serde_json::to_vec(value).map_err(|err| CodecError::Serialization(err.to_string()))?;
    let fingerprint = fnv1a(&uncompressed);
    encode_canonical_envelope(&uncompressed, fingerprint, schema_version, revision)
}

fn validate_envelope_bounds(
    uncompressed_len: u64,
    schema_version: u32,
    revision: u64,
) -> Result<(), StoreError> {
    if schema_version == 0 {
        return Err(CodecError::InvalidSchemaVersion(
            "expected a positive integer, found 0".to_string(),
        )
        .into());
    }
    if revision == 0 {
        return Err(
            CodecError::InvalidRevision("revision must be a positive integer".to_string()).into(),
        );
    }
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        }
        .into());
    }
    Ok(())
}

fn build_envelope(
    compressed: &[u8],
    uncompressed_len: u64,
    fingerprint: u64,
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    let compressed_len =
        u64::try_from(compressed.len()).map_err(|_| CodecError::PayloadTooLarge {
            bytes: u64::MAX,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        })?;
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        }
        .into());
    }
    let checksum = crc32(compressed);
    let meta = SnapshotEnvelopeMeta {
        format_version: SNAPSHOT_FORMAT_VERSION,
        codec: SNAPSHOT_CODEC_ZSTD,
        flags: 0,
        schema_version,
        revision,
        uncompressed_len,
        compressed_len,
        fingerprint,
        checksum,
    };
    let total_len =
        SNAPSHOT_HEADER_LEN
            .checked_add(compressed.len())
            .ok_or(CodecError::PayloadTooLarge {
                bytes: u64::MAX,
                maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
            })?;
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(SNAPSHOT_MAGIC);
    out.extend_from_slice(&meta.format_version.to_be_bytes());
    out.push(meta.codec);
    out.push(meta.flags);
    out.extend_from_slice(&meta.schema_version.to_be_bytes());
    out.extend_from_slice(&meta.revision.to_be_bytes());
    out.extend_from_slice(&meta.uncompressed_len.to_be_bytes());
    out.extend_from_slice(&meta.compressed_len.to_be_bytes());
    out.extend_from_slice(&meta.fingerprint.to_be_bytes());
    out.extend_from_slice(&meta.checksum.to_be_bytes());
    out.extend_from_slice(compressed);
    Ok((out, meta))
}

pub(crate) fn encode_canonical_envelope(
    uncompressed: &[u8],
    fingerprint: u64,
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    let uncompressed_len =
        u64::try_from(uncompressed.len()).map_err(|_| CodecError::PayloadTooLarge {
            bytes: u64::MAX,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        })?;
    validate_envelope_bounds(uncompressed_len, schema_version, revision)?;
    let compressed = zstd::bulk::compress(uncompressed, SNAPSHOT_COMPRESSION_LEVEL)
        .map_err(|err| CodecError::CompressionFailed(err.to_string()))?;
    build_envelope(
        &compressed,
        uncompressed_len,
        fingerprint,
        schema_version,
        revision,
    )
}

pub(crate) fn encode_canonical_envelope_with_hash(
    uncompressed: &[u8],
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    let uncompressed_len =
        u64::try_from(uncompressed.len()).map_err(|_| CodecError::PayloadTooLarge {
            bytes: u64::MAX,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        })?;
    validate_envelope_bounds(uncompressed_len, schema_version, revision)?;
    // Compression and the sequential FNV pass both read the same immutable
    // bytes; overlap them on a scoped worker thread.
    let (compressed, fingerprint) = std::thread::scope(|scope| {
        let hash_handle = scope.spawn(|| fnv1a(uncompressed));
        let compressed = zstd::bulk::compress(uncompressed, SNAPSHOT_COMPRESSION_LEVEL)
            .map_err(|err| CodecError::CompressionFailed(err.to_string()))?;
        let fingerprint = hash_handle.join().map_err(|_| {
            CodecError::CompressionFailed("snapshot fingerprint worker panicked".to_string())
        })?;
        Ok::<_, StoreError>((compressed, fingerprint))
    })?;
    build_envelope(
        &compressed,
        uncompressed_len,
        fingerprint,
        schema_version,
        revision,
    )
}

/// Encodes a snapshot JSON value into the deterministic compressed envelope.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] when the value is not a
/// JSON object with a positive `revision`, exceeds size bounds, or fails
/// serialization/compression.
pub fn encode_snapshot_value(value: &Value) -> Result<Vec<u8>, StoreError> {
    encode_snapshot_envelope(value).map(|(bytes, _)| bytes)
}

/// Encodes an engine [`World`] snapshot through the direct canonical JSON
/// encoder, overlapping FNV fingerprinting with zstd compression.
///
/// # Errors
///
/// Returns [`StoreError::InvalidSnapshot`] when the world cannot be serialized
/// or a structured codec error when the envelope cannot be built.
pub fn encode_world_snapshot(world: &World) -> Result<Vec<u8>, StoreError> {
    let bytes = crate::canonical::canonical_world_bytes(world)
        .map_err(|err| StoreError::InvalidSnapshot(err.to_string()))?;
    let (encoded, _) =
        encode_canonical_envelope_with_hash(&bytes, world.schema_version, world.revision)?;
    Ok(encoded)
}

fn decompress_and_verify(bytes: &[u8]) -> Result<(SnapshotEnvelopeMeta, Vec<u8>), StoreError> {
    let meta = inspect_snapshot(bytes)?;
    let payload = &bytes[SNAPSHOT_HEADER_LEN..];
    let capacity =
        usize::try_from(meta.uncompressed_len).map_err(|_| CodecError::DecompressionBomb {
            declared: meta.uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        })?;
    let uncompressed = zstd::bulk::decompress(payload, capacity)
        .map_err(|err| CodecError::DecompressionFailed(err.to_string()))?;
    let actual_len =
        u64::try_from(uncompressed.len()).map_err(|_| CodecError::DecompressionBomb {
            declared: u64::MAX,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        })?;
    if actual_len != meta.uncompressed_len {
        return Err(CodecError::LengthMismatch {
            declared: meta.uncompressed_len,
            actual: actual_len,
        }
        .into());
    }
    let actual_fingerprint = fnv1a(&uncompressed);
    if actual_fingerprint != meta.fingerprint {
        return Err(CodecError::FingerprintMismatch {
            expected: meta.fingerprint,
            actual: actual_fingerprint,
        }
        .into());
    }
    Ok((meta, uncompressed))
}

fn parse_and_validate_snapshot_value(
    meta: &SnapshotEnvelopeMeta,
    uncompressed: &[u8],
) -> Result<Value, StoreError> {
    let value: Value = serde_json::from_slice(uncompressed)
        .map_err(|err| CodecError::InvalidJson(err.to_string()))?;
    let Some(object) = value.as_object() else {
        return Err(CodecError::NotAnObject.into());
    };
    let payload_revision = object
        .get("revision")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            CodecError::InvalidPayload("snapshot payload missing integer revision".to_string())
        })?;
    if payload_revision != meta.revision {
        return Err(CodecError::RevisionMismatch {
            header: meta.revision,
            payload: payload_revision,
        }
        .into());
    }
    if let Some(raw_schema) = object.get("schema_version") {
        let payload_schema = raw_schema
            .as_u64()
            .and_then(|schema| u32::try_from(schema).ok())
            .ok_or_else(|| {
                CodecError::InvalidPayload(
                    "snapshot payload schema_version is not a non-negative integer".to_string(),
                )
            })?;
        if payload_schema != meta.schema_version {
            return Err(CodecError::SchemaMismatch {
                header: meta.schema_version,
                payload: payload_schema,
            }
            .into());
        }
    }
    Ok(value)
}

/// Decodes an envelope into its raw snapshot JSON value without applying
/// engine schema migrations.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] for corrupted,
/// truncated, unknown or inconsistent envelopes.
pub fn decode_snapshot_value(bytes: &[u8]) -> Result<Value, StoreError> {
    let (meta, uncompressed) = decompress_and_verify(bytes)?;
    parse_and_validate_snapshot_value(&meta, &uncompressed)
}

/// Decodes an envelope into an engine [`World`], applying ordered schema
/// migrations and intrinsic invariant validation.
///
/// Current-schema payloads are deserialized directly into [`World`] (avoiding
/// an intermediate [`Value`] tree) when that succeeds; older schemas,
/// malformed payloads and any direct-parse failure use the canonical
/// [`Value`] path with identical validation/error semantics.
///
/// # Errors
///
/// Returns a structured codec error for corrupt/malformed envelopes or
/// [`StoreError::InvalidSnapshot`] when the payload is not a valid world.
pub fn decode_world_snapshot(bytes: &[u8]) -> Result<World, StoreError> {
    let (meta, uncompressed) = decompress_and_verify(bytes)?;
    if meta.schema_version == WORLD_SCHEMA_VERSION
        && let Ok(world) = serde_json::from_slice::<World>(&uncompressed)
    {
        if world.revision != meta.revision {
            return Err(CodecError::RevisionMismatch {
                header: meta.revision,
                payload: world.revision,
            }
            .into());
        }
        if world.schema_version != meta.schema_version {
            return Err(CodecError::SchemaMismatch {
                header: meta.schema_version,
                payload: world.schema_version,
            }
            .into());
        }
        return world
            .hydrate_and_validate_snapshot()
            .map_err(|err| StoreError::InvalidSnapshot(err.to_string()));
    }
    let value = parse_and_validate_snapshot_value(&meta, &uncompressed)?;
    World::from_snapshot_value(value).map_err(|err| StoreError::InvalidSnapshot(err.to_string()))
}

/// Whether encoded snapshot bytes satisfy the `< 32 MiB` compressed size
/// budget.
#[must_use]
pub fn snapshot_within_size_target(bytes: &[u8]) -> bool {
    u64::try_from(bytes.len()).is_ok_and(|len| len < SNAPSHOT_SIZE_TARGET_BYTES)
}
