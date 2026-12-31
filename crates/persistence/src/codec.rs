//! Deterministic compact snapshot codec (T46) — persistence adapter.
//!
//! The generic `V730SNAP` envelope implementation (constants, zstd
//! compression, CRC-32/FNV-1a, header/bounds validation, raw `Value`
//! encode/decode) lives in the pure `snapshot-codec` crate. Persistence treats
//! snapshot envelopes as opaque bytes/values: it validates envelope structure,
//! format/codec/flags, checksum, lengths, revision and positive schema versions
//! with structural bounds (`1..=u32::MAX`), but never enforces the engine's
//! supported schema range. Supported-schema-range rejection happens at the
//! `runtime::snapshot` and engine snapshot decode boundary
//! (`decode_snapshot_value`/`decoded_world`), which preserves the
//! `StoreError::SnapshotCodec` mapping.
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

use serde_json::Value;
use snapshot_codec::SchemaBounds;

pub use snapshot_codec::{
    CodecError, MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
    SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN,
    SNAPSHOT_MAGIC, SNAPSHOT_SIZE_TARGET_BYTES, SnapshotEnvelopeMeta, snapshot_within_size_target,
};

use crate::error::StoreError;

/// Structural schema bounds applied to opaque persistence envelopes: schema
/// version `0` is rejected while any positive schema version is carried
/// through untouched. Engine-supported range validation belongs to the
/// `runtime::snapshot` and engine snapshot decode paths.
pub(crate) const fn structural_schema_bounds() -> SchemaBounds {
    SchemaBounds::new(1, u32::MAX)
}

/// Parses and validates an opaque envelope header structurally (format/codec/
/// flags/lengths/checksum/revision/positive schema) without enforcing the
/// engine schema range or decompressing the payload.
pub(crate) fn inspect_snapshot_structural(
    bytes: &[u8],
) -> Result<SnapshotEnvelopeMeta, StoreError> {
    snapshot_codec::inspect_snapshot(bytes, structural_schema_bounds()).map_err(StoreError::from)
}

/// Parses and validates only the fixed 52-byte opaque snapshot header prefix
/// structurally (used by PostgreSQL journal append to read the checkpoint
/// schema without transferring the compressed payload).
pub(crate) fn inspect_snapshot_header_structural(
    bytes: &[u8],
) -> Result<SnapshotEnvelopeMeta, StoreError> {
    snapshot_codec::inspect_snapshot_header(bytes, structural_schema_bounds())
        .map_err(StoreError::from)
}

/// Encodes a raw snapshot JSON value structurally into its compressed
/// envelope, returning bytes and header metadata. The value's own
/// `schema_version` is used when present; `default_schema_version` is only the
/// fallback for raw values that omit the field.
pub(crate) fn encode_snapshot_envelope(
    value: &Value,
    default_schema_version: u32,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    snapshot_codec::encode_snapshot_envelope(value, SchemaBounds::new(1, default_schema_version))
        .map_err(StoreError::from)
}

/// Decodes an opaque snapshot envelope into its raw JSON value structurally,
/// applying no engine schema migrations or engine schema-range rejection.
pub(crate) fn decode_snapshot_value_structural(bytes: &[u8]) -> Result<Value, StoreError> {
    snapshot_codec::decode_snapshot_value(bytes, structural_schema_bounds())
        .map_err(StoreError::from)
}
