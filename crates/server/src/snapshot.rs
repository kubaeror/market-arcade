//! World snapshot preparation, fingerprinting and persistence statistics.
//!
//! Snapshot preparation (JSON value conversion, fingerprinting, byte counting
//! and `StoredWorld` construction) runs on Tokio's blocking thread pool via
//! [`tokio::task::spawn_blocking`], never while holding the world mutex and
//! never on an async executor worker thread. Callers only clone the world under
//! the lock (capturing a consistent point-in-time state) and then release the
//! lock before awaiting this module.

use std::io::{self, Write};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use engine::world::World;
use persistence::StoredWorld;
use serde_json::Value;

use crate::state::now_ms;

/// Prepared snapshot alongside bookkeeping markers.
#[derive(Debug)]
pub struct PreparedSnapshot {
    /// World revision captured in the snapshot (after any volatile bump).
    pub revision: u64,
    /// Deterministic FNV-1a fingerprint of the serialized snapshot payload.
    pub fingerprint: u64,
    /// Snapshot row ready for `WorldStore::save`.
    pub snapshot: StoredWorld,
    /// Number of JSON bytes serialized for the snapshot payload.
    pub serialized_bytes: u64,
    /// Wall duration of snapshot value conversion + fingerprinting in ms.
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

struct FnvWriter {
    hash: u64,
    len: u64,
}

impl FnvWriter {
    fn new() -> Self {
        Self {
            hash: 0xCBF2_9CE4_8422_2325,
            len: 0,
        }
    }
}

impl Write for FnvWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &byte in buf {
            self.hash ^= u64::from(byte);
            self.hash = self.hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        self.len = self
            .len
            .saturating_add(u64::try_from(buf.len()).unwrap_or(u64::MAX));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Deterministic 64-bit FNV-1a fingerprint of a serialized snapshot payload,
/// plus the serialized byte length. Streams the JSON encoding into the hash
/// without allocating an intermediate byte vector; the byte stream is
/// identical to `serde_json::to_vec(value)`.
///
/// # Errors
///
/// Returns the underlying `serde_json` error when the value cannot be encoded.
pub fn snapshot_fingerprint_with_len(value: &Value) -> Result<(u64, u64), serde_json::Error> {
    let mut writer = FnvWriter::new();
    serde_json::to_writer(&mut writer, value)?;
    Ok((writer.hash, writer.len))
}

/// Deterministic 64-bit FNV-1a fingerprint of a serialized snapshot payload.
///
/// # Errors
///
/// Returns the underlying `serde_json` error when the value cannot be encoded.
pub fn snapshot_fingerprint(value: &Value) -> Result<u64, serde_json::Error> {
    snapshot_fingerprint_with_len(value).map(|(hash, _)| hash)
}

fn elapsed_ms(start: std::time::Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn prepare_snapshot_blocking(
    mut world: World,
    last_revision: u64,
    last_fingerprint: Option<u64>,
    saved_at_ms: i64,
) -> Result<SnapshotPrepOutcome, String> {
    let serialize_start = std::time::Instant::now();
    let mut value = world.to_snapshot_value().map_err(|err| err.to_string())?;
    let (fingerprint, serialized_bytes) =
        snapshot_fingerprint_with_len(&value).map_err(|err| err.to_string())?;
    if world.revision <= last_revision {
        if last_fingerprint == Some(fingerprint) {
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
        let (fingerprint, serialized_bytes) =
            snapshot_fingerprint_with_len(&value).map_err(|err| err.to_string())?;
        let snapshot =
            StoredWorld::from_world_value(value, saved_at_ms).map_err(|err| err.to_string())?;
        return Ok(SnapshotPrepOutcome {
            world,
            prepared: Some(PreparedSnapshot {
                revision: snapshot.revision,
                fingerprint,
                snapshot,
                serialized_bytes,
                serialize_ms: elapsed_ms(serialize_start),
                bumped_revision: true,
            }),
        });
    }
    let snapshot =
        StoredWorld::from_world_value(value, saved_at_ms).map_err(|err| err.to_string())?;
    Ok(SnapshotPrepOutcome {
        world,
        prepared: Some(PreparedSnapshot {
            revision: snapshot.revision,
            fingerprint,
            snapshot,
            serialized_bytes,
            serialize_ms: elapsed_ms(serialize_start),
            bumped_revision: false,
        }),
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
        let value = world.to_snapshot_value().map_err(|err| err.to_string())?;
        let (fingerprint, serialized_bytes) =
            snapshot_fingerprint_with_len(&value).map_err(|err| err.to_string())?;
        if world.revision <= last_revision && last_fingerprint == Some(fingerprint) {
            return Ok(None);
        }
        let snapshot =
            StoredWorld::from_world_value(value, now_ms()).map_err(|err| err.to_string())?;
        let revision = snapshot.revision;
        Ok(Some(PreparedSnapshot {
            revision,
            fingerprint,
            snapshot,
            serialized_bytes,
            serialize_ms: elapsed_ms(serialize_start),
            bumped_revision: false,
        }))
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
    let cache = serde_json::to_value(idempotency).map_err(|err| err.to_string())?;
    let Value::Object(map) = &mut prepared.snapshot.state else {
        return Err("prepared snapshot payload is not a JSON object".to_string());
    };
    map.insert("idempotency".to_string(), cache);
    let (fingerprint, serialized_bytes) =
        snapshot_fingerprint_with_len(&prepared.snapshot.state).map_err(|err| err.to_string())?;
    prepared.fingerprint = fingerprint;
    prepared.serialized_bytes = serialized_bytes;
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

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Lock-free persistence counters shared across request and background paths.
#[derive(Debug, Default)]
pub struct PersistenceStats {
    save_attempted: AtomicU64,
    save_succeeded: AtomicU64,
    save_failed: AtomicU64,
    save_skipped_unchanged: AtomicU64,
    save_skipped_stale: AtomicU64,
    tick_persist_requests: AtomicU64,
    tick_persist_coalesced: AtomicU64,
    tick_persist_flushes: AtomicU64,
    last_save_duration_ms: AtomicU64,
    last_serialize_ms: AtomicU64,
    last_store_save_ms: AtomicU64,
    last_serialized_bytes: AtomicU64,
    last_save_lock_wait_ms: AtomicU64,
    max_save_lock_wait_ms: AtomicU64,
    last_world_lock_wait_ms: AtomicU64,
    max_world_lock_wait_ms: AtomicU64,
    last_world_lock_hold_ms: AtomicU64,
    max_world_lock_hold_ms: AtomicU64,
    last_save_success_ms: AtomicI64,
    last_save_failure_ms: AtomicI64,
}

/// Point-in-time copy of [`PersistenceStats`] for readiness/health/logs and
/// the `/api/metrics` hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PersistenceStatsSnapshot {
    /// Snapshot save attempts that reached serialization (excludes unchanged).
    pub save_attempted: u64,
    /// Successful snapshot store writes.
    pub save_succeeded: u64,
    /// Failed persistence attempts (serialization or store errors).
    pub save_failed: u64,
    /// Attempts skipped because the world matched the last saved fingerprint.
    pub save_skipped_unchanged: u64,
    /// Coalesced tick saves dropped because a newer revision is already stored.
    pub save_skipped_stale: u64,
    /// Tick-boundary coalesced persistence requests.
    pub tick_persist_requests: u64,
    /// Tick requests folded into an already-pending coalesced save.
    pub tick_persist_coalesced: u64,
    /// Coalesced tick save flushes actually attempted.
    pub tick_persist_flushes: u64,
    /// Wall duration of the last persistence attempt in ms.
    pub last_save_duration_ms: u64,
    /// Snapshot serialization duration of the last attempt in ms.
    pub last_serialize_ms: u64,
    /// Store save call duration of the last attempt in ms.
    pub last_store_save_ms: u64,
    /// Serialized JSON payload bytes of the last prepared snapshot.
    pub last_serialized_bytes: u64,
    /// Last wait for the save/commit lock in ms.
    pub last_save_lock_wait_ms: u64,
    /// Maximum observed wait for the save/commit lock in ms.
    pub max_save_lock_wait_ms: u64,
    /// Last wait for the world mutex in persistence paths in ms.
    pub last_world_lock_wait_ms: u64,
    /// Maximum observed wait for the world mutex in persistence paths in ms.
    pub max_world_lock_wait_ms: u64,
    /// Last world mutex hold duration for clone/swap in ms.
    pub last_world_lock_hold_ms: u64,
    /// Maximum observed world mutex hold duration for clone/swap in ms.
    pub max_world_lock_hold_ms: u64,
    /// Real UTC ms of the last successful store save (0 when never).
    pub last_save_success_ms: i64,
    /// Real UTC ms of the last failed persistence attempt (0 when never).
    pub last_save_failure_ms: i64,
}

impl PersistenceStats {
    pub(crate) fn record_save_lock_wait(&self, elapsed: Duration) {
        let ms = duration_ms(elapsed);
        self.last_save_lock_wait_ms.store(ms, Ordering::Relaxed);
        self.max_save_lock_wait_ms.fetch_max(ms, Ordering::Relaxed);
    }

    pub(crate) fn record_world_lock_wait(&self, elapsed: Duration) {
        let ms = duration_ms(elapsed);
        self.last_world_lock_wait_ms.store(ms, Ordering::Relaxed);
        self.max_world_lock_wait_ms.fetch_max(ms, Ordering::Relaxed);
    }

    pub(crate) fn record_world_lock_hold(&self, elapsed: Duration) {
        let ms = duration_ms(elapsed);
        self.last_world_lock_hold_ms.store(ms, Ordering::Relaxed);
        self.max_world_lock_hold_ms.fetch_max(ms, Ordering::Relaxed);
    }

    pub(crate) fn record_attempt(&self) {
        self.save_attempted.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_prepared(&self, serialize_ms: u64, serialized_bytes: u64) {
        self.last_serialize_ms
            .store(serialize_ms, Ordering::Relaxed);
        self.last_serialized_bytes
            .store(serialized_bytes, Ordering::Relaxed);
    }

    pub(crate) fn record_store_save(&self, elapsed: Duration) {
        self.last_store_save_ms
            .store(duration_ms(elapsed), Ordering::Relaxed);
    }

    pub(crate) fn record_success(&self, elapsed: Duration, now_ms: i64) {
        self.save_succeeded.fetch_add(1, Ordering::Relaxed);
        self.last_save_duration_ms
            .store(duration_ms(elapsed), Ordering::Relaxed);
        self.last_save_success_ms
            .store(now_ms.max(1), Ordering::Relaxed);
    }

    pub(crate) fn record_failure(&self, elapsed: Duration, now_ms: i64) {
        self.save_failed.fetch_add(1, Ordering::Relaxed);
        self.last_save_duration_ms
            .store(duration_ms(elapsed), Ordering::Relaxed);
        self.last_save_failure_ms
            .store(now_ms.max(1), Ordering::Relaxed);
    }

    pub(crate) fn record_failed_attempt(&self, elapsed: Duration, now_ms: i64) {
        self.save_attempted.fetch_add(1, Ordering::Relaxed);
        self.record_failure(elapsed, now_ms);
    }

    pub(crate) fn record_skipped_unchanged(&self) {
        self.save_skipped_unchanged.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_skipped_stale(&self, elapsed: Duration) {
        self.save_skipped_stale.fetch_add(1, Ordering::Relaxed);
        self.last_save_duration_ms
            .store(duration_ms(elapsed), Ordering::Relaxed);
    }

    pub(crate) fn record_tick_request(&self) {
        self.tick_persist_requests.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_tick_coalesced(&self) {
        self.tick_persist_coalesced.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_tick_flush(&self) {
        self.tick_persist_flushes.fetch_add(1, Ordering::Relaxed);
    }

    /// Returns a consistent-enough point-in-time snapshot of all counters for
    /// `/api/ready` extensions, logs and the `/api/metrics` hook.
    #[must_use]
    pub fn snapshot(&self) -> PersistenceStatsSnapshot {
        PersistenceStatsSnapshot {
            save_attempted: self.save_attempted.load(Ordering::Relaxed),
            save_succeeded: self.save_succeeded.load(Ordering::Relaxed),
            save_failed: self.save_failed.load(Ordering::Relaxed),
            save_skipped_unchanged: self.save_skipped_unchanged.load(Ordering::Relaxed),
            save_skipped_stale: self.save_skipped_stale.load(Ordering::Relaxed),
            tick_persist_requests: self.tick_persist_requests.load(Ordering::Relaxed),
            tick_persist_coalesced: self.tick_persist_coalesced.load(Ordering::Relaxed),
            tick_persist_flushes: self.tick_persist_flushes.load(Ordering::Relaxed),
            last_save_duration_ms: self.last_save_duration_ms.load(Ordering::Relaxed),
            last_serialize_ms: self.last_serialize_ms.load(Ordering::Relaxed),
            last_store_save_ms: self.last_store_save_ms.load(Ordering::Relaxed),
            last_serialized_bytes: self.last_serialized_bytes.load(Ordering::Relaxed),
            last_save_lock_wait_ms: self.last_save_lock_wait_ms.load(Ordering::Relaxed),
            max_save_lock_wait_ms: self.max_save_lock_wait_ms.load(Ordering::Relaxed),
            last_world_lock_wait_ms: self.last_world_lock_wait_ms.load(Ordering::Relaxed),
            max_world_lock_wait_ms: self.max_world_lock_wait_ms.load(Ordering::Relaxed),
            last_world_lock_hold_ms: self.last_world_lock_hold_ms.load(Ordering::Relaxed),
            max_world_lock_hold_ms: self.max_world_lock_hold_ms.load(Ordering::Relaxed),
            last_save_success_ms: self.last_save_success_ms.load(Ordering::Relaxed),
            last_save_failure_ms: self.last_save_failure_ms.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        PreparedSnapshot, patch_idempotency_snapshot, snapshot_fingerprint,
        snapshot_fingerprint_with_len,
    };

    #[test]
    fn streaming_fingerprint_matches_vec_fnv_and_byte_len() {
        let value = json!({
            "a": [1, 2, 3],
            "b": {"text": "hello", "null": null, "flag": true},
            "revision": 42
        });
        let bytes = serde_json::to_vec(&value).expect("encode");
        let mut expected = 0xCBF2_9CE4_8422_2325_u64;
        for &byte in &bytes {
            expected ^= u64::from(byte);
            expected = expected.wrapping_mul(0x0000_0100_0000_01B3);
        }
        assert_eq!(snapshot_fingerprint(&value).expect("fingerprint"), expected);
        assert_eq!(
            snapshot_fingerprint_with_len(&value).expect("fingerprint + len"),
            (expected, u64::try_from(bytes.len()).unwrap())
        );
    }

    #[test]
    fn patching_idempotency_snapshot_matches_full_value_fingerprint() {
        let mut idempotency = engine::idempotency::IdempotencyState::default();
        idempotency.insert(
            engine::idempotency::IdempotencyState::map_key("p_1", "scope", "key"),
            engine::idempotency::IdempotencyEntry {
                profile_id: "p_1".to_string(),
                scope: "scope".to_string(),
                request_hash: 42,
                status: 200,
                response: json!({"ok": true}),
                revision: 5,
                world_time_ms: 1234,
                created_at_ms: 5678,
            },
        );
        let base = json!({"revision": 5, "idempotency": {"entries": {}}});
        let expected_value = json!({
            "revision": 5,
            "idempotency": serde_json::to_value(&idempotency).expect("idempotency value"),
        });
        let snapshot = persistence::StoredWorld::from_world_value(base, 1000).expect("snapshot");
        let mut prepared = PreparedSnapshot {
            revision: 5,
            fingerprint: snapshot_fingerprint(&snapshot.state).expect("fingerprint"),
            snapshot,
            serialized_bytes: 0,
            serialize_ms: 0,
            bumped_revision: true,
        };
        patch_idempotency_snapshot(&mut prepared, &idempotency).expect("patch");
        assert_eq!(prepared.snapshot.state, expected_value);
        let (fingerprint, bytes) =
            snapshot_fingerprint_with_len(&expected_value).expect("expected fingerprint");
        assert_eq!(prepared.fingerprint, fingerprint);
        assert_eq!(prepared.serialized_bytes, bytes);
    }
}
