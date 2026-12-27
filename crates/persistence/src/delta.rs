//! Durable incremental delta journal envelope (T47).
//!
//! Each committed mutation appends one deterministic compressed delta envelope
//! to the store's journal instead of writing a full snapshot. The envelope
//! mirrors the T46 snapshot envelope layout but uses its own magic and carries
//! both `base_revision` and `revision` so replay can validate a strict chain:
//!
//! | Offset | Size | Field |
//! | ---: | ---: | --- |
//! | 0 | 8 | magic `V730DLTA` |
//! | 8 | 2 | envelope format version (`1`) |
//! | 10 | 1 | compression codec (`1` = zstd) |
//! | 11 | 1 | flags (`0`) |
//! | 12 | 4 | snapshot schema version |
//! | 16 | 8 | resulting revision |
//! | 24 | 8 | base revision |
//! | 32 | 8 | uncompressed canonical JSON length |
//! | 40 | 8 | compressed payload length |
//! | 48 | 8 | FNV-1a 64-bit fingerprint of uncompressed payload |
//! | 56 | 4 | CRC-32 checksum of compressed payload |
//! | 60 | N | zstd-compressed canonical JSON `WorldDelta` |

use engine::world::{World, WorldDelta};
use serde_json::Value;

use crate::codec::{
    CodecError, MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
    SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL,
};
use crate::error::StoreError;

/// Magic bytes at the start of every encoded delta envelope.
pub const DELTA_MAGIC: &[u8; 8] = b"V730DLTA";
/// Delta envelope format version written by this build.
pub const DELTA_FORMAT_VERSION: u16 = 1;
/// Fixed delta envelope header length in bytes.
pub const DELTA_HEADER_LEN: usize = 60;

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

/// Parsed and validated delta envelope header metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeltaEnvelopeMeta {
    /// Envelope format version.
    pub format_version: u16,
    /// Compression codec id.
    pub codec: u8,
    /// Snapshot schema version used to encode the delta.
    pub schema_version: u32,
    /// Resulting revision.
    pub revision: u64,
    /// Base revision required before applying.
    pub base_revision: u64,
    /// Uncompressed canonical JSON length in bytes.
    pub uncompressed_len: u64,
    /// Compressed payload length in bytes.
    pub compressed_len: u64,
    /// FNV-1a fingerprint of the uncompressed payload.
    pub fingerprint: u64,
    /// CRC-32 checksum of the compressed payload.
    pub checksum: u32,
}

/// One durable delta journal row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDelta {
    /// Base revision the delta applies to.
    pub base_revision: u64,
    /// Resulting revision after applying the delta.
    pub revision: u64,
    /// Encoded compressed delta envelope bytes.
    pub state: Vec<u8>,
    /// Real UTC timestamp (milliseconds) the delta was appended.
    pub saved_at_ms: i64,
    /// Snapshot schema version used to encode the delta.
    pub schema_version: u32,
    /// Uncompressed canonical JSON length in bytes.
    pub uncompressed_bytes: u64,
    /// FNV-1a fingerprint of the uncompressed JSON.
    pub fingerprint: u64,
    /// CRC-32 checksum of the compressed payload.
    pub checksum: u32,
}

