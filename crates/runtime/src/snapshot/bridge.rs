//! World-aware snapshot and delta bridge over `engine::snapshot` and
//! `persistence` envelopes.
//!
//! Persistence no longer knows about [`World`] or [`WorldDelta`]; callers that
//! convert between hydrated engine state and persisted envelopes use these
//! functions while preserving the legacy `StoreError` variants/messages.
//! Engine-bounded envelope codec wrappers also live here so opaque persistence
//! never enforces the engine schema range itself.

use engine::snapshot::{
    CanonicalJson, SnapshotError, apply_world_delta_to_value, canonical_world_bytes,
    decode_world_delta, decode_world_snapshot, encode_world_delta, engine_schema_bounds,
};
use engine::world::{World, WorldDelta};
use persistence::{DeltaEnvelopeMeta, SnapshotEnvelopeMeta, StoreError, StoredDelta, StoredWorld};
use serde_json::Value;

fn map_snapshot_error(err: SnapshotError) -> StoreError {
    match err {
        SnapshotError::Codec(err) => StoreError::SnapshotCodec(err),
        SnapshotError::Canonical(err) => StoreError::InvalidSnapshot(err.to_string()),
        SnapshotError::InvalidSnapshot(message) => StoreError::InvalidSnapshot(message),
    }
}

fn stored_world_from_encoded(
    revision: u64,
    saved_at_ms: i64,
    (state, meta): (Vec<u8>, snapshot_codec::SnapshotEnvelopeMeta),
) -> StoredWorld {
    StoredWorld {
        revision,
        saved_at_ms,
        state,
        format_version: meta.format_version,
        codec: meta.codec,
        schema_version: meta.schema_version,
        uncompressed_bytes: meta.uncompressed_len,
        fingerprint: meta.fingerprint,
        checksum: meta.checksum,
    }
}

/// Parses and validates a snapshot envelope header against the engine schema
/// bounds without decompressing the payload.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] error for corrupt,
/// truncated or unsupported envelopes.
pub fn inspect_snapshot(bytes: &[u8]) -> Result<SnapshotEnvelopeMeta, StoreError> {
    engine::snapshot::inspect_snapshot(bytes).map_err(StoreError::SnapshotCodec)
}

/// Parses and validates only the fixed 52-byte snapshot header prefix against
/// the engine schema bounds (used by PostgreSQL journal append).
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] error for a truncated or
/// invalid header prefix.
pub fn inspect_snapshot_header(bytes: &[u8]) -> Result<SnapshotEnvelopeMeta, StoreError> {
    engine::snapshot::inspect_snapshot_header(bytes).map_err(StoreError::SnapshotCodec)
}

/// Encodes a snapshot JSON value into the deterministic compressed envelope
/// using the engine schema bounds (defaulting a missing `schema_version` to the
/// newest supported schema).
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] error when the value is
/// not a JSON object with a positive `revision`, exceeds size bounds, or fails
/// serialization/compression.
pub fn encode_snapshot_value(value: &Value) -> Result<Vec<u8>, StoreError> {
    engine::snapshot::encode_snapshot_value(value).map_err(StoreError::SnapshotCodec)
}

/// Decodes an envelope into its raw snapshot JSON value without applying
/// engine schema migrations, enforcing the engine schema range during header
/// validation.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] error for corrupted,
/// truncated, unknown or inconsistent envelopes or a schema version outside the
/// engine bounds.
pub fn decode_snapshot_value(bytes: &[u8]) -> Result<Value, StoreError> {
    engine::snapshot::decode_snapshot_value(bytes).map_err(StoreError::SnapshotCodec)
}

/// Parses and validates a delta envelope header against the engine schema
/// bounds without decompressing.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] error for corrupt,
/// truncated or unsupported headers.
pub fn inspect_delta(bytes: &[u8]) -> Result<DeltaEnvelopeMeta, StoreError> {
    engine::snapshot::inspect_delta(bytes).map_err(StoreError::SnapshotCodec)
}

/// Builds a stored snapshot from a serialized raw world value, reading the
/// optimistic revision from the snapshot itself and encoding the compact
/// deterministic envelope with the engine schema bounds (a missing
/// `schema_version` defaults to the newest supported schema).
///
/// # Errors
///
/// Returns [`StoreError::InvalidSnapshot`] when `state` has no positive
/// integer `revision`, or a structured [`StoreError::SnapshotCodec`] error when
/// the value cannot be encoded.
#[allow(clippy::needless_pass_by_value)]
pub fn stored_world_from_value(state: Value, saved_at_ms: i64) -> Result<StoredWorld, StoreError> {
    let revision = state
        .get("revision")
        .and_then(Value::as_u64)
        .filter(|revision| *revision >= 1)
        .ok_or_else(|| {
            StoreError::InvalidSnapshot("snapshot has no positive integer revision".into())
        })?;
    let encoded = snapshot_codec::encode_snapshot_envelope(&state, engine_schema_bounds())
        .map_err(StoreError::SnapshotCodec)?;
    Ok(stored_world_from_encoded(revision, saved_at_ms, encoded))
}

