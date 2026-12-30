//! Durable incremental delta journal envelope (T47) — persistence adapter.
//!
//! The generic `V730DLTA` envelope, zstd/CRC/FNV framing, schema validation
//! and raw JSON patch/apply implementation live in the pure `snapshot-codec`
//! crate; engine delta adaptation and codec wrappers live in the engine
//! snapshot module. Persistence keeps opaque envelope rows (`StoredDelta`)
//! plus structural raw journal decode/apply helpers used by store replay;
//! engine schema-range validation and World-aware conversion live in
//! `runtime::snapshot`.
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
//! | 60 | N | zstd-compressed canonical JSON delta payload |

use serde_json::Value;
use snapshot_codec::RawDelta;

pub use snapshot_codec::{DELTA_FORMAT_VERSION, DELTA_HEADER_LEN, DELTA_MAGIC, DeltaEnvelopeMeta};

use crate::codec::structural_schema_bounds;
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
    /// Rebuilds a journal row from persisted envelope bytes, validating the
    /// header format/codec/positive-schema/size/checksum structurally.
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
}

/// Parses and validates a delta envelope header structurally (format/codec/
/// positive schema/revisions/lengths/checksum) without enforcing the engine
/// schema range or decompressing.
pub(crate) fn inspect_delta(bytes: &[u8]) -> Result<DeltaEnvelopeMeta, StoreError> {
    snapshot_codec::inspect_delta(bytes, structural_schema_bounds()).map_err(StoreError::from)
}

/// Decodes a delta envelope into its validated raw payload for journal replay.
///
/// # Errors
///
/// Returns a structured codec error for corrupt envelopes, mismatched
/// embedded revisions, or invalid payload schema.
pub(crate) fn decode_delta_envelope(bytes: &[u8]) -> Result<RawDelta, StoreError> {
    snapshot_codec::decode_delta_envelope(bytes, structural_schema_bounds())
        .map_err(StoreError::from)
}

/// Applies a decoded raw delta to a full snapshot JSON value.
///
/// # Errors
///
/// Returns [`StoreError::Journal`] with the legacy `snapshot error: {message}`
/// classification when the delta does not chain onto `value`.
pub(crate) fn apply_delta_value(value: &mut Value, delta: &RawDelta) -> Result<(), StoreError> {
    // Legacy engine delta-apply errors are snapshot errors whose Display is
    // `snapshot error: {message}`; keep the exact journal message
    // classification.
    snapshot_codec::apply_delta_value(value, delta)
        .map_err(|err| StoreError::Journal(format!("snapshot error: {err}")))
}