impl StoredDelta {
    /// Encodes a `WorldDelta` into a deterministic compressed journal row.
    ///
    /// # Errors
    ///
    /// Returns a structured codec/serialization error when the delta cannot be
    /// serialized or exceeds envelope bounds.
    pub fn from_world_delta(
        delta: &WorldDelta,
        schema_version: u32,
        saved_at_ms: i64,
    ) -> Result<Self, StoreError> {
        if schema_version == 0 {
            return Err(CodecError::InvalidSchemaVersion(
                "delta schema_version must be positive".to_string(),
            )
            .into());
        }
        if delta.revision <= delta.base_revision {
            return Err(CodecError::InvalidRevision(format!(
                "delta revision {} must be newer than base {}",
                delta.revision, delta.base_revision
            ))
            .into());
        }
        if delta.revision == 0 || delta.base_revision == 0 {
            return Err(CodecError::InvalidRevision(
                "delta revisions must be positive".to_string(),
            )
            .into());
        }
        validate_delta_payload_schema(delta, schema_version)?;
        let uncompressed =
            serde_json::to_vec(delta).map_err(|err| CodecError::Serialization(err.to_string()))?;
        let uncompressed_len =
            u64::try_from(uncompressed.len()).map_err(|_| CodecError::PayloadTooLarge {
                bytes: u64::MAX,
                maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
            })?;
        if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
            return Err(CodecError::PayloadTooLarge {
                bytes: uncompressed_len,
                maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
            }
            .into());
        }
        let compressed = zstd::bulk::compress(&uncompressed, SNAPSHOT_COMPRESSION_LEVEL)
            .map_err(|err| CodecError::CompressionFailed(err.to_string()))?;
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
        let fingerprint = fnv1a(&uncompressed);
        let checksum = crc32(&compressed);
        let total_len =
            DELTA_HEADER_LEN
                .checked_add(compressed.len())
                .ok_or(CodecError::PayloadTooLarge {
                    bytes: u64::MAX,
                    maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
                })?;
        let mut out = Vec::with_capacity(total_len);
        out.extend_from_slice(DELTA_MAGIC);
        out.extend_from_slice(&DELTA_FORMAT_VERSION.to_be_bytes());
        out.push(SNAPSHOT_CODEC_ZSTD);
        out.push(0);
        out.extend_from_slice(&schema_version.to_be_bytes());
        out.extend_from_slice(&delta.revision.to_be_bytes());
        out.extend_from_slice(&delta.base_revision.to_be_bytes());
        out.extend_from_slice(&uncompressed_len.to_be_bytes());
        out.extend_from_slice(&compressed_len.to_be_bytes());
        out.extend_from_slice(&fingerprint.to_be_bytes());
        out.extend_from_slice(&checksum.to_be_bytes());
        out.extend_from_slice(&compressed);
        Ok(Self {
            base_revision: delta.base_revision,
            revision: delta.revision,
            state: out,
            saved_at_ms,
            schema_version,
            uncompressed_bytes: uncompressed_len,
            fingerprint,
            checksum,
        })
    }

    /// Rebuilds a journal row from persisted envelope bytes, validating the
    /// header format/codec/schema/size/checksum.
    ///
    /// # Errors
    ///
    /// Returns a structured codec error for corrupt/truncated envelopes.
    pub fn from_encoded(
        state: Vec<u8>,
        saved_at_ms: i64,
        schema_version: Option<u32>,
    ) -> Result<Self, StoreError> {
        let meta = inspect_delta(&state)?;
        if let Some(expected) = schema_version
            && expected != meta.schema_version
        {
            return Err(CodecError::SchemaMismatch {
                header: meta.schema_version,
                payload: expected,
            }
            .into());
        }
        Ok(Self {
            base_revision: meta.base_revision,
            revision: meta.revision,
            state,
            saved_at_ms,
            schema_version: meta.schema_version,
            uncompressed_bytes: meta.uncompressed_len,
            fingerprint: meta.fingerprint,
            checksum: meta.checksum,
        })
    }

    /// Number of compressed envelope bytes stored.
    #[must_use]
    pub fn stored_bytes(&self) -> u64 {
        u64::try_from(self.state.len()).unwrap_or(u64::MAX)
    }

    /// Decodes and validates the contained [`WorldDelta`].
    ///
    /// # Errors
    ///
    /// Returns a structured codec error when the envelope/payload is corrupt
    /// or its embedded revisions disagree with the header.
    pub fn decoded_delta(&self) -> Result<WorldDelta, StoreError> {
        decode_delta_envelope(&self.state)
    }
}

