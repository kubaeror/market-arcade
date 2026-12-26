//! `SupplyLedger` core invariants, mint hooks, hydration reconciliation and
//! u32 virtual offer slot IDs (Task T41a).

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::Difficulty;
use engine::inventory::supply_ledger::{
    LAZY_HOUSE_BASELINE_VERSION, SUPPLY_LEDGER_VERSION, SupplyLedger, SupplyLedgerError,
    SupplyOwnerBucket, UniqueInstanceStatus,
};
use engine::vault::virtual_stock::{
    parse_virtual_instance_id, virtual_base_stock_with_tier_for_category, virtual_instance_id,
};
use engine::vault::{SkuVaultState, SupplyTier};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

#[test]
fn mint_transfer_burn_conserves_partition_and_totals() {
    let mut ledger = SupplyLedger::default();
    assert!(ledger.is_empty());
    assert_eq!(ledger.version, SUPPLY_LEDGER_VERSION);
    assert!(ledger.validate_partition().is_ok());

    ledger
        .record_mint("sku_a", 5, SupplyOwnerBucket::Player, None, "seed")
        .expect("mint player units");
    ledger
        .record_mint("sku_a", 2, SupplyOwnerBucket::Venue, None, "seed")
        .expect("mint venue units");
    let supply = ledger.sku_supply("sku_a").expect("sku supply");
    assert_eq!(supply.minted_units, 7);
    assert_eq!(supply.burned_units, 0);
    assert_eq!(supply.live_units(), 7);
    assert_eq!(supply.player_units, 5);
    assert_eq!(supply.venue_units, 2);
    assert_eq!(supply.unique_units, 0);

    ledger
        .record_transfer(
            "sku_a",
            3,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect("transfer stack units");
    let supply = ledger.sku_supply("sku_a").expect("sku supply");
    assert_eq!(supply.player_units, 2);
    assert_eq!(supply.agent_units, 3);
    assert_eq!(supply.venue_units, 2);
    assert_eq!(supply.live_units(), 7);
    assert_eq!(supply.minted_units, 7);
    assert_eq!(supply.burned_units, 0);

    ledger
        .record_mint("sku_u", 1, SupplyOwnerBucket::House, Some("inst_1"), "seed")
        .expect("mint unique");
    let unique = ledger.unique_instance("inst_1").expect("unique registered");
    assert_eq!(unique.sku, "sku_u");
    assert_eq!(unique.owner_bucket, SupplyOwnerBucket::House);
    assert_eq!(unique.status, UniqueInstanceStatus::Live);
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").unique_units,
        1
    );

    ledger
        .record_transfer(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            SupplyOwnerBucket::Player,
            Some("inst_1"),
        )
        .expect("transfer unique");
    let unique = ledger
        .unique_instance("inst_1")
        .expect("unique still registered");
    assert_eq!(unique.owner_bucket, SupplyOwnerBucket::Player);
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").house_units,
        0
    );
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").player_units,
        1
    );
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").unique_units,
        1
    );

    ledger
        .record_burn("sku_a", 1, SupplyOwnerBucket::Venue, None, "destroy")
        .expect("burn stack unit");
    let supply = ledger.sku_supply("sku_a").expect("sku supply");
    assert_eq!(supply.minted_units, 7);
    assert_eq!(supply.burned_units, 1);
    assert_eq!(supply.live_units(), 6);
    assert_eq!(supply.player_units, 2);
    assert_eq!(supply.agent_units, 3);
    assert_eq!(supply.venue_units, 1);

    ledger
        .record_burn(
            "sku_u",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_1"),
            "destroy",
        )
        .expect("burn unique");
    let unique = ledger.unique_instance("inst_1").expect("burned tombstone");
    assert_eq!(unique.status, UniqueInstanceStatus::Burned);
    let supply = ledger.sku_supply("sku_u").expect("unique sku");
    assert_eq!(supply.minted_units, 1);
    assert_eq!(supply.burned_units, 1);
    assert_eq!(supply.live_units(), 0);
    assert_eq!(supply.player_units, 0);
    assert_eq!(supply.unique_units, 0);

    assert_eq!(ledger.total_minted_units(), 8);
    assert_eq!(ledger.total_burned_units(), 2);
    assert_eq!(ledger.total_live_units(), 6);
    ledger.validate().expect("ledger valid");
    ledger.validate_partition().expect("partition valid");
}

