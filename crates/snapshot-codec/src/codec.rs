//! Deterministic compact snapshot envelope codec (T46).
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

use serde_json::Value;

use crate::error::CodecError;
use crate::hash::{crc32, fnv1a};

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

/// Inclusive supported snapshot schema version range.
///
/// `snapshot-codec` is engine-agnostic and never hard-codes engine schema
/// constants; callers pass their supported bounds into inspect/decode/encode
/// APIs and get [`CodecError::UnsupportedSchemaVersion`] carrying these
/// bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaBounds {
    /// Oldest supported schema version.
    pub min: u32,
    /// Newest supported schema version.
    pub max: u32,
}

impl SchemaBounds {
    /// Creates an inclusive schema version range `min..=max`.
    #[must_use]
    pub const fn new(min: u32, max: u32) -> Self {
        Self { min, max }
    }

    /// Whether `version` lies inside `min..=max`.
    #[must_use]
    pub const fn contains(self, version: u32) -> bool {
        version >= self.min && version <= self.max
    }

    /// Validates `version` against these bounds.
    ///
    /// # Errors
    ///
    /// Returns [`CodecError::UnsupportedSchemaVersion`] with these bounds when
    /// `version` is outside `min..=max`.
    pub fn validate(self, version: u32) -> Result<(), CodecError> {
        if self.contains(version) {
            Ok(())
        } else {
            Err(CodecError::UnsupportedSchemaVersion {
                found: version,
                minimum: self.min,
                maximum: self.max,
            })
        }
    }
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

fn parse_header(bytes: &[u8], bounds: SchemaBounds) -> Result<SnapshotEnvelopeMeta, CodecError> {
    if bytes.len() < SNAPSHOT_HEADER_LEN {
        return Err(CodecError::TruncatedHeader {
            expected: SNAPSHOT_HEADER_LEN,
            actual: bytes.len(),
        });
    }
    if &bytes[..8] != SNAPSHOT_MAGIC {
        return Err(CodecError::InvalidMagic);
    }
    let format_version = read_u16(bytes, 8);
    if format_version != SNAPSHOT_FORMAT_VERSION {
        return Err(CodecError::UnsupportedFormatVersion {
            found: format_version,
            supported: SNAPSHOT_FORMAT_VERSION,
        });
    }
    let codec = bytes[10];
    if codec != SNAPSHOT_CODEC_ZSTD {
        return Err(CodecError::UnsupportedCodec { found: codec });
    }
    let flags = bytes[11];
    if flags != 0 {
        return Err(CodecError::UnsupportedFlags { flags });
    }
    let schema_version = read_u32(bytes, 12);
    if schema_version == 0 {
        return Err(CodecError::UnsupportedSchemaVersion {
            found: schema_version,
            minimum: bounds.min,
            maximum: bounds.max,
        });
    }
    let revision = read_u64(bytes, 16);
    if revision == 0 {
        return Err(CodecError::InvalidRevision(
            "revision must be a positive integer".to_string(),
        ));
    }
    let uncompressed_len = read_u64(bytes, 24);
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::DecompressionBomb {
            declared: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        });
    }
    if uncompressed_len == 0 {
        return Err(CodecError::InvalidPayload(
            "uncompressed payload length must be positive".to_string(),
        ));
    }
    let compressed_len = read_u64(bytes, 32);
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        });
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
        });
    }
    let fingerprint = read_u64(bytes, 40);
    let checksum = read_u32(bytes, 48);
    let payload = &bytes[SNAPSHOT_HEADER_LEN..];
    let actual_checksum = crc32(payload);
    if checksum != actual_checksum {
        return Err(CodecError::ChecksumMismatch {
            expected: checksum,
            actual: actual_checksum,
        });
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
/// Returns a structured [`CodecError`] for corrupt/truncated/unknown envelopes
/// or a schema version outside `bounds`.
pub fn inspect_snapshot(
    bytes: &[u8],
    bounds: SchemaBounds,
) -> Result<SnapshotEnvelopeMeta, CodecError> {
    let meta = parse_header(bytes, bounds)?;
    bounds.validate(meta.schema_version)?;
    Ok(meta)
}

/// Parses and validates only the fixed 52-byte snapshot envelope header
/// prefix (used by PostgreSQL journal append to read the checkpoint schema
/// without transferring the compressed payload).
///
/// # Errors
///
/// Returns a structured [`CodecError`] for a truncated or invalid header
/// prefix.
#[allow(clippy::too_many_lines)]
pub fn inspect_snapshot_header(
    bytes: &[u8],
    bounds: SchemaBounds,
) -> Result<SnapshotEnvelopeMeta, CodecError> {
    if bytes.len() < SNAPSHOT_HEADER_LEN {
        return Err(CodecError::TruncatedHeader {
            expected: SNAPSHOT_HEADER_LEN,
            actual: bytes.len(),
        });
    }
    if &bytes[..8] != SNAPSHOT_MAGIC {
        return Err(CodecError::InvalidMagic);
    }
    let format_version = read_u16(bytes, 8);
    if format_version != SNAPSHOT_FORMAT_VERSION {
        return Err(CodecError::UnsupportedFormatVersion {
            found: format_version,
            supported: SNAPSHOT_FORMAT_VERSION,
        });
    }
    let codec = bytes[10];
    if codec != SNAPSHOT_CODEC_ZSTD {
        return Err(CodecError::UnsupportedCodec { found: codec });
    }
    let flags = bytes[11];
    if flags != 0 {
        return Err(CodecError::UnsupportedFlags { flags });
    }
    let schema_version = read_u32(bytes, 12);
    if schema_version == 0 {
        return Err(CodecError::InvalidSchemaVersion(
            "snapshot schema version must be positive".to_string(),
        ));
    }
    let revision = read_u64(bytes, 16);
    if revision == 0 {
        return Err(CodecError::InvalidRevision(
            "snapshot revision must be positive".to_string(),
        ));
    }
    let uncompressed_len = read_u64(bytes, 24);
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::DecompressionBomb {
            declared: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        });
    }
    let compressed_len = read_u64(bytes, 32);
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        });
    }
    let fingerprint = read_u64(bytes, 40);
    let checksum = read_u32(bytes, 48);
    bounds.validate(schema_version)?;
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
/// tests can construct future-schema fixtures; decoding rejects them. When
/// `schema_version` is absent, `bounds.max` (the newest supported schema) is
/// used.
///
/// # Errors
///
/// Returns a structured [`CodecError`] when the value is not a JSON object
/// with a positive `revision`, exceeds size bounds, or fails
/// serialization/compression.
pub fn encode_snapshot_envelope(
    value: &Value,
    bounds: SchemaBounds,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), CodecError> {
    let Some(object) = value.as_object() else {
        return Err(CodecError::NotAnObject);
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
        None => bounds.max,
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
) -> Result<(), CodecError> {
    if revision == 0 {
        return Err(CodecError::InvalidRevision(
            "revision must be a positive integer".to_string(),
        ));
    }
    if schema_version == 0 {
        return Err(CodecError::InvalidSchemaVersion(
            "expected a positive integer, found 0".to_string(),
        ));
    }
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        });
    }
    Ok(())
}

