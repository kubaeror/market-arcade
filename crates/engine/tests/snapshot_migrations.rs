//! Golden snapshot fixture, migration framework, metadata drift and runtime
//! data validation tests (audit M-3/M-4).

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use domain::content::config::{BoomsConfig, PredictionsConfig};
use engine::WorldError;
use engine::catalog_index::CatalogIndex;
use engine::market::MarketState;
use engine::world::{
    SnapshotDrift, WORLD_SCHEMA_VERSION, World, migrate_snapshot, snapshot_metadata_for,
    validate_runtime_data,
};
use serde_json::{Value, json};

const T0: i64 = 1_000_000_000_000;

fn data_dir() -> PathBuf {
    common::curated_data_dir()
}

fn full_data_dir() -> PathBuf {
    common::repository_data_dir()
}

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/snapshots")
        .join(name)
}

fn load_fixture(name: &str) -> Value {
    let text = std::fs::read_to_string(fixture_path(name))
        .unwrap_or_else(|err| panic!("read fixture {name}: {err}"));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse fixture {name}: {err}"))
}

#[test]
fn current_v2_fixture_migrates_deterministically_and_roundtrips() {
    let value = load_fixture("v2_current.json");
    assert_eq!(value["schema_version"], json!(WORLD_SCHEMA_VERSION));

    let first = migrate_snapshot(value.clone()).expect("migrate current v2");
    let second = migrate_snapshot(value.clone()).expect("migrate current v2 again");
    assert_eq!(first, second, "migration must be deterministic");
    assert_eq!(first, value, "current snapshots are preserved verbatim");

    let world = World::from_snapshot_value(first).expect("decode current v2 fixture");
    assert_eq!(world.schema_version, WORLD_SCHEMA_VERSION);
    let metadata = world
        .snapshot_meta
        .as_ref()
        .expect("current fixture carries snapshot metadata");
    assert_eq!(metadata.catalog_version, "1.0.0");
    assert_eq!(metadata.content_version, "1.0.0");
    assert_eq!(metadata.catalog_fingerprint.len(), 16);
    assert_eq!(metadata.catalog_structure_fingerprint.len(), 16);
    assert_eq!(metadata.content_fingerprint.len(), 16);
    assert_eq!(metadata.config_fingerprint.len(), 16);
    let (catalog, content) = common::load_catalog_and_content(&full_data_dir());
    let expected_metadata = snapshot_metadata_for(&catalog, &content, &content.config)
        .expect("build expected metadata");
    assert_eq!(expected_metadata.catalog_fingerprint, "04d946c0e6642fc2");
    assert_eq!(
        expected_metadata.catalog_structure_fingerprint,
        "d7e32dcc165fc709"
    );
    assert_eq!(
        world.snapshot_meta.as_ref(),
        Some(&expected_metadata),
        "golden fixture fingerprints must match current committed data"
    );

    let reserialized = world.to_snapshot_value().expect("serialize world");
    assert_eq!(
        reserialized, value,
        "golden fixture must match canonical current serialization"
    );
    let decoded_again = World::from_snapshot_value(reserialized).expect("decode reserialized");
    assert_eq!(decoded_again, world);
}

#[test]
fn pre_bump_v1_fixture_migrates_deterministically_to_v2() {
    let value = load_fixture("v1_pre_bump.json");
    assert_eq!(value["schema_version"], json!(1));
    assert!(value.get("catalog").is_some());
    assert!(value["market"].get("seeds").is_some());

    let first = migrate_snapshot(value.clone()).expect("migrate v1 golden");
    let second = migrate_snapshot(value.clone()).expect("migrate v1 golden again");
    assert_eq!(first, second, "v1 -> v2 migration must be deterministic");
    assert_eq!(first["schema_version"], json!(WORLD_SCHEMA_VERSION));
    assert!(
        first.get("catalog").is_none(),
        "legacy derived catalog dropped"
    );
    assert!(
        first["market"].get("seeds").is_none(),
        "legacy derived seeds dropped"
    );
    let rerun = migrate_snapshot(first.clone()).expect("migrated v2 is a no-op");
    assert_eq!(rerun, first);

    let world = World::from_snapshot_value(first.clone()).expect("migrated v1 world decodes");
    assert_eq!(world.schema_version, WORLD_SCHEMA_VERSION);
    assert_eq!(world.revision, 7);
    assert_eq!(world.catalog.skus.len(), 0);
    let reserialized = world.to_snapshot_value().expect("serialize migrated world");
    assert_eq!(reserialized["schema_version"], json!(WORLD_SCHEMA_VERSION));
}