#[test]
fn invalid_mutations_are_rejected_atomically() {
    let mut ledger = SupplyLedger::default();
    ledger
        .record_mint("sku_a", 3, SupplyOwnerBucket::Player, None, "seed")
        .expect("seed mint");
    ledger
        .record_mint(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            Some("inst_dup"),
            "seed",
        )
        .expect("seed unique");

    let before = ledger.clone();
    let err = ledger
        .record_burn("sku_a", 4, SupplyOwnerBucket::Player, None, "destroy")
        .expect_err("burn above live rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::InsufficientBucketUnits { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_burn("sku_a", 1, SupplyOwnerBucket::Agent, None, "destroy")
        .expect_err("burn from empty bucket rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::InsufficientBucketUnits { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_transfer(
            "sku_a",
            4,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect_err("transfer above live rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::InsufficientBucketUnits { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_burn(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            Some("inst_unknown"),
            "destroy",
        )
        .expect_err("unknown unique rejected");
    assert!(matches!(err, SupplyLedgerError::UniqueNotFound { .. }));
    assert_eq!(ledger, before);

    let err = ledger
        .record_transfer(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            SupplyOwnerBucket::Player,
            Some("inst_unknown"),
        )
        .expect_err("transfer unknown unique rejected");
    assert!(matches!(err, SupplyLedgerError::UniqueNotFound { .. }));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            Some("inst_dup"),
            "seed",
        )
        .expect_err("duplicate unique rejected");
    assert!(matches!(err, SupplyLedgerError::DuplicateUniqueId { .. }));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint(
            "sku_u",
            2,
            SupplyOwnerBucket::House,
            Some("inst_two"),
            "seed",
        )
        .expect_err("unique qty must be one");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueQuantityMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint_with_stackable(
            "stack_sku",
            2,
            SupplyOwnerBucket::Player,
            None,
            "seed",
            Some(false),
        )
        .expect_err("unique sku requires unique id");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueStackableMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint_with_stackable(
            "stack_sku",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_on_stack"),
            "seed",
            Some(true),
        )
        .expect_err("stackable sku forbids unique id");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueStackableMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_burn(
            "sku_u",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_dup"),
            "destroy",
        )
        .expect_err("unique burn owner mismatch rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueOwnershipMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_transfer(
            "sku_u",
            1,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            Some("inst_dup"),
        )
        .expect_err("unique transfer owner mismatch rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueOwnershipMismatch { .. }
    ));
    assert_eq!(ledger, before);

    ledger
        .validate()
        .expect("still valid after rejected mutations");

    // Direct corruption is detected by validation.
    let mut corrupt = ledger.clone();
    corrupt
        .skus
        .get_mut("sku_a")
        .expect("sku entry")
        .player_units += 1;
    assert!(matches!(
        corrupt.validate_partition(),
        Err(SupplyLedgerError::PartitionMismatch { .. })
    ));

    let mut underflow = SupplyLedger::default();
    underflow.skus.insert(
        "bad".to_string(),
        engine::inventory::supply_ledger::SkuSupply {
            minted_units: 1,
            burned_units: 2,
            ..engine::inventory::supply_ledger::SkuSupply::default()
        },
    );
    assert!(matches!(
        underflow.validate_partition(),
        Err(SupplyLedgerError::Underflow { .. })
    ));

    let mut bad_registry = ledger;
    bad_registry
        .unique_instances
        .get_mut("inst_dup")
        .expect("unique record")
        .owner_bucket = SupplyOwnerBucket::Player;
    // Owner bucket may move only with counts; registry live unique count per
    // bucket must remain a subset of that bucket's live units.
    assert!(bad_registry.validate().is_err());
}

