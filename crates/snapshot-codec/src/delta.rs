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
//! | 60 | N | zstd-compressed canonical JSON raw delta payload |

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::codec::{
    MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_UNCOMPRESSED_BYTES, SNAPSHOT_CODEC_ZSTD,
    SNAPSHOT_COMPRESSION_LEVEL, SchemaBounds,
};
use crate::error::CodecError;
use crate::hash::{crc32, fnv1a};

/// Magic bytes at the start of every encoded delta envelope.
pub const DELTA_MAGIC: &[u8; 8] = b"V730DLTA";
/// Delta envelope format version written by this build.
pub const DELTA_FORMAT_VERSION: u16 = 1;
/// Fixed delta envelope header length in bytes.
pub const DELTA_HEADER_LEN: usize = 60;

/// Generic raw top-level JSON delta payload (no engine/World types).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawDelta {
    /// Revision the base snapshot must have for this delta to apply.
    pub base_revision: u64,
    /// Revision after applying this delta.
    pub revision: u64,
    /// Top-level fields set to a new JSON value.
    pub sets: BTreeMap<String, Value>,
    /// Top-level fields removed.
    pub removes: Vec<String>,
}

/// Borrowed raw delta payload with the same JSON field order as [`RawDelta`].
#[derive(Debug, Serialize)]
pub struct RawDeltaRef<'a> {
    /// Revision the base snapshot must have for this delta to apply.
    pub base_revision: u64,
    /// Revision after applying this delta.
    pub revision: u64,
    /// Top-level fields set to a new JSON value.
    pub sets: &'a BTreeMap<String, Value>,
    /// Top-level fields removed.
    pub removes: &'a [String],
}

/// Read access shared by owned/borrowed raw delta views.
pub trait RawDeltaView {
    /// Revision the base snapshot must have for this delta to apply.
    fn base_revision(&self) -> u64;
    /// Revision after applying this delta.
    fn revision(&self) -> u64;
    /// Top-level fields set to a new JSON value.
    fn sets(&self) -> &BTreeMap<String, Value>;
    /// Top-level fields removed.
    fn removes(&self) -> &[String];
}

impl RawDeltaView for RawDelta {
    fn base_revision(&self) -> u64 {
        self.base_revision
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn sets(&self) -> &BTreeMap<String, Value> {
        &self.sets
    }

    fn removes(&self) -> &[String] {
        &self.removes
    }
}

impl RawDeltaView for RawDeltaRef<'_> {
    fn base_revision(&self) -> u64 {
        self.base_revision
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn sets(&self) -> &BTreeMap<String, Value> {
        self.sets
    }

    fn removes(&self) -> &[String] {
        self.removes
    }
}

/// Raw patch application error; [`fmt::Display`] returns the exact legacy
/// patch validation message (mapped to journal errors at persistence boundary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaApplyError(String);

impl DeltaApplyError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for DeltaApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DeltaApplyError {}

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

/// Validates the raw delta payload schema rules (same as legacy path).
///
/// * `removes` must never contain `schema_version`.
/// * If `sets` carries `schema_version`, it must be a non-negative 32-bit
///   integer equal to `schema_version` (the envelope header schema).
///
/// # Errors
///
/// Returns [`CodecError::InvalidPayload`] or [`CodecError::SchemaMismatch`].
pub fn validate_delta_payload_schema<D: RawDeltaView + ?Sized>(
    delta: &D,
    schema_version: u32,
) -> Result<(), CodecError> {
    if delta.removes().iter().any(|name| name == "schema_version") {
        return Err(CodecError::InvalidPayload(
            "delta must not remove schema_version".to_string(),
        ));
    }
    if let Some(raw) = delta.sets().get("schema_version") {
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
            });
        }
    }
    Ok(())
}

/// Encodes a raw delta into a deterministic compressed envelope, returning
/// both bytes and header metadata.
///
/// # Errors
///
/// Returns a structured [`CodecError`] when schema/revisions are invalid, the
/// payload fails schema validation/serialization, or size bounds are exceeded.
pub fn encode_delta_envelope<D: RawDeltaView + Serialize + ?Sized>(
    delta: &D,
    schema_version: u32,
) -> Result<(Vec<u8>, DeltaEnvelopeMeta), CodecError> {
    if schema_version == 0 {
        return Err(CodecError::InvalidSchemaVersion(
            "delta schema_version must be positive".to_string(),
        ));
    }
    let base_revision = delta.base_revision();
    let revision = delta.revision();
    if revision <= base_revision {
        return Err(CodecError::InvalidRevision(format!(
            "delta revision {revision} must be newer than base {base_revision}"
        )));
    }
    if revision == 0 || base_revision == 0 {
        return Err(CodecError::InvalidRevision(
            "delta revisions must be positive".to_string(),
        ));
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
        });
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
        });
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
    out.extend_from_slice(&revision.to_be_bytes());
    out.extend_from_slice(&base_revision.to_be_bytes());
    out.extend_from_slice(&uncompressed_len.to_be_bytes());
    out.extend_from_slice(&compressed_len.to_be_bytes());
    out.extend_from_slice(&fingerprint.to_be_bytes());
    out.extend_from_slice(&checksum.to_be_bytes());
    out.extend_from_slice(&compressed);
    let meta = DeltaEnvelopeMeta {
        format_version: DELTA_FORMAT_VERSION,
        codec: SNAPSHOT_CODEC_ZSTD,
        schema_version,
        revision,
        base_revision,
        uncompressed_len,
        compressed_len,
        fingerprint,
        checksum,
    };
    Ok((out, meta))
}

