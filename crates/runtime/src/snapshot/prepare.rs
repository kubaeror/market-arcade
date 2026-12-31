//! Snapshot preparation, checkpoint and idempotency patching helpers.

use engine::snapshot::canonical_world_snapshot;
use engine::world::World;
use persistence::StoredWorld;
use serde_json::Value;

use super::bridge::{
    stored_world_from_canonical, stored_world_from_canonical_json, stored_world_from_value,
};
use super::fingerprint::snapshot_fingerprint_with_len;
use crate::types::now_ms;

/// Prepared snapshot alongside bookkeeping markers.
#[derive(Debug)]
pub struct PreparedSnapshot {
    /// World revision captured in the snapshot (after any volatile bump).
    pub revision: u64,
    /// Deterministic FNV-1a fingerprint of the serialized snapshot payload.
    pub fingerprint: u64,
    /// Snapshot row ready for `WorldStore::save`.
    pub snapshot: StoredWorld,
    /// Number of uncompressed JSON bytes serialized for the snapshot payload.
    pub serialized_bytes: u64,
    /// Number of compressed stored envelope bytes (header + payload).
    pub stored_bytes: u64,
    /// Wall duration of snapshot value conversion + encoding in ms.
    pub serialize_ms: u64,
    /// `true` when the revision was bumped for a volatile-only change.
    pub bumped_revision: bool,
}

/// Result of preparing a world snapshot; returns the (possibly bumped) world.
#[derive(Debug)]
pub struct SnapshotPrepOutcome {
    /// World with persistence revision bump applied when necessary.
    pub world: World,
    /// `None` when the world is byte-for-byte unchanged since the last save.
    pub prepared: Option<PreparedSnapshot>,
}