fn build_envelope(
    compressed: &[u8],
    uncompressed_len: u64,
    fingerprint: u64,
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), CodecError> {
    let compressed_len =
        u64::try_from(compressed.len()).map_err(|_| CodecError::PayloadTooLarge {
            bytes: u64::MAX,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        })?;
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        });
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

/// Encodes already-canonical uncompressed snapshot JSON bytes into a
/// deterministic compressed envelope using a caller-supplied fingerprint.
///
/// # Errors
///
/// Returns a structured [`CodecError`] when lengths/revisions/schema are
/// invalid or compression fails.
pub fn encode_canonical_envelope(
    uncompressed: &[u8],
    fingerprint: u64,
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), CodecError> {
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

/// Encodes already-canonical uncompressed snapshot JSON bytes into a
/// deterministic compressed envelope, overlapping FNV fingerprinting with
/// compression on a scoped worker thread.
///
/// # Errors
///
/// Returns a structured [`CodecError`] when lengths/revisions/schema are
/// invalid, compression fails, or the fingerprint worker panics.
pub fn encode_canonical_envelope_with_hash(
    uncompressed: &[u8],
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), CodecError> {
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
        Ok::<_, CodecError>((compressed, fingerprint))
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
/// Returns a structured [`CodecError`] when the value is not a JSON object
/// with a positive `revision`, exceeds size bounds, or fails
/// serialization/compression.
pub fn encode_snapshot_value(value: &Value, bounds: SchemaBounds) -> Result<Vec<u8>, CodecError> {
    encode_snapshot_envelope(value, bounds).map(|(bytes, _)| bytes)
}

/// Decodes an envelope into its raw snapshot JSON value without applying
/// engine schema migrations.
///
/// # Errors
///
/// Returns a structured [`CodecError`] for corrupted, truncated, unknown or
/// inconsistent envelopes or a schema version outside `bounds`.
pub fn decode_snapshot_value(bytes: &[u8], bounds: SchemaBounds) -> Result<Value, CodecError> {
    let meta = inspect_snapshot(bytes, bounds)?;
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
        });
    }
    let actual_fingerprint = fnv1a(&uncompressed);
    if actual_fingerprint != meta.fingerprint {
        return Err(CodecError::FingerprintMismatch {
            expected: meta.fingerprint,
            actual: actual_fingerprint,
        });
    }
    let value: Value = serde_json::from_slice(&uncompressed)
        .map_err(|err| CodecError::InvalidJson(err.to_string()))?;
    let Some(object) = value.as_object() else {
        return Err(CodecError::NotAnObject);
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
        });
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
            });
        }
    }
    Ok(value)
}

/// Whether encoded snapshot bytes satisfy the `< 32 MiB` compressed size
/// budget.
#[must_use]
pub fn snapshot_within_size_target(bytes: &[u8]) -> bool {
    u64::try_from(bytes.len()).is_ok_and(|len| len < SNAPSHOT_SIZE_TARGET_BYTES)
}