#[test]
fn lazy_house_baseline_is_deterministic_idempotent_and_recorded() {
    let (world, _) = common::market_world(T0);
    let rules = world.rules.vault.clone();
    let mut ledger = SupplyLedger::default();

    let expected = virtual_base_stock_with_tier_for_category(
        730,
        &rules,
        "lazy_stack_sku",
        true,
        "stickers",
        None,
    );
    let issued = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_stack_sku", true, "stickers", None)
        .expect("lazy baseline");
    assert_eq!(issued, expected);
    assert!(issued > 0);
    let supply = ledger.sku_supply("lazy_stack_sku").expect("lazy sku");
    assert_eq!(supply.minted_units, expected);
    assert_eq!(supply.house_units, expected);
    assert_eq!(supply.lazy_house_issued_units, expected);
    assert_eq!(supply.burned_units, 0);
    let lazy = supply.lazy_issuance.as_ref().expect("lazy record");
    assert_eq!(lazy.seed, 730);
    assert_eq!(lazy.version, LAZY_HOUSE_BASELINE_VERSION);
    assert_eq!(lazy.baseline_units, expected);
    assert_eq!(supply.unique_units, 0);

    let before = ledger.clone();
    let issued_again = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_stack_sku", true, "stickers", None)
        .expect("idempotent lazy baseline");
    assert_eq!(issued_again, expected);
    assert_eq!(ledger, before, "lazy issuance must not mint twice");

    // Same seed/version is idempotent even if the formula inputs change.
    let issued_changed_formula = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_stack_sku",
            true,
            "stickers",
            Some(SupplyTier::Abundant),
        )
        .expect("same key stays recorded");
    assert_eq!(issued_changed_formula, expected);
    assert_eq!(ledger, before);

    let expected_mapped = SupplyTier::Deep.base_units_for_category(true, "stickers");
    let issued_mapped = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_mapped_sku",
            true,
            "stickers",
            Some(SupplyTier::Deep),
        )
        .expect("mapped tier lazy baseline");
    assert_eq!(issued_mapped, expected_mapped);
    assert_eq!(
        ledger
            .sku_supply("lazy_mapped_sku")
            .expect("mapped sku")
            .house_units,
        expected_mapped
    );

    ledger.validate().expect("lazy ledger valid");
}

