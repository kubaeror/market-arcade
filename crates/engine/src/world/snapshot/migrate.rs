use domain::DomainError;
use serde_json::{Map, Value};

use crate::error::WorldError;

/// Current snapshot schema version written by this build.
pub const WORLD_SCHEMA_VERSION: u32 = 2;
/// Oldest snapshot schema version this build can migrate.
pub const OLDEST_SUPPORTED_SCHEMA_VERSION: u32 = 1;

/// One ordered snapshot schema migration step.
#[derive(Clone, Copy)]
pub struct SnapshotMigrationStep {
    /// Version the step accepts.
    pub from: u32,
    /// Version the step produces; must equal `from + 1`.
    pub to: u32,
    /// Short human-readable step name used in errors and docs.
    pub name: &'static str,
    /// In-place JSON object migration. Must be deterministic and idempotent
    /// with respect to its input for the given `from` version.
    pub migrate: fn(&mut Map<String, Value>) -> Result<(), WorldError>,
}

/// Ordered snapshot schema migrations from older versions to
/// [`WORLD_SCHEMA_VERSION`].
///
/// v1 -> v2 is the T46 compact snapshot schema bump: v1 snapshots that still
/// carried legacy derived maps (`catalog` index and `market.seeds`, both
/// ignored by serde and rebuilt by hydration) are normalized to the v2
/// canonical shape by dropping those fields; `schema_version` is then set to
/// `2` by the migration runner. The step is deterministic and idempotent.
pub const SNAPSHOT_MIGRATIONS: &[SnapshotMigrationStep] = &[SnapshotMigrationStep {
    from: 1,
    to: 2,
    name: "v1_to_v2",
    migrate: migrate_v1_to_v2,
}];

#[allow(clippy::unnecessary_wraps)]
fn migrate_v1_to_v2(object: &mut Map<String, Value>) -> Result<(), WorldError> {
    object.remove("catalog");
    if let Some(market) = object.get_mut("market").and_then(Value::as_object_mut) {
        market.remove("seeds");
    }
    Ok(())
}

/// Migrates a decoded snapshot JSON value to [`WORLD_SCHEMA_VERSION`].
///
/// The migration is deterministic, leaves the value untouched when already at
/// the current version, applies ordered per-version steps for older snapshots
/// and rejects future/missing/invalid versions with a clear error.
///
/// # Errors
///
/// Returns [`WorldError::Domain`] with [`DomainError::UnsupportedSchema`] for
/// future versions, or [`WorldError::Snapshot`] when the payload is not an
/// object, has no valid `schema_version` or has no migration path.
pub fn migrate_snapshot(value: Value) -> Result<Value, WorldError> {
    run_migration_steps(value, WORLD_SCHEMA_VERSION, SNAPSHOT_MIGRATIONS)
}

pub(super) fn run_migration_steps(
    mut value: Value,
    target_version: u32,
    steps: &[SnapshotMigrationStep],
) -> Result<Value, WorldError> {
    let Some(object) = value.as_object() else {
        return Err(WorldError::Snapshot(
            "snapshot must be a JSON object".to_string(),
        ));
    };
    let raw_version = object
        .get("schema_version")
        .ok_or_else(|| WorldError::Snapshot("snapshot is missing schema_version".to_string()))?;
    let version = raw_version
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| {
            WorldError::Snapshot(format!(
                "snapshot has invalid schema_version {raw_version} (expected a non-negative integer)"
            ))
        })?;
    if version == 0 {
        return Err(WorldError::Snapshot(
            "snapshot schema_version 0 is invalid (oldest supported is 1)".to_string(),
        ));
    }
    if version > target_version {
        return Err(WorldError::Domain(DomainError::UnsupportedSchema {
            found: version,
            supported: target_version,
        }));
    }
    if version < OLDEST_SUPPORTED_SCHEMA_VERSION {
        return Err(WorldError::Snapshot(format!(
            "snapshot schema version {version} is older than supported minimum {OLDEST_SUPPORTED_SCHEMA_VERSION}"
        )));
    }
    let mut current = version;
    while current < target_version {
        let expected_to = current
            .checked_add(1)
            .ok_or_else(|| WorldError::Snapshot("schema version overflow".to_string()))?;
        let step = steps
            .iter()
            .find(|step| step.from == current)
            .ok_or_else(|| {
                WorldError::Snapshot(format!(
                    "no migration path from schema version {current} to {target_version}"
                ))
            })?;
        if step.to != expected_to {
            return Err(WorldError::Snapshot(format!(
                "invalid migration step `{}`: expected {current} -> {expected_to}, got {}",
                step.name, step.to
            )));
        }
        let Some(object) = value.as_object_mut() else {
            return Err(WorldError::Snapshot(
                "snapshot must be a JSON object".to_string(),
            ));
        };
        (step.migrate)(object)?;
        object.insert("schema_version".to_string(), Value::from(step.to));
        current = step.to;
    }
    Ok(value)
}
