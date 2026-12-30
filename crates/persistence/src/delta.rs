//! Durable incremental delta journal envelope (T47) — persistence adapter.
//!
//! The generic `V730DLTA` envelope, zstd/CRC/FNV framing, schema validation
//! and raw JSON patch/apply implementation live in the pure `snapshot-codec`
//! crate; WorldDelta adaptation, codec wrappers and raw patch application
//! moved to `engine::snapshot` in B4-3a. This module keeps the legacy
//! persistence API (`StoredDelta`, error classification) until B4-3b/B4-4
//! migrate callers and make persistence opaque.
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

use engine::world::WorldDelta;
use serde_json::Value;

pub use snapshot_codec::{DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, DeltaEnvelopeMeta};

use crate::codec::schema_bounds;
use crate::error::StoreError;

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
        let (state, meta) = engine::snapshot::encode_world_delta(delta, schema_version)?;
        Ok(Self {
            base_revision: delta.base_revision,
            revision: delta.revision,
            state,
            saved_at_ms,
            schema_version,
            uncompressed_bytes: meta.uncompressed_len,
            fingerprint: meta.fingerprint,
            checksum: meta.checksum,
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
            return Err(snapshot_codec::CodecError::SchemaMismatch {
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

/// Parses and validates a delta envelope header without decompressing.
///
/// # Errors
///
/// Returns a structured codec error for corrupt/truncated/unsupported headers.
pub fn inspect_delta(bytes: &[u8]) -> Result<DeltaEnvelopeMeta, StoreError> {
    snapshot_codec::inspect_delta(bytes, schema_bounds()).map_err(StoreError::from)
}

/// Decodes a delta envelope into a validated [`WorldDelta`].
///
/// # Errors
///
/// Returns a structured codec error for corrupt envelopes or mismatched
/// embedded revisions.
pub fn decode_delta_envelope(bytes: &[u8]) -> Result<WorldDelta, StoreError> {
    engine::snapshot::decode_world_delta(bytes).map_err(StoreError::from)
}

/// Applies a decoded delta to a full snapshot JSON value.
///
/// # Errors
///
/// Returns [`StoreError::Journal`] when the delta does not chain onto `value`.
pub fn apply_delta_to_value(value: &mut Value, delta: &WorldDelta) -> Result<(), StoreError> {
    // Legacy `World::apply_delta_value` errors are `WorldError::Snapshot`,
    // whose Display is `snapshot error: {message}`; keep the exact journal
    // message classification during B4-3a compatibility delegation.
    engine::snapshot::apply_world_delta_to_value(value, delta)
        .map_err(|err| StoreError::Journal(format!("snapshot error: {err}")))
}