#[allow(clippy::too_many_lines)]
fn parse_header(bytes: &[u8]) -> Result<DeltaEnvelopeMeta, CodecError> {
    if bytes.len() < DELTA_HEADER_LEN {
        return Err(CodecError::TruncatedHeader {
            expected: DELTA_HEADER_LEN,
            actual: bytes.len(),
        });
    }
    if &bytes[..8] != DELTA_MAGIC {
        return Err(CodecError::InvalidMagic);
    }
    let format_version = read_u16(bytes, 8);
    if format_version != DELTA_FORMAT_VERSION {
        return Err(CodecError::UnsupportedFormatVersion {
            found: format_version,
            supported: DELTA_FORMAT_VERSION,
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
            "delta schema version must be positive".to_string(),
        ));
    }
    let revision = read_u64(bytes, 16);
    if revision == 0 {
        return Err(CodecError::InvalidRevision(
            "delta revision must be positive".to_string(),
        ));
    }
    let base_revision = read_u64(bytes, 24);
    if base_revision == 0 || base_revision >= revision {
        return Err(CodecError::InvalidRevision(format!(
            "delta base revision {base_revision} must be positive and below {revision}"
        )));
    }
    let uncompressed_len = read_u64(bytes, 32);
    if uncompressed_len > MAX_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::DecompressionBomb {
            declared: uncompressed_len,
            maximum: MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
        });
    }
    if uncompressed_len == 0 {
        return Err(CodecError::InvalidPayload(
            "delta payload length must be positive".to_string(),
        ));
    }
    let compressed_len = read_u64(bytes, 40);
    if compressed_len > MAX_SNAPSHOT_COMPRESSED_BYTES {
        return Err(CodecError::PayloadTooLarge {
            bytes: compressed_len,
            maximum: MAX_SNAPSHOT_COMPRESSED_BYTES,
        });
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
        });
    }
    let fingerprint = read_u64(bytes, 48);
    let checksum = read_u32(bytes, 56);
    let payload = &bytes[DELTA_HEADER_LEN..];
    let actual_checksum = crc32(payload);
    if checksum != actual_checksum {
        return Err(CodecError::ChecksumMismatch {
            expected: checksum,
            actual: actual_checksum,
        });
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
/// Returns a structured [`CodecError`] for corrupt/truncated/unsupported
/// headers or a schema version outside `bounds`.
pub fn inspect_delta(bytes: &[u8], bounds: SchemaBounds) -> Result<DeltaEnvelopeMeta, CodecError> {
    let meta = parse_header(bytes)?;
    bounds.validate(meta.schema_version)?;
    Ok(meta)
}

/// Decodes a delta envelope into its validated raw delta payload.
///
/// # Errors
///
/// Returns a structured [`CodecError`] for corrupt envelopes, schema bounds
/// violations, mismatched embedded revisions, or invalid payload schema.
pub fn decode_delta_envelope(bytes: &[u8], bounds: SchemaBounds) -> Result<RawDelta, CodecError> {
    let meta = inspect_delta(bytes, bounds)?;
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
        });
    }
    let actual_fingerprint = fnv1a(&uncompressed);
    if actual_fingerprint != meta.fingerprint {
        return Err(CodecError::FingerprintMismatch {
            expected: meta.fingerprint,
            actual: actual_fingerprint,
        });
    }
    let delta: RawDelta = serde_json::from_slice(&uncompressed)
        .map_err(|err| CodecError::InvalidJson(err.to_string()))?;
    if delta.revision != meta.revision || delta.base_revision != meta.base_revision {
        return Err(CodecError::RevisionMismatch {
            header: meta.revision,
            payload: delta.revision,
        });
    }
    validate_delta_payload_schema(&delta, meta.schema_version)?;
    Ok(delta)
}

/// Applies a raw delta to a full snapshot JSON value in place, validating the
/// base/revision chain and resulting `revision` field. Leaves `value`
/// untouched on any error.
///
/// # Errors
///
/// Returns [`DeltaApplyError`] with the exact legacy patch validation message
/// when the base value is not an object, has a different revision than
/// `delta.base_revision`, the delta is not newer, removes `revision`, or the
/// resulting `revision` does not match `delta.revision`.
pub fn apply_delta_value<D: RawDeltaView + ?Sized>(
    value: &mut Value,
    delta: &D,
) -> Result<(), DeltaApplyError> {
    let base_revision = delta.base_revision();
    let revision = delta.revision();
    if revision <= base_revision {
        return Err(DeltaApplyError::new(format!(
            "delta revision {revision} must be newer than base {base_revision}"
        )));
    }
    if delta.removes().iter().any(|name| name == "revision") {
        return Err(DeltaApplyError::new(
            "delta must not remove the revision field",
        ));
    }
    let patched_revision = delta
        .sets()
        .get("revision")
        .and_then(Value::as_u64)
        .ok_or_else(|| DeltaApplyError::new("delta must set its integer revision field"))?;
    if patched_revision != revision {
        return Err(DeltaApplyError::new(format!(
            "delta revision patch {patched_revision} disagrees with header {revision}"
        )));
    }
    let Some(object) = value.as_object_mut() else {
        return Err(DeltaApplyError::new(
            "delta base snapshot is not a JSON object",
        ));
    };
    let current_revision = object.get("revision").and_then(Value::as_u64);
    if current_revision != Some(base_revision) {
        return Err(DeltaApplyError::new(format!(
            "delta base revision mismatch: snapshot has {current_revision:?}, delta expects {base_revision}"
        )));
    }
    for name in delta.removes() {
        object.remove(name);
    }
    for (name, patch) in delta.sets() {
        object.insert(name.clone(), patch.clone());
    }
    debug_assert_eq!(
        object.get("revision").and_then(Value::as_u64),
        Some(revision)
    );
    Ok(())
}