#[test]
fn world_mint_hooks_record_atomically_and_snapshot_roundtrip() {
    let (mut world, catalog) = common::market_world(T0);
    world.validate_supply_ledger().expect("initial world valid");
    let profile = world
        .create_profile("Ledger Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    let stack_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| meta.stackable)
        })
        .expect("stackable sku")
        .id
        .clone();
    let unique_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| !meta.stackable)
        })
        .expect("unique sku")
        .id
        .clone();

    let ledger_before = world.supply_ledger.clone();
    let stack_before = ledger_before
        .sku_supply(&stack_sku)
        .map_or(0, |supply| supply.minted_units);
    world
        .mint_stack(&profile.id, &stack_sku, 4, 400, "test", None, None)
        .expect("mint stack");
    let stack_supply = world
        .supply_ledger
        .sku_supply(&stack_sku)
        .expect("stack ledger entry");
    assert_eq!(stack_supply.minted_units, stack_before + 4);
    assert!(stack_supply.player_units >= 4);
    assert_eq!(stack_supply.unique_units, 0);

    let instance_id = world
        .mint_instance(
            &profile.id,
            &unique_sku,
            123_456,
            None,
            None,
            500,
            "test",
            None,
            None,
        )
        .expect("mint instance");
    let unique_supply = world
        .supply_ledger
        .sku_supply(&unique_sku)
        .expect("unique ledger entry");
    assert!(unique_supply.unique_units >= 1);
    let record = world
        .supply_ledger
        .unique_instance(&instance_id)
        .expect("unique registry record");
    assert_eq!(record.sku, unique_sku);
    assert_eq!(record.owner_bucket, SupplyOwnerBucket::Player);
    assert_eq!(record.status, UniqueInstanceStatus::Live);
    world.validate_supply_ledger().expect("hooked world valid");

    let pre_failed_mint_stacks = world.inventory.stacks.clone();
    let serial_before = world.inventory.next_instance_serial;
    let err = world
        .mint_stack(&profile.id, &unique_sku, 1, 100, "test", None, None)
        .expect_err("stack mint on unique SKU rejected by catalog hint");
    assert!(err.to_string().contains("supply ledger"), "{err}");
    assert_eq!(world.inventory.stacks, pre_failed_mint_stacks);

    let instances_before = world.inventory.instances.clone();
    let err = world
        .mint_instance(
            &profile.id,
            &stack_sku,
            0,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect_err("unique mint on stackable SKU rejected by catalog hint");
    assert!(err.to_string().contains("supply ledger"), "{err}");
    assert_eq!(world.inventory.instances, instances_before);
    assert_eq!(world.inventory.next_instance_serial, serial_before);

    let value = world.to_snapshot_value().expect("serialize world");
    assert!(value.get("supply_ledger").is_some());
    let mut invalid_ledger_snapshot = value.clone();
    invalid_ledger_snapshot["supply_ledger"]["version"] = serde_json::Value::from(0);
    assert!(
        World::from_snapshot_value(invalid_ledger_snapshot).is_err(),
        "internally invalid ledger snapshot rejected"
    );
    let decoded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    assert_eq!(decoded.supply_ledger, world.supply_ledger);
    assert_eq!(
        decoded.to_snapshot_value().expect("reserialize"),
        value,
        "ledger snapshot roundtrip deterministic"
    );

    // A persisted ledger whose counters drifted from storage is reported by
    // validation and repaired deterministically by reconciliation.
    let mut drifted = world.clone();
    drifted
        .supply_ledger
        .record_mint(&stack_sku, 7, SupplyOwnerBucket::Player, None, "phantom")
        .expect("inject drift");
    assert!(drifted.validate_supply_ledger().is_err());
    let report = drifted
        .reconcile_supply_ledger_from_world()
        .expect("reconcile drift");
    assert!(report.changed);
    assert!(report.burned_delta_units >= 7);
    drifted
        .validate_supply_ledger()
        .expect("reconciled ledger valid");
    assert_eq!(
        drifted
            .supply_ledger
            .sku_supply(&stack_sku)
            .expect("stack supply")
            .player_units,
        world
            .supply_ledger
            .sku_supply(&stack_sku)
            .expect("stack supply")
            .player_units
    );
    let second = drifted
        .reconcile_supply_ledger_from_world()
        .expect("idempotent reconcile");
    assert!(!second.changed);
}

#[test]
fn legacy_snapshot_without_ledger_hydrates_and_rebuilds_from_inventory() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Legacy Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    let unique_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| !meta.stackable)
        })
        .expect("unique sku")
        .id
        .clone();
    let instance_id = world
        .mint_instance(
            &profile.id,
            &unique_sku,
            0,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("mint instance");

    let mut legacy_value = world.to_snapshot_value().expect("snapshot");
    legacy_value
        .as_object_mut()
        .expect("snapshot object")
        .remove("supply_ledger");
    let mut legacy = World::from_snapshot_value(legacy_value).expect("legacy snapshot decodes");
    assert!(legacy.supply_ledger.is_empty());
    assert!(legacy.validate_supply_ledger().is_err());

    let (catalog_data, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let _ = catalog_data;
    legacy
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("legacy hydrates without panic");
    legacy
        .validate_supply_ledger()
        .expect("hydrated legacy ledger rebuilt from inventory");
    let record = legacy
        .supply_ledger
        .unique_instance(&instance_id)
        .expect("reconstructed unique registry");
    assert_eq!(record.sku, unique_sku);
    assert_eq!(record.owner_bucket, SupplyOwnerBucket::Player);
    assert_eq!(record.status, UniqueInstanceStatus::Live);
    let before = legacy.supply_ledger.clone();
    legacy
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("second hydration");
    assert_eq!(legacy.supply_ledger, before, "hydration is idempotent");
}

#[test]
fn persisted_mismatched_ledger_hydrates_preserved_and_explicitly_reconciles() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Mismatch Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    let stack_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| meta.stackable)
        })
        .expect("stackable sku")
        .id
        .clone();
    world
        .mint_stack(&profile.id, &stack_sku, 2, 200, "test", None, None)
        .expect("mint stack");
    world
        .supply_ledger
        .record_mint(&stack_sku, 5, SupplyOwnerBucket::Player, None, "phantom")
        .expect("inject storage mismatch");
    assert!(world.validate_supply_ledger().is_err());
    let persisted_ledger = world.supply_ledger.clone();
    let value = world.to_snapshot_value().expect("snapshot");
    let mut loaded = World::from_snapshot_value(value).expect("decode snapshot");
    let (_, content) = common::load_catalog_and_content(&common::curated_data_dir());
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate persisted mismatched ledger");
    assert_eq!(
        loaded.supply_ledger, persisted_ledger,
        "hydration preserves non-empty persisted ledger verbatim"
    );
    assert!(
        loaded.validate_supply_ledger().is_err(),
        "persisted mismatch remains reportable"
    );
    let report = loaded
        .reconcile_supply_ledger_from_world()
        .expect("explicit reconcile repairs mismatch");
    assert!(report.changed);
    assert!(report.burned_delta_units >= 5);
    loaded
        .validate_supply_ledger()
        .expect("explicit reconciliation matches storage");
}