#[test]
fn snapshot_serialization_omits_derived_catalog_and_seed_maps() {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let world = engine::world::initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("world initializes");
    assert!(!world.catalog.skus.is_empty());
    assert!(!world.market.seeds.is_empty());

    let value = world.to_snapshot_value().expect("snapshot");
    let object = value.as_object().expect("snapshot object");
    assert!(!object.contains_key("catalog"));
    assert!(
        !object["market"]
            .as_object()
            .expect("market object")
            .contains_key("seeds")
    );

    let decoded = World::from_snapshot_value(value).expect("decode");
    assert!(decoded.catalog.skus.is_empty());
    assert!(decoded.market.seeds.is_empty());
    decoded
        .validate_invariants()
        .expect("freshly decoded snapshot passes intrinsic invariants");
}

#[test]
fn hydration_rebuilds_derived_catalog_and_seeds_idempotently() {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let initialized =
        engine::world::initialize_new_world(&catalog, &content, &content.config, 730, T0)
            .expect("world initializes");
    let expected_catalog = CatalogIndex::from_catalog(&catalog);
    let expected_seeds = MarketState::from_catalog(&catalog).seeds;

    // A legacy-shaped snapshot may still carry the old derived maps; decoding
    // ignores them and starts empty, then hydration rebuilds from the catalog.
    let mut legacy_value = initialized.to_snapshot_value().expect("snapshot");
    legacy_value
        .as_object_mut()
        .expect("snapshot object")
        .insert(
            "catalog".to_string(),
            serde_json::to_value(initialized.catalog.as_ref()).expect("catalog json"),
        );
    legacy_value["market"]
        .as_object_mut()
        .expect("market object")
        .insert(
            "seeds".to_string(),
            serde_json::to_value(&initialized.market.seeds).expect("seeds json"),
        );
    let mut world = World::from_snapshot_value(legacy_value).expect("legacy snapshot decodes");
    assert!(world.catalog.skus.is_empty());
    assert!(world.market.seeds.is_empty());
    let err = world
        .validate_against_catalog(&catalog)
        .expect_err("unhydrated snapshot is rejected");
    assert!(err.to_string().contains("out of sync"), "{err}");

    world
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrates decoded snapshot");
    assert_eq!(world.catalog_version, catalog.catalog_version);
    assert_eq!(world.catalog_schema_version, catalog.schema_version);
    assert_eq!(world.catalog.as_ref(), &expected_catalog);
    assert_eq!(world.market.seeds, expected_seeds);
    world
        .validate_against_catalog(&catalog)
        .expect("hydrated snapshot matches loaded catalog");

    let once = world.clone();
    world
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydration is idempotent");
    assert_eq!(world, once);

    // Hydration also repairs empty derived maps in an in-memory world whose
    // catalog version/metadata already match.
    let mut cleared = initialized.clone();
    cleared.catalog = Arc::new(CatalogIndex::default());
    cleared.market.seeds.clear();
    cleared
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrates empty maps");
    assert_eq!(cleared.catalog.as_ref(), &expected_catalog);
    assert_eq!(cleared.market.seeds, expected_seeds);
    cleared
        .validate_against_catalog(&catalog)
        .expect("rebuilt maps validate");

    // Corrupting hydrated derived state is still rejected.
    let sku = catalog.skus[0].id.clone();
    let mut corrupt_seed = world.clone();
    corrupt_seed
        .market
        .seeds
        .get_mut(&sku)
        .expect("seed")
        .seed_price_cents += 1;
    let err = corrupt_seed
        .validate_against_catalog(&catalog)
        .expect_err("corrupt seed rejected");
    assert!(err.to_string().contains("market seeds"), "{err}");
    let mut corrupt_catalog = world;
    Arc::make_mut(&mut corrupt_catalog.catalog)
        .skus
        .remove(&sku);
    let err = corrupt_catalog
        .validate_against_catalog(&catalog)
        .expect_err("missing catalog SKU rejected");
    assert!(err.to_string().contains("catalog index"), "{err}");
}

#[test]
fn snapshot_size_drops_after_removing_derived_maps() {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let world = engine::world::initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("world initializes");
    let value = world.to_snapshot_value().expect("snapshot");
    let compact_len = serde_json::to_vec(&value).expect("encode compact").len();
    let mut legacy = value;
    legacy.as_object_mut().expect("snapshot object").insert(
        "catalog".to_string(),
        serde_json::to_value(world.catalog.as_ref()).expect("catalog json"),
    );
    legacy["market"]
        .as_object_mut()
        .expect("market object")
        .insert(
            "seeds".to_string(),
            serde_json::to_value(&world.market.seeds).expect("seeds json"),
        );
    let legacy_len = serde_json::to_vec(&legacy).expect("encode legacy").len();
    assert!(
        legacy_len > compact_len,
        "legacy shape {legacy_len} vs compact {compact_len}"
    );
    assert!(
        legacy_len.saturating_sub(compact_len) > 1_000_000,
        "expected multi-MB savings (legacy {legacy_len}, compact {compact_len})"
    );
}

