//! Pure engine-agnostic snapshot/delta codec.
//!
//! Owns the deterministic canonical JSON serializer, FNV-1a/CRC-32 hashing,
//! zstd envelope framing (`V730SNAP`/`V730DLTA`), header/bounds validation,
//! schema bounds checks and raw `serde_json::Value` delta payload
//! validation/application. It has no engine, domain, persistence, database,
//! HTTP or async runtime dependencies.
//!
//! World-specific field tables, schema migration bounds and storage adapters
//! are supplied by callers (for example persistence/runtime/engine).

pub mod canonical;
pub mod codec;
pub mod delta;
pub mod error;
mod hash;

pub use canonical::{
    CanonicalError, CanonicalJson, ScratchPool, canonical_json, encode_serializable_with_skip,
    escaped_json_str_len, push_escaped_str,
};
pub use codec::{
    MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_UNCOMPRESSED_BYTES, SNAPSHOT_CODEC_ZSTD,
    SNAPSHOT_COMPRESSION_LEVEL, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN, SNAPSHOT_MAGIC,
    SNAPSHOT_SIZE_TARGET_BYTES, SchemaBounds, SnapshotEnvelopeMeta, decode_snapshot_value,
    encode_canonical_envelope, encode_canonical_envelope_with_hash, encode_snapshot_envelope,
    encode_snapshot_value, inspect_snapshot, inspect_snapshot_header, snapshot_within_size_target,
};
pub use delta::{
    DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, DeltaApplyError, DeltaEnvelopeMeta,
    RawDelta, RawDeltaRef, RawDeltaView, apply_delta_value, decode_delta_envelope,
    encode_delta_envelope, inspect_delta, validate_delta_payload_schema,
};
pub use error::CodecError;
pub use hash::{Fnv1a, crc32, fnv1a};