#[test]
fn owner_classification_covers_profiles_agents_house_and_venue() {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("Bucket Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    assert_eq!(
        world.supply_owner_bucket(&profile.id),
        SupplyOwnerBucket::Player
    );
    assert_eq!(
        world.supply_owner_bucket(engine::vault::HOUSE_RETAIL_ACTOR),
        SupplyOwnerBucket::House
    );
    assert_eq!(
        world.supply_owner_bucket("bot_alpha"),
        SupplyOwnerBucket::Agent
    );
    assert_eq!(
        world.supply_owner_bucket("venue_contact"),
        SupplyOwnerBucket::Venue
    );
}

#[test]
fn virtual_slot_ids_use_u32_above_255() {
    let id256 = virtual_instance_id("AK-47 | Redline", 256);
    assert_eq!(id256, "vinst_256_AK-47 | Redline");
    assert_eq!(
        parse_virtual_instance_id(&id256),
        Some(("AK-47 | Redline", 256))
    );
    let id300 = virtual_instance_id("skin_with_underscore", 300);
    assert_eq!(id300, "vinst_300_skin_with_underscore");
    assert_eq!(
        parse_virtual_instance_id(&id300),
        Some(("skin_with_underscore", 300))
    );
    let id_max = virtual_instance_id("sku", u32::MAX);
    assert_eq!(parse_virtual_instance_id(&id_max), Some(("sku", u32::MAX)));

    assert_eq!(parse_virtual_instance_id("vinst_"), None);
    assert_eq!(parse_virtual_instance_id("vinst_256"), None);
    assert_eq!(parse_virtual_instance_id("vinst__sku"), None);
    assert_eq!(parse_virtual_instance_id("vinst_abc_sku"), None);
    assert_eq!(parse_virtual_instance_id("vinst_-1_sku"), None);
    assert_eq!(parse_virtual_instance_id("vinst_256_"), None);
    assert_eq!(parse_virtual_instance_id("vinst_4294967296_sku"), None);
    assert_eq!(parse_virtual_instance_id("other_256_sku"), None);

    let state: SkuVaultState = serde_json::from_str(r#"{"virtual_sold_slots":[0,255,256,300]}"#)
        .expect("u32 sold slots deserialize");
    assert_eq!(state.virtual_sold_slots, vec![0, 255, 256, 300]);
    let encoded = serde_json::to_value(&state).expect("serialize sold slots");
    assert_eq!(
        encoded["virtual_sold_slots"],
        serde_json::json!([0, 255, 256, 300])
    );
    let mut sorted = state.virtual_sold_slots.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, vec![0, 255, 256, 300]);
}