#[test]
fn legacy_fixture_loads_defaults_hydrates_and_reports_missing_metadata() {
    let mut value = load_fixture("legacy_v1_minimal.json");
    assert!(value.get("snapshot_meta").is_none());
    value["catalog_schema_version"] = json!(0);
    let migrated = migrate_snapshot(value.clone()).expect("legacy v1 migrates to v2");
    let mut expected_migrated = value.clone();
    expected_migrated["schema_version"] = json!(WORLD_SCHEMA_VERSION);
    let mutated_expected = expected_migrated.as_object_mut().expect("legacy object");
    mutated_expected.remove("catalog");
    if let Some(market) = mutated_expected
        .get_mut("market")
        .and_then(Value::as_object_mut)
    {
        market.remove("seeds");
    }
    assert_eq!(migrated, expected_migrated);
    let mut world = World::from_snapshot_value(migrated).expect("decode legacy fixture");

    assert!(world.snapshot_meta.is_none());
    assert_eq!(world.catalog_schema_version, 0);
    assert!(world.quiet.counterparties.is_empty());
    assert!(!world.quiet.books_seeded);
    assert!(world.trade_journal.profiles.is_empty());
    assert!(world.catalog.skus.is_empty());
    assert!(world.market.seeds.is_empty());
    assert!(world.vault.promo_overhangs.is_empty());
    assert_eq!(world.rules.predictions, PredictionsConfig::default());
    assert_eq!(world.rules.booms, BoomsConfig::default());
    assert_eq!(
        world.world_events.signals,
        engine::world_events::SignalBoardState::default()
    );
    assert!(world.world_events.applied_event_ids.is_empty());
    assert!(world.leagues.npc_rivalries.is_empty());
    assert!(world.leagues.npc_rivalry_daily_guards.is_empty());
    assert!(world.leagues.last_npc_rivalry_tick.is_none());

    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let expected = snapshot_metadata_for(&catalog, &content, &content.config)
        .expect("build expected metadata");
    let drift = world.snapshot_drift(&expected);
    assert!(drift.legacy_missing_metadata);
    assert!(drift.has_drift());
    assert!(!drift.is_clean());
    assert!(drift.describe().contains("legacy"));
    let err = world
        .validate_against_catalog(&catalog)
        .expect_err("stale catalog schema rejected before hydration");
    assert!(err.to_string().contains("catalog_schema_version"), "{err}");

    world
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate legacy snapshot");
    let once = world.clone();
    world
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydration is idempotent");
    assert_eq!(world, once);

    assert_eq!(
        world.catalog.as_ref(),
        &CatalogIndex::from_catalog(&catalog)
    );
    assert_eq!(
        world.market.seeds,
        MarketState::from_catalog(&catalog).seeds
    );
    assert_eq!(world.catalog_version, catalog.catalog_version);
    assert_eq!(world.catalog_schema_version, catalog.schema_version);
    assert!(world.vault.seeded);
    assert!(!world.quiet.counterparties.is_empty());
    assert!(!world.progression.content.quests.is_empty());
    assert!(!world.world_events.content.world_events.is_empty());
    assert!(world.office.initialized);
    assert_eq!(world.rules.predictions, content.config.predictions);
    assert_eq!(world.rules.booms, content.config.booms);
    world.attach_snapshot_metadata(expected.clone());
    assert!(world.snapshot_drift(&expected).is_clean());
    world
        .validate_against_catalog(&catalog)
        .expect("hydrated legacy snapshot matches loaded catalog");
}

#[test]
fn future_version_fixture_is_rejected_with_clear_error() {
    let value = load_fixture("future_v99.json");
    let err = migrate_snapshot(value.clone()).expect_err("future version rejected");
    assert!(matches!(
        err,
        WorldError::Domain(domain::DomainError::UnsupportedSchema {
            found: 99,
            supported: WORLD_SCHEMA_VERSION,
        })
    ));
    assert!(err.to_string().contains("99"));
    let err = World::from_snapshot_value(value).expect_err("future snapshot rejected");
    assert!(matches!(
        err,
        WorldError::Domain(domain::DomainError::UnsupportedSchema { .. })
    ));
}

#[test]
fn malformed_fixtures_are_rejected_with_clear_errors() {
    let missing = load_fixture("malformed_missing_version.json");
    let err = migrate_snapshot(missing).expect_err("missing version rejected");
    assert!(matches!(err, WorldError::Snapshot(_)));
    assert!(err.to_string().contains("schema_version"));

    let truncated = load_fixture("malformed_v1_truncated.json");
    let migrated = migrate_snapshot(truncated).expect("version 1 migrates");
    let err = World::from_snapshot_value(migrated).expect_err("truncated v1 rejected");
    assert!(matches!(err, WorldError::Snapshot(_)));
    assert!(err.to_string().contains("missing field"), "{err}");

    let err = migrate_snapshot(json!({"schema_version": 0})).unwrap_err();
    assert!(err.to_string().contains("schema_version 0"));
}

