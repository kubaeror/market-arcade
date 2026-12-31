use serde_json::{Value, json};

use super::migrate::run_migration_steps;
use super::{
    OLDEST_SUPPORTED_SCHEMA_VERSION, SNAPSHOT_MIGRATIONS, SnapshotMetadata, SnapshotMigrationStep,
    WORLD_SCHEMA_VERSION, migrate_snapshot,
};
use crate::error::WorldError;

fn add_v2_field(object: &mut serde_json::Map<String, Value>) -> Result<(), WorldError> {
    if object.contains_key("legacy_marker") {
        return Err(WorldError::Snapshot("v1_to_v2 applied twice".to_string()));
    }
    object.insert("legacy_marker".to_string(), json!("v1"));
    Ok(())
}

fn drop_legacy_marker(object: &mut serde_json::Map<String, Value>) -> Result<(), WorldError> {
    if object.remove("legacy_marker").is_none() {
        return Err(WorldError::Snapshot(
            "v2_to_v3 requires legacy_marker".to_string(),
        ));
    }
    Ok(())
}

#[test]
fn migration_rejects_newer_and_missing_versions() {
    let newer = json!({ "schema_version": WORLD_SCHEMA_VERSION + 1 });
    let err = migrate_snapshot(newer).unwrap_err();
    assert!(matches!(
        err,
        WorldError::Domain(domain::DomainError::UnsupportedSchema { .. })
    ));
    let missing = json!({});
    let err = migrate_snapshot(missing).unwrap_err();
    assert!(err.to_string().contains("schema_version"));
    let current = json!({ "schema_version": WORLD_SCHEMA_VERSION });
    assert!(migrate_snapshot(current).is_ok());
}

#[test]
fn migration_rejects_malformed_versions_and_non_objects() {
    for value in [
        json!([]),
        json!({"schema_version": 0}),
        json!({"schema_version": -1}),
        json!({"schema_version": "1"}),
        json!({"schema_version": 1.5}),
    ] {
        let err = migrate_snapshot(value).unwrap_err();
        assert!(matches!(err, WorldError::Snapshot(_)), "{err:?}");
    }
}

#[test]
fn ordered_migration_steps_run_deterministically() {
    const STEPS: &[SnapshotMigrationStep] = &[
        SnapshotMigrationStep {
            from: 1,
            to: 2,
            name: "v1_to_v2",
            migrate: add_v2_field,
        },
        SnapshotMigrationStep {
            from: 2,
            to: 3,
            name: "v2_to_v3",
            migrate: drop_legacy_marker,
        },
    ];
    let input = json!({"schema_version": 1, "revision": 7});
    let first = run_migration_steps(input.clone(), 3, STEPS).expect("migrates");
    let second = run_migration_steps(input, 3, STEPS).expect("migrates again");
    assert_eq!(first, second);
    assert_eq!(first, json!({"schema_version": 3, "revision": 7}));
    let rerun = run_migration_steps(first.clone(), 3, STEPS).expect("already-migrated is a no-op");
    assert_eq!(rerun, first);
    assert_eq!(WORLD_SCHEMA_VERSION, 2);
    assert_eq!(OLDEST_SUPPORTED_SCHEMA_VERSION, 1);
    assert_eq!(SNAPSHOT_MIGRATIONS.len(), 1);
    assert_eq!(SNAPSHOT_MIGRATIONS[0].from, 1);
    assert_eq!(SNAPSHOT_MIGRATIONS[0].to, 2);
    assert_eq!(SNAPSHOT_MIGRATIONS[0].name, "v1_to_v2");
}

#[test]
fn v1_to_v2_migration_drops_legacy_derived_maps_deterministically() {
    let input = json!({
        "schema_version": 1,
        "revision": 7,
        "catalog": {"skus": {"k": {}}, "bases": {}},
        "market": {"seeds": {"k": {"seed_price_cents": 1}}, "orders": {}},
        "unrelated": true
    });
    let first = migrate_snapshot(input.clone()).expect("migrates");
    let second = migrate_snapshot(input).expect("migrates deterministically");
    assert_eq!(first, second);
    assert_eq!(
        first,
        json!({
            "schema_version": 2,
            "revision": 7,
            "market": {"orders": {}},
            "unrelated": true
        })
    );
    let rerun = migrate_snapshot(first.clone()).expect("already migrated is no-op");
    assert_eq!(rerun, first);
}

#[test]
fn migration_reports_missing_or_invalid_step_paths() {
    let gap = migrate_snapshot(json!({"schema_version": 0})).unwrap_err();
    assert!(matches!(gap, WorldError::Snapshot(_)));
    let err = run_migration_steps(
        json!({"schema_version": 1}),
        3,
        &[SnapshotMigrationStep {
            from: 1,
            to: 3,
            name: "skips_v2",
            migrate: add_v2_field,
        }],
    )
    .unwrap_err();
    assert!(err.to_string().contains("invalid migration step"));
    let err = run_migration_steps(
        json!({"schema_version": 1}),
        3,
        &[SnapshotMigrationStep {
            from: 1,
            to: 2,
            name: "v1_to_v2",
            migrate: add_v2_field,
        }],
    )
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("no migration path from schema version 2 to 3"),
        "{err}"
    );
    let err = run_migration_steps(json!({"schema_version": 1}), 3, &[]).unwrap_err();
    assert!(err.to_string().contains("no migration path"));
}

#[test]
fn migration_preserves_metadata_and_roundtrips_current() {
    let current = json!({
        "schema_version": WORLD_SCHEMA_VERSION,
        "revision": 1,
        "snapshot_meta": SnapshotMetadata {
            catalog_version: "1.0.0".to_string(),
            ..SnapshotMetadata::default()
        }
    });
    assert_eq!(migrate_snapshot(current.clone()).expect("current"), current);
}