#[allow(clippy::too_many_lines)]
fn parse_header(bytes: &[u8]) -> Result<DeltaEnvelopeMeta, StoreError> {
    if bytes.len() < DELTA_HEADER_LEN {
        return Err(CodecError::TruncatedHeader {
            expected: DELTA_HEADER_LEN,
            actual: bytes.len(),
        }
        .into());
    }
    if &bytes[..8] != DELTA_MAGIC {
        return Err(CodecError::InvalidMagic.into());
    }
    let format_version = read_u16(bytes, 8);
    if format_version != DELTA_FORMAT_VERSION {
        return Err(CodecError::UnsupportedFormatVersion {
            found: format_version,
            supported: DELTA_FORMAT_VERSION,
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
            "delta schema version must be positive".to_string(),
        )
        .into());
    }
    let revision = read_u64(bytes, 16);
    if revision == 0 {
        return Err(
            CodecError::InvalidRevision("delta revision must be positive".to_string()).into(),
        );
    }
    let base_revision = read_u64(bytes, 24);
    if base_revision == 0 || base_revision >= revision {
        return Err(CodecError::InvalidRevision(format!(
            "delta base revision {base_revision} must be positive and below {revision}"
        ))
        .into());
    }
    let uncompressed_len = read_u64(bytes, 32);
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::DecompressionBomb {
            declared: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        }
        .into());
    }
    if uncompressed_len == 0 {
        return Err(CodecError::InvalidPayload(
            "delta payload length must be positive".to_string(),
        )
        .into());
    }
    let compressed_len = read_u64(bytes, 40);
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        }
        .into());
    }
    let actual_payload_len =
        u64::try_from(bytes.len() - DELTA_HEADER_LEN).map_err(|_| CodecError::PayloadTooLarge {
            bytes: u64::MAX,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        })?;
    if compressed_len != actual_payload_len {
        return Err(CodecError::LengthMismatch {
            declared: compressed_len,
            actual: actual_payload_len,
        }
        .into());
    }
    let fingerprint = read_u64(bytes, 48);
    let checksum = read_u32(bytes, 56);
    let payload = &bytes[DELTA_HEADER_LEN..];
    let actual_checksum = crc32(payload);
    if checksum != actual_checksum {
        return Err(CodecError::ChecksumMismatch {
            expected: checksum,
            actual: actual_checksum,
        }
        .into());
    }
    Ok(DeltaEnvelopeMeta {
        format_version,
        codec,
        schema_version,
        revision,
        base_revision,
        uncompressed_len,
        compressed_len,
        fingerprint,
        checksum,
    })
}

/// Parses and validates a delta envelope header without decompressing.
///
/// # Errors
///
/// Returns a structured codec error for corrupt/truncated/unsupported headers.
pub fn inspect_delta(bytes: &[u8]) -> Result<DeltaEnvelopeMeta, StoreError> {
    let meta = parse_header(bytes)?;
    if !(engine::world::OLDEST_SUPPORTED_SCHEMA_VERSION..=engine::world::WORLD_SCHEMA_VERSION)
        .contains(&meta.schema_version)
    {
        return Err(CodecError::UnsupportedSchemaVersion {
            found: meta.schema_version,
            minimum: engine::world::OLDEST_SUPPORTED_SCHEMA_VERSION,
            maximum: engine::world::WORLD_SCHEMA_VERSION,
        }
        .into());
    }
    Ok(meta)
}

/// Decodes a delta envelope into a validated [`WorldDelta`].
///
/// # Errors
///
/// Returns a structured codec error for corrupt envelopes or mismatched
/// embedded revisions.
pub fn decode_delta_envelope(bytes: &[u8]) -> Result<WorldDelta, StoreError> {
    let meta = inspect_delta(bytes)?;
    let payload = &bytes[DELTA_HEADER_LEN..];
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
    let delta: WorldDelta = serde_json::from_slice(&uncompressed)
        .map_err(|err| CodecError::InvalidJson(err.to_string()))?;
    if delta.revision != meta.revision || delta.base_revision != meta.base_revision {
        return Err(CodecError::RevisionMismatch {
            header: meta.revision,
            payload: delta.revision,
        }
        .into());
    }
    validate_delta_payload_schema(&delta, meta.schema_version)?;
    Ok(delta)
}

fn validate_delta_payload_schema(
    delta: &WorldDelta,
    schema_version: u32,
) -> Result<(), StoreError> {
    if delta.removes.iter().any(|name| name == "schema_version") {
        return Err(
            CodecError::InvalidPayload("delta must not remove schema_version".to_string()).into(),
        );
    }
    if let Some(raw) = delta.sets.get("schema_version") {
        let payload = raw
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| {
                CodecError::InvalidPayload(
                    "delta schema_version must be a positive integer".to_string(),
                )
            })?;
        if payload != schema_version {
            return Err(CodecError::SchemaMismatch {
                header: schema_version,
                payload,
            }
            .into());
        }
    }
    Ok(())
}

/// Applies a decoded delta to a full snapshot JSON value.
///
/// # Errors
///
/// Returns [`StoreError::Journal`] when the delta does not chain onto `value`.
pub fn apply_delta_to_value(value: &mut Value, delta: &WorldDelta) -> Result<(), StoreError> {
    World::apply_delta_value(value, delta).map_err(|err| StoreError::Journal(err.to_string()))
}