/// Builds a stored snapshot from an engine [`World`] using the direct canonical
/// JSON encoder (no intermediate [`Value`] tree).
///
/// # Errors
///
/// Returns [`StoreError::InvalidSnapshot`] when the revision is non-positive
/// or serialization fails, or a structured [`StoreError::SnapshotCodec`] error
/// when the envelope cannot be encoded.
pub fn stored_world_from_world(world: &World, saved_at_ms: i64) -> Result<StoredWorld, StoreError> {
    stored_world_from_canonical(world, saved_at_ms)
}

/// Builds a stored snapshot from canonical world JSON.
///
/// # Errors
///
/// Returns [`StoreError::InvalidSnapshot`] when serialization fails or the
/// revision is non-positive, or a structured codec error when the envelope
/// cannot be encoded.
pub fn stored_world_from_canonical(
    world: &World,
    saved_at_ms: i64,
) -> Result<StoredWorld, StoreError> {
    if world.revision == 0 {
        return Err(StoreError::InvalidSnapshot(
            "snapshot has no positive integer revision".into(),
        ));
    }
    let bytes =
        canonical_world_bytes(world).map_err(|err| StoreError::InvalidSnapshot(err.to_string()))?;
    let encoded = snapshot_codec::encode_canonical_envelope_with_hash(
        &bytes,
        world.schema_version,
        world.revision,
    )
    .map_err(StoreError::SnapshotCodec)?;
    Ok(stored_world_from_encoded(
        world.revision,
        saved_at_ms,
        encoded,
    ))
}

/// Builds a stored snapshot from precomputed canonical world JSON bytes and
/// fingerprint, avoiding a second serialization pass.
///
/// Precondition: `canonical` must have been produced from `world`'s current
/// snapshot state (for example by [`engine::snapshot::canonical_world_snapshot`]).
/// This constructor does not re-encode or verify that `canonical` matches
/// `world`; use [`stored_world_from_world`] or [`stored_world_from_canonical`]
/// when the bytes are not already trusted. The envelope header uses
/// `world.schema_version` and `world.revision`.
///
/// # Errors
///
/// Returns [`StoreError::InvalidSnapshot`] when the revision is non-positive
/// or a structured codec error when the envelope cannot be encoded.
pub fn stored_world_from_canonical_json(
    world: &World,
    canonical: &CanonicalJson,
    saved_at_ms: i64,
) -> Result<StoredWorld, StoreError> {
    if world.revision == 0 {
        return Err(StoreError::InvalidSnapshot(
            "snapshot has no positive integer revision".into(),
        ));
    }
    let encoded = snapshot_codec::encode_canonical_envelope(
        &canonical.bytes,
        canonical.fingerprint,
        world.schema_version,
        world.revision,
    )
    .map_err(StoreError::SnapshotCodec)?;
    Ok(stored_world_from_encoded(
        world.revision,
        saved_at_ms,
        encoded,
    ))
}

/// Decodes a stored snapshot into a hydrated [`World`] with ordered schema
/// migrations and invariant validation applied.
///
/// # Errors
///
/// Returns a structured [`StoreError::SnapshotCodec`] error or
/// [`StoreError::InvalidSnapshot`] when the payload is not a valid world.
pub fn decoded_world(stored: &StoredWorld) -> Result<World, StoreError> {
    decode_world_snapshot(&stored.state).map_err(map_snapshot_error)
}

/// Encodes a [`WorldDelta`] into a deterministic compressed journal row.
///
/// # Errors
///
/// Returns a structured codec/serialization error when the delta cannot be
/// serialized or exceeds envelope bounds.
pub fn stored_delta_from_world_delta(
    delta: &WorldDelta,
    schema_version: u32,
    saved_at_ms: i64,
) -> Result<StoredDelta, StoreError> {
    let (state, meta) =
        encode_world_delta(delta, schema_version).map_err(StoreError::SnapshotCodec)?;
    Ok(StoredDelta {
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

/// Decodes and validates the [`WorldDelta`] contained in a stored journal row.
///
/// # Errors
///
/// Returns a structured codec error when the envelope/payload is corrupt or
/// its embedded revisions disagree with the header.
pub fn decoded_delta(stored: &StoredDelta) -> Result<WorldDelta, StoreError> {
    decode_world_delta(&stored.state).map_err(StoreError::SnapshotCodec)
}

/// Applies a decoded delta to a full snapshot JSON value.
///
/// # Errors
///
/// Returns [`StoreError::Journal`] when the delta does not chain onto `value`.
pub fn apply_delta_to_value(value: &mut Value, delta: &WorldDelta) -> Result<(), StoreError> {
    apply_world_delta_to_value(value, delta)
        .map_err(|err| StoreError::Journal(format!("snapshot error: {err}")))
}