fn elapsed_ms(start: std::time::Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn prepare_snapshot_blocking(
    world: World,
    last_revision: u64,
    last_fingerprint: Option<u64>,
    saved_at_ms: i64,
) -> Result<SnapshotPrepOutcome, String> {
    prepare_snapshot_blocking_with(
        world,
        last_revision,
        last_fingerprint,
        saved_at_ms,
        |value| snapshot_fingerprint_with_len(value).map_err(|err| err.to_string()),
    )
}

fn prepared_from_snapshot(
    snapshot: StoredWorld,
    serialize_start: std::time::Instant,
    bumped_revision: bool,
) -> PreparedSnapshot {
    PreparedSnapshot {
        revision: snapshot.revision,
        fingerprint: snapshot.fingerprint,
        stored_bytes: snapshot.stored_bytes(),
        serialized_bytes: snapshot.uncompressed_bytes,
        snapshot,
        serialize_ms: elapsed_ms(serialize_start),
        bumped_revision,
    }
}

pub(super) fn prepare_snapshot_blocking_with<F>(
    mut world: World,
    last_revision: u64,
    last_fingerprint: Option<u64>,
    saved_at_ms: i64,
    fingerprint: F,
) -> Result<SnapshotPrepOutcome, String>
where
    F: FnOnce(&Value) -> Result<(u64, u64), String>,
{
    let serialize_start = std::time::Instant::now();
    if world.revision > last_revision {
        // Newer revisions always persist a fresh snapshot: encode canonical
        // bytes directly from the world without building a `Value` tree or
        // running the streaming fingerprint pass. Fingerprinting overlaps
        // zstd compression inside the envelope encoder.
        let snapshot =
            stored_world_from_canonical(&world, saved_at_ms).map_err(|err| err.to_string())?;
        return Ok(SnapshotPrepOutcome {
            prepared: Some(prepared_from_snapshot(snapshot, serialize_start, false)),
            world,
        });
    }
    let mut value = world.to_snapshot_value().map_err(|err| err.to_string())?;
    // At the same or older revision the streaming fingerprint detects
    // unchanged/volatile payloads and the payload is patched in place for a
    // volatile-only revision bump.
    let (value_fingerprint, _) = fingerprint(&value)?;
    if last_fingerprint == Some(value_fingerprint) {
        return Ok(SnapshotPrepOutcome {
            world,
            prepared: None,
        });
    }
    // Volatile-only change (sub-tick clock, heartbeat): bump the revision
    // in the captured world and patch the already-serialized payload
    // instead of re-encoding the whole world. `revision` is a single
    // top-level integer field, so this matches serializing the bumped
    // world byte-for-byte.
    world.bump_revision_for_persistence(last_revision);
    if let Value::Object(map) = &mut value {
        map.insert("revision".to_string(), Value::from(world.revision));
    }
    let snapshot = stored_world_from_value(value, saved_at_ms).map_err(|err| err.to_string())?;
    Ok(SnapshotPrepOutcome {
        world,
        prepared: Some(prepared_from_snapshot(snapshot, serialize_start, true)),
    })
}

/// Serializes `world` into a snapshot on Tokio's blocking pool, off the async
/// executor and without requiring the world mutex.
///
/// Returns `prepared: None` when the world revision is not newer than
/// `last_revision` and the payload fingerprint equals `last_fingerprint`.
///
/// # Errors
///
/// Returns a descriptive error when the snapshot cannot be serialized or the
/// blocking task fails.
pub async fn prepare_snapshot_off_executor(
    world: World,
    last_revision: u64,
    last_fingerprint: Option<u64>,
) -> Result<SnapshotPrepOutcome, String> {
    tokio::task::spawn_blocking(move || {
        prepare_snapshot_blocking(world, last_revision, last_fingerprint, now_ms())
    })
    .await
    .map_err(|err| format!("snapshot serialization task failed: {err}"))?
}

/// Prepares a revision-neutral checkpoint snapshot off the async executor.
///
/// Unlike [`prepare_snapshot_off_executor`], a volatile or catch-up progress
/// change at the same (or older) revision does **not** bump the world
/// revision: the returned snapshot keeps the world's exact revision so the
/// caller can persist it through [`persistence::WorldStore::save_checkpoint`].
/// Returns `None` when the revision and payload fingerprint are unchanged.
///
/// # Errors
///
/// Returns a descriptive error when the snapshot cannot be serialized or the
/// blocking task fails.
pub async fn prepare_checkpoint_snapshot_off_executor(
    world: World,
    last_revision: u64,
    last_fingerprint: Option<u64>,
) -> Result<Option<PreparedSnapshot>, String> {
    tokio::task::spawn_blocking(move || {
        let serialize_start = std::time::Instant::now();
        if world.revision > last_revision {
            // A newer revision always persists: encode canonical bytes
            // directly and overlap FNV fingerprinting with zstd compression
            // inside the envelope encoder.
            let snapshot =
                stored_world_from_canonical(&world, now_ms()).map_err(|err| err.to_string())?;
            return Ok(Some(prepared_from_snapshot(
                snapshot,
                serialize_start,
                false,
            )));
        }
        let canonical = canonical_world_snapshot(&world).map_err(|err| err.to_string())?;
        if last_fingerprint == Some(canonical.fingerprint) {
            return Ok(None);
        }
        let snapshot = stored_world_from_canonical_json(&world, &canonical, now_ms())
            .map_err(|err| err.to_string())?;
        Ok(Some(prepared_from_snapshot(
            snapshot,
            serialize_start,
            false,
        )))
    })
    .await
    .map_err(|err| format!("snapshot serialization task failed: {err}"))?
}

/// Updates an already-prepared snapshot payload with the current idempotency
/// cache and re-fingerprints/re-counts the modified payload.
///
/// Used only on the rare idempotent-mutation volatile-only edge path: the
/// first snapshot preparation already bumped the revision, then the cache
/// entry (and response body) must be persisted in the same payload. Patching
/// the bounded `idempotency` object avoids re-encoding the whole `World` a
/// second time while producing the same JSON as a fresh full serialization.
///
/// # Errors
///
/// Returns a descriptive error when the cache cannot be serialized or the
/// prepared snapshot payload is not a JSON object.
pub fn patch_idempotency_snapshot(
    prepared: &mut PreparedSnapshot,
    idempotency: &engine::idempotency::IdempotencyState,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    let mut value = prepared
        .snapshot
        .decoded_value()
        .map_err(|err| format!("snapshot decode failed: {err}"))?;
    let cache = serde_json::to_value(idempotency).map_err(|err| err.to_string())?;
    let Value::Object(map) = &mut value else {
        return Err("prepared snapshot payload is not a JSON object".to_string());
    };
    map.insert("idempotency".to_string(), cache);
    let snapshot = stored_world_from_value(value, prepared.snapshot.saved_at_ms)
        .map_err(|err| err.to_string())?;
    prepared.revision = snapshot.revision;
    prepared.fingerprint = snapshot.fingerprint;
    prepared.serialized_bytes = snapshot.uncompressed_bytes;
    prepared.stored_bytes = snapshot.stored_bytes();
    prepared.snapshot = snapshot;
    prepared.serialize_ms = prepared.serialize_ms.saturating_add(elapsed_ms(start));
    Ok(())
}

/// Serializes a world unconditionally (operator reset) off the async executor.
///
/// # Errors
///
/// Returns a descriptive error when the snapshot cannot be serialized or the
/// blocking task fails.
pub async fn prepare_unconditional_snapshot_off_executor(
    world: World,
) -> Result<(World, PreparedSnapshot), String> {
    tokio::task::spawn_blocking(move || {
        let outcome = prepare_snapshot_blocking(world, 0, None, now_ms())?;
        match outcome.prepared {
            Some(prepared) => Ok((outcome.world, prepared)),
            None => Err("unconditional snapshot unexpectedly skipped".to_string()),
        }
    })
    .await
    .map_err(|err| format!("snapshot serialization task failed: {err}"))?
}
