//! Deterministic compact snapshot codec (T46) — persistence adapter.
//!
//! The generic `V730SNAP` envelope implementation (constants, zstd
//! compression, CRC-32/FNV-1a, header/bounds validation, raw `Value`
//! encode/decode) lives in the pure `snapshot-codec` crate. The World-aware
//! snapshot wrappers moved to `engine::snapshot` in B4-3a; this module keeps
//! the legacy persistence public API paths/signatures/error types and passes
//! the engine schema bounds so existing callers and stored snapshots behave
//! identically until B4-3b/B4-4 migrate callers and make persistence opaque.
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

use engine::snapshot::SnapshotError;
use engine::world::World;
use serde_json::Value;
use snapshot_codec::SchemaBounds;

pub use snapshot_codec::{
    CodecError, MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_UNCOMPRESSED_BYTES,
    SNAPSHOT_CODEC_ZSTD, SNAPSHOT_COMPRESSION_LEVEL, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN,
    SNAPSHOT_MAGIC, SNAPSHOT_SIZE_TARGET_BYTES, SnapshotEnvelopeMeta, snapshot_within_size_target,
};

use crate::error::StoreError;

/// Engine schema bounds supplied to the generic snapshot-codec until bounds
/// ownership moves to runtime/persistence constructors in B4-3b/B4-4.
pub(crate) fn schema_bounds() -> SchemaBounds {
    engine::snapshot::engine_schema_bounds()
}

/// Parses and validates an envelope header (including schema range, lengths
/// and compressed-payload checksum) without decompressing the payload.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] for corrupt/truncated/
/// unknown envelopes.
pub fn inspect_snapshot(bytes: &[u8]) -> Result<SnapshotEnvelopeMeta, StoreError> {
    snapshot_codec::inspect_snapshot(bytes, schema_bounds()).map_err(StoreError::from)
}

/// Parses and validates only the fixed 52-byte snapshot envelope header
/// prefix (used by PostgreSQL journal append to read the checkpoint schema
/// without transferring the compressed payload).
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] for a truncated or
/// invalid header prefix.
pub fn inspect_snapshot_header(bytes: &[u8]) -> Result<SnapshotEnvelopeMeta, StoreError> {
    snapshot_codec::inspect_snapshot_header(bytes, schema_bounds()).map_err(StoreError::from)
}

/// Encodes a snapshot JSON value into the deterministic compressed envelope,
/// returning both bytes and header metadata.
///
/// Schema versions newer than this build are permitted at encode time only so
/// tests can construct future-schema fixtures; decoding rejects them.
pub(crate) fn encode_snapshot_envelope(
    value: &Value,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    snapshot_codec::encode_snapshot_envelope(value, schema_bounds()).map_err(StoreError::from)
}

pub(crate) fn encode_canonical_envelope(
    uncompressed: &[u8],
    fingerprint: u64,
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    snapshot_codec::encode_canonical_envelope(uncompressed, fingerprint, schema_version, revision)
        .map_err(StoreError::from)
}

pub(crate) fn encode_canonical_envelope_with_hash(
    uncompressed: &[u8],
    schema_version: u32,
    revision: u64,
) -> Result<(Vec<u8>, SnapshotEnvelopeMeta), StoreError> {
    snapshot_codec::encode_canonical_envelope_with_hash(uncompressed, schema_version, revision)
        .map_err(StoreError::from)
}

/// Encodes a snapshot JSON value into the deterministic compressed envelope.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] when the value is not a
/// JSON object with a positive `revision`, exceeds size bounds, or fails
/// serialization/compression.
pub fn encode_snapshot_value(value: &Value) -> Result<Vec<u8>, StoreError> {
    snapshot_codec::encode_snapshot_value(value, schema_bounds()).map_err(StoreError::from)
}

/// Encodes an engine [`World`] snapshot through the direct canonical JSON
/// encoder, overlapping FNV fingerprinting with zstd compression.
///
/// # Errors
///
/// Returns [`StoreError::InvalidSnapshot`] when the world cannot be serialized
/// or a structured codec error when the envelope cannot be built.
pub fn encode_world_snapshot(world: &World) -> Result<Vec<u8>, StoreError> {
    engine::snapshot::encode_world_snapshot(world).map_err(world_snapshot_error)
}

/// Decodes an envelope into its raw snapshot JSON value without applying
/// engine schema migrations.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] for corrupted,
/// truncated, unknown or inconsistent envelopes.
pub fn decode_snapshot_value(bytes: &[u8]) -> Result<Value, StoreError> {
    snapshot_codec::decode_snapshot_value(bytes, schema_bounds()).map_err(StoreError::from)
}

/// Decodes an envelope into an engine [`World`], applying ordered schema
/// migrations and intrinsic invariant validation.
///
/// # Errors
///
/// Returns a structured codec error for corrupt/malformed envelopes or
/// [`StoreError::InvalidSnapshot`] when the payload is not a valid world.
pub fn decode_world_snapshot(bytes: &[u8]) -> Result<World, StoreError> {
    engine::snapshot::decode_world_snapshot(bytes).map_err(world_snapshot_error)
}

fn world_snapshot_error(err: SnapshotError) -> StoreError {
    match err {
        SnapshotError::Codec(err) => StoreError::SnapshotCodec(err),
        SnapshotError::Canonical(err) => StoreError::InvalidSnapshot(err.to_string()),
        SnapshotError::InvalidSnapshot(message) => StoreError::InvalidSnapshot(message),
    }
}