#[test]
fn invalid_snapshot_invariants_are_rejected() {
    let mut zero_tick = load_fixture("v2_current.json");
    zero_tick["rules"]["tick_ms"] = json!(0);
    let err = World::from_snapshot_value(zero_tick).expect_err("zero tick rejected");
    assert!(err.to_string().contains("tick_ms"), "{err}");

    let mut zero_revision = load_fixture("v2_current.json");
    zero_revision["revision"] = json!(0);
    let err = World::from_snapshot_value(zero_revision).expect_err("revision 0 rejected");
    assert!(err.to_string().contains("revision"), "{err}");

    let mut bad_speed = load_fixture("v2_current.json");
    bad_speed["rules"]["speed_presets"] = json!([1, 1]);
    let err = World::from_snapshot_value(bad_speed).expect_err("bad speed presets rejected");
    assert!(err.to_string().contains("speed_presets"), "{err}");
}

#[test]
fn snapshot_metadata_drift_detection_flags_each_dimension() {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let world = engine::world::initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("world initializes");
    let expected =
        snapshot_metadata_for(&catalog, &content, &content.config).expect("metadata computes");
    assert_eq!(world.snapshot_meta.as_ref(), Some(&expected));
    assert_eq!(world.snapshot_drift(&expected), SnapshotDrift::default());
    assert!(world.snapshot_drift(&expected).is_clean());

    let mut modified = world.clone();
    let metadata = modified.snapshot_meta.as_mut().expect("metadata");
    metadata.catalog_fingerprint = "0000000000000000".to_string();
    metadata.content_fingerprint = "1111111111111111".to_string();
    metadata.config_fingerprint = "2222222222222222".to_string();
    metadata.catalog_version = "0.0.1".to_string();
    metadata.content_version = "0.0.2".to_string();
    let drift = modified.snapshot_drift(&expected);
    assert_eq!(
        drift,
        SnapshotDrift {
            legacy_missing_metadata: false,
            catalog_version_changed: true,
            catalog_fingerprint_changed: true,
            content_version_changed: true,
            content_fingerprint_changed: true,
            config_fingerprint_changed: true,
        }
    );
    assert!(drift.has_drift());
    let description = drift.describe();
    for key in [
        "catalog_version",
        "catalog_fingerprint",
        "content_version",
        "content_fingerprint",
        "config_fingerprint",
    ] {
        assert!(description.contains(key), "missing {key} in {description}");
    }

    let mut legacy = world.clone();
    legacy.snapshot_meta = None;
    let drift = legacy.snapshot_drift(&expected);
    assert!(drift.legacy_missing_metadata);
    assert_eq!(drift.describe(), "metadata missing (legacy snapshot)");

    // Different content data under the same semantic version is still drift.
    let mut expected_changed = expected.clone();
    expected_changed.content_fingerprint = "ffffffffffffffff".to_string();
    let drift = world.snapshot_drift(&expected_changed);
    assert!(drift.content_fingerprint_changed);
    assert!(!drift.content_version_changed);
}

#[test]
fn runtime_data_validation_rejects_catalog_and_config_inconsistencies() {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    validate_runtime_data(&catalog, &content, &content.config).expect("committed data valid");

    let mut bad_base = catalog.clone();
    bad_base.base_items[0].rarity = "rarity_missing".to_string();
    let err = validate_runtime_data(&bad_base, &content, &content.config)
        .expect_err("bad base rarity rejected");
    assert!(err.to_string().contains("unknown rarity"), "{err}");

    let mut bad_sku = catalog.clone();
    bad_sku.skus[0].base_id = "skin-missing".to_string();
    let err = validate_runtime_data(&bad_sku, &content, &content.config)
        .expect_err("bad sku base rejected");
    assert!(err.to_string().contains("unknown base item"), "{err}");

    let mut bad_config = content.config.clone();
    bad_config.clock.tick_ms = 0;
    let err = validate_runtime_data(&catalog, &content, &bad_config)
        .expect_err("invalid config rejected");
    assert!(matches!(
        err,
        WorldError::Domain(domain::DomainError::InvalidConfig(_))
    ));

    let mut mismatched = content.config.clone();
    mismatched.clock.default_speed = 5;
    let err = validate_runtime_data(&catalog, &content, &mismatched)
        .expect_err("config mismatch rejected");
    assert!(matches!(
        err,
        WorldError::Domain(domain::DomainError::InvalidConfig(_))
    ));
}
