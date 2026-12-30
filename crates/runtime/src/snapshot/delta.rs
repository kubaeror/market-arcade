//! Off-executor incremental delta preparation for journal commits (T47).

use engine::world::{World, WorldDelta, WorldMarker};
use persistence::StoredDelta;

use super::bridge::stored_delta_from_world_delta;
use crate::types::now_ms;

/// Encoded delta ready for a durable journal append.
#[derive(Debug)]
pub struct PreparedDelta {
    /// Decoded deterministic top-level world patch.
    pub delta: WorldDelta,
    /// Deterministically compressed journal envelope row.
    pub stored: StoredDelta,
    /// Wall duration of change detection + delta serialization/compression.
    pub serialize_ms: u64,
    /// Uncompressed delta JSON bytes.
    pub uncompressed_bytes: u64,
    /// Compressed stored envelope bytes.
    pub stored_bytes: u64,
    /// Number of real copy-on-write top-level partitions changed (excluding
    /// scalar raw header fields).
    pub changed_cow_partitions: usize,
    /// Number of scalar raw header patch operations written.
    pub raw_fields_written: usize,
}

/// Outcome of preparing an incremental delta; returns the (possibly revision
/// bumped) trial world.
#[derive(Debug)]
pub struct DeltaPrepOutcome {
    /// Trial world with optimistic revision bump applied when volatile-only.
    pub world: World,
    /// `None` when no persisted partition changed.
    pub prepared: Option<PreparedDelta>,
}

fn elapsed_ms(start: std::time::Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[allow(clippy::needless_pass_by_value)]
fn prepare_delta_blocking(
    mut world: World,
    marker: WorldMarker,
    last_saved_revision: u64,
    schema_version: u32,
) -> Result<DeltaPrepOutcome, String> {
    let start = std::time::Instant::now();
    let Some(delta) = world
        .delta_since(&marker, last_saved_revision)
        .map_err(|err| err.to_string())?
    else {
        return Ok(DeltaPrepOutcome {
            world,
            prepared: None,
        });
    };
    let cow_partition_names = World::persisted_cow_partition_names();
    let total_patch_ops = delta.sets.len().saturating_add(delta.removes.len());
    let changed_cow_partitions = delta
        .sets
        .keys()
        .chain(delta.removes.iter())
        .filter(|name| cow_partition_names.contains(&name.as_str()))
        .count();
    let raw_fields_written = total_patch_ops.saturating_sub(changed_cow_partitions);
    let stored = stored_delta_from_world_delta(&delta, schema_version, now_ms())
        .map_err(|err| err.to_string())?;
    let uncompressed_bytes = stored.uncompressed_bytes;
    let stored_bytes = stored.stored_bytes();
    Ok(DeltaPrepOutcome {
        world,
        prepared: Some(PreparedDelta {
            delta,
            stored,
            serialize_ms: elapsed_ms(start),
            uncompressed_bytes,
            stored_bytes,
            changed_cow_partitions,
            raw_fields_written,
        }),
    })
}

/// Builds and encodes a `WorldDelta` relative to `marker` on Tokio's blocking
/// pool (never on an async executor worker or while holding the world lock).
///
/// # Errors
///
/// Returns a descriptive error when delta detection, serialization or envelope
/// encoding fails or the blocking task fails.
pub async fn prepare_delta_off_executor(
    world: World,
    marker: WorldMarker,
    last_saved_revision: u64,
    schema_version: u32,
) -> Result<DeltaPrepOutcome, String> {
    tokio::task::spawn_blocking(move || {
        prepare_delta_blocking(world, marker, last_saved_revision, schema_version)
    })
    .await
    .map_err(|err| format!("delta serialization task failed: {err}"))?
}
