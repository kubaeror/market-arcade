//! `SupplyLedger` core invariants, mint hooks, hydration reconciliation and
//! u32 virtual offer slot IDs (Task T41a).

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;

use domain::enums::Difficulty;
use engine::WorldError;
use engine::credit::CreditCollateralRequest;
use engine::exchange::{ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest};
use engine::inventory::supply_ledger::{
    LAZY_HOUSE_BASELINE_VERSION, SUPPLY_LEDGER_VERSION, SkuSupply, SupplyLedger, SupplyLedgerError,
    SupplyOwnerBucket, UniqueInstanceRecord, UniqueInstanceStatus,
};
use engine::inventory::{MoveInventoryRequest, StackMoveRequest};
use engine::vault::virtual_stock::{
    parse_virtual_instance_id, virtual_base_stock_with_profile, virtual_instance_id,
    virtual_offer_pool,
};
use engine::vault::{
    CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, SkuVaultState, SupplyTier,
};
use engine::venues::StackLine;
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

    let expected = virtual_base_stock_with_profile(
        730,
        &rules,
        "lazy_stack_sku",
        true,
        "stickers",
        0,
        0,
        None,
    );
    let issued = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_stack_sku", true, "stickers", 0, 0, None)
        .expect("lazy baseline");
    assert_eq!(issued, expected);
    assert!(issued > 0);
    let supply = ledger.sku_supply("lazy_stack_sku").expect("lazy sku");
    assert_eq!(supply.minted_units, 0, "lazy baseline is plan only");
    assert_eq!(supply.house_units, 0, "lazy baseline is plan only");
    assert_eq!(supply.live_units(), 0, "lazy baseline is not live");
    assert_eq!(supply.lazy_house_issued_units, expected);
    assert_eq!(supply.burned_units, 0);
    let lazy = supply.lazy_issuance.as_ref().expect("lazy record");
    assert_eq!(lazy.seed, 730);
    assert_eq!(lazy.version, LAZY_HOUSE_BASELINE_VERSION);
    assert_eq!(lazy.baseline_units, expected);
    assert_eq!(supply.unique_units, 0);
    assert_eq!(ledger.total_minted_units(), 0);
    assert_eq!(ledger.total_live_units(), 0);

    let before = ledger.clone();
    let issued_again = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_stack_sku", true, "stickers", 0, 0, None)
        .expect("idempotent lazy baseline");
    assert_eq!(issued_again, expected);
    assert_eq!(ledger, before, "lazy baseline plan must be idempotent");

    // A changed effective supply tier refreshes the deterministic baseline plan
    // even for the same seed/version (tier growth must not stay stale).
    let updated_plan = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_stack_sku",
            true,
            "stickers",
            0,
            0,
            Some(SupplyTier::Abundant),
        )
        .expect("changed tier updates baseline plan");
    let expected_updated = SupplyTier::Abundant.effective_base_units(true, "stickers", 0, 0);
    assert_eq!(updated_plan, expected_updated);
    assert_ne!(updated_plan, expected);
    let updated = ledger.sku_supply("lazy_stack_sku").expect("updated sku");
    assert_eq!(updated.lazy_house_issued_units, expected_updated);
    assert_eq!(
        updated
            .lazy_issuance
            .as_ref()
            .expect("updated plan")
            .baseline_units,
        expected_updated
    );
    assert_eq!(updated.minted_units, 0);
    assert_eq!(updated.house_units, 0);
    let after_update = ledger.clone();
    assert_eq!(
        ledger
            .ensure_lazy_house_baseline(
                &rules,
                730,
                "lazy_stack_sku",
                true,
                "stickers",
                0,
                0,
                Some(SupplyTier::Abundant),
            )
            .expect("same tier idempotent"),
        expected_updated
    );
    assert_eq!(ledger, after_update);

    let expected_mapped = SupplyTier::Deep.effective_base_units(true, "stickers", 0, 0);
    let issued_mapped = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_mapped_sku",
            true,
            "stickers",
            0,
            0,
            Some(SupplyTier::Deep),
        )
        .expect("mapped tier lazy baseline");
    assert_eq!(issued_mapped, expected_mapped);
    let mapped = ledger.sku_supply("lazy_mapped_sku").expect("mapped sku");
    assert_eq!(mapped.house_units, 0);
    assert_eq!(mapped.minted_units, 0);
    assert_eq!(mapped.lazy_house_issued_units, expected_mapped);

    let expected_unique = virtual_base_stock_with_profile(
        730,
        &rules,
        "lazy_unique_sku",
        false,
        "rifles",
        0,
        0,
        None,
    );
    let issued_unique = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_unique_sku", false, "rifles", 0, 0, None)
        .expect("unique lazy baseline plan");
    assert_eq!(issued_unique, expected_unique.max(1));
    let unique_plan = ledger.sku_supply("lazy_unique_sku").expect("unique plan");
    assert_eq!(unique_plan.minted_units, 0);
    assert_eq!(unique_plan.house_units, 0);
    assert_eq!(unique_plan.live_units(), 0);
    assert_eq!(unique_plan.unique_units, 0);
    assert_eq!(unique_plan.lazy_house_issued_units, expected_unique.max(1));
    assert!(
        !ledger
            .unique_instances
            .values()
            .any(|record| record.sku == "lazy_unique_sku"),
        "lazy unique plan must not create live registry entries"
    );

    let zero_plan = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_finite_sku",
            true,
            "stickers",
            0,
            0,
            Some(SupplyTier::Finite),
        )
        .expect("zero-unit finite lazy plan");
    assert_eq!(zero_plan, 0, "tier-0 finite baseline stays zero");
    let finite_plan = ledger
        .sku_supply("lazy_finite_sku")
        .expect("finite plan recorded");
    assert_eq!(finite_plan.lazy_house_issued_units, 0);
    assert_eq!(
        finite_plan
            .lazy_issuance
            .as_ref()
            .expect("finite plan metadata")
            .baseline_units,
        0
    );
    assert_eq!(finite_plan.minted_units, 0);
    assert_eq!(finite_plan.house_units, 0);
    assert_eq!(finite_plan.live_units(), 0);

    ledger.validate().expect("lazy ledger valid");
}

#[test]
fn world_lazy_baseline_records_plan_without_minting_and_validates() {
    let (mut world, catalog) = common::market_world(T0);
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
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let stack_before = world
        .supply_ledger
        .sku_supply(&stack_sku)
        .cloned()
        .unwrap_or_default();
    let unique_before = world
        .supply_ledger
        .sku_supply(&unique_sku)
        .cloned()
        .unwrap_or_default();

    let stack_plan = world
        .ensure_lazy_house_supply_baseline(&stack_sku)
        .expect("stack lazy plan");
    let unique_plan = world
        .ensure_lazy_house_supply_baseline(&unique_sku)
        .expect("unique lazy plan");
    assert!(stack_plan > 0 && unique_plan > 0);
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    let stack_after = world
        .supply_ledger
        .sku_supply(&stack_sku)
        .expect("stack entry");
    assert_eq!(stack_after.minted_units, stack_before.minted_units);
    assert_eq!(stack_after.house_units, stack_before.house_units);
    assert_eq!(stack_after.unique_units, stack_before.unique_units);
    assert_eq!(stack_after.lazy_house_issued_units, stack_plan);
    let unique_after = world
        .supply_ledger
        .sku_supply(&unique_sku)
        .expect("unique entry");
    assert_eq!(unique_after.minted_units, unique_before.minted_units);
    assert_eq!(unique_after.house_units, unique_before.house_units);
    assert_eq!(unique_after.unique_units, unique_before.unique_units);
    assert_eq!(unique_after.lazy_house_issued_units, unique_plan);
    world
        .validate_supply_ledger()
        .expect("plan-only lazy baseline keeps world ledger consistent");

    let ledger_before = world.supply_ledger.clone();
    assert_eq!(
        world
            .ensure_lazy_house_supply_baseline(&stack_sku)
            .expect("idempotent stack plan"),
        stack_plan
    );
    assert_eq!(
        world
            .ensure_lazy_house_supply_baseline(&unique_sku)
            .expect("idempotent unique plan"),
        unique_plan
    );
    assert_eq!(world.supply_ledger, ledger_before);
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
    legacy
        .validate_supply_ledger()
        .expect("legacy snapshot ledger rebuilt from inventory");
    let pre_hydrate_record = legacy
        .supply_ledger
        .unique_instance(&instance_id)
        .expect("reconstructed unique registry before hydration");
    assert_eq!(pre_hydrate_record.sku, unique_sku);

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
fn explicit_empty_supply_ledger_with_storage_mismatch_fails_closed() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Empty Ledger Alice", Difficulty::Standard, None, T0)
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
    let mut explicit_empty = world.to_snapshot_value().expect("snapshot");
    explicit_empty["supply_ledger"] = serde_json::json!({});
    let err = World::from_snapshot_value(explicit_empty)
        .expect_err("explicit empty ledger must not silently reconcile non-empty storage");
    assert!(matches!(err, WorldError::Snapshot(_)), "{err:?}");
    assert!(
        err.to_string().contains("supply ledger"),
        "structured mismatch message: {err}"
    );

    // Omitting the key remains the legacy path and still repairs the ledger.
    let mut legacy_missing = world.to_snapshot_value().expect("snapshot");
    legacy_missing
        .as_object_mut()
        .expect("snapshot object")
        .remove("supply_ledger");
    let legacy = World::from_snapshot_value(legacy_missing).expect("legacy missing ledger decodes");
    legacy
        .validate_supply_ledger()
        .expect("legacy omitted ledger still reconciles from inventory");
}

#[test]
fn legacy_unseeded_snapshot_with_inventory_reconciles_after_seeding_mints() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Legacy Unseeded", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let instance_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world.is_sku_retail_sellable(&sku.id)
                && world
                    .catalog
                    .sku(&sku.id)
                    .is_some_and(|meta| !meta.stackable)
        })
        .expect("unique retail sku")
        .id
        .clone();
    let instance_id = world
        .mint_instance(
            &profile,
            &instance_sku,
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
    let object = legacy_value.as_object_mut().expect("snapshot object");
    object.remove("supply_ledger");
    object.remove("snapshot_meta");
    legacy_value["vault"]["seeded"] = serde_json::Value::Bool(false);
    legacy_value["venue_accounts"]["secondary_seeded"] = serde_json::Value::Bool(false);
    let mut legacy = World::from_snapshot_value(legacy_value).expect("legacy decodes");
    legacy
        .validate_supply_ledger()
        .expect("legacy ledger rebuilt from inventory before seeding");
    assert!(!legacy.supply_ledger.is_empty());
    let (_, content) = common::load_catalog_and_content(&common::curated_data_dir());
    legacy
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("legacy unseeded snapshot hydrates");
    assert!(
        !legacy.supply_ledger.is_empty(),
        "seeding/backfill mints populated the ledger before reconciliation"
    );
    legacy
        .validate_supply_ledger()
        .expect("existing inventory reconciled after seeding/backfill mints");
    let record = legacy
        .supply_ledger
        .unique_instance(&instance_id)
        .expect("existing inventory instance registered after reconcile");
    assert_eq!(record.sku, instance_sku);
    assert_eq!(record.owner_bucket, SupplyOwnerBucket::Player);
    assert_eq!(record.status, UniqueInstanceStatus::Live);
}

#[test]
fn persisted_mismatched_ledger_hydration_fails_closed_and_explicit_reconcile_repairs() {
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
    let err = World::from_snapshot_value(value)
        .expect_err("persisted mismatched ledger fails closed at decode");
    assert!(matches!(err, WorldError::Snapshot(_)), "{err:?}");
    assert!(
        err.to_string().contains("supply ledger"),
        "structured mismatch message: {err}"
    );
    assert_eq!(world.supply_ledger, persisted_ledger);
    let report = world
        .reconcile_supply_ledger_from_world()
        .expect("explicit reconcile repairs mismatch");
    assert!(report.changed);
    assert!(report.burned_delta_units >= 5);
    world
        .validate_supply_ledger()
        .expect("explicit reconciliation matches storage");
    let repaired = world.to_snapshot_value().expect("repaired snapshot");
    let loaded = World::from_snapshot_value(repaired).expect("repaired snapshot decodes");
    loaded
        .validate_supply_ledger()
        .expect("repaired snapshot matches storage");
}

#[test]
fn stack_burn_and_transfer_cannot_abandon_live_unique_records() {
    let mut ledger = SupplyLedger::default();
    ledger
        .record_mint(
            "mixed",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_mix"),
            "seed",
        )
        .expect("mint unique");
    ledger
        .record_mint("mixed", 1, SupplyOwnerBucket::Player, None, "seed")
        .expect("mint stack");
    let before = ledger.clone();
    let err = ledger
        .record_burn("mixed", 2, SupplyOwnerBucket::Player, None, "sink")
        .expect_err("stack burn cannot consume unique unit");
    assert!(
        matches!(err, SupplyLedgerError::UniqueSubsetExceeded { .. }),
        "{err:?}"
    );
    assert_eq!(ledger, before, "failed burn is atomic");

    let err = ledger
        .record_transfer(
            "mixed",
            2,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect_err("stack transfer cannot leave unique record behind");
    assert!(
        matches!(err, SupplyLedgerError::UniqueSubsetExceeded { .. }),
        "{err:?}"
    );
    assert_eq!(ledger, before, "failed transfer is atomic");

    ledger
        .record_burn("mixed", 1, SupplyOwnerBucket::Player, None, "sink")
        .expect("burn stack unit while unique remains");
    let supply = ledger.sku_supply("mixed").expect("mixed supply");
    assert_eq!(supply.player_units, 1);
    assert_eq!(supply.unique_units, 1);
    assert_eq!(supply.burned_units, 1);
    ledger.validate().expect("valid mixed ledger");
    let err = ledger
        .record_burn("mixed", 1, SupplyOwnerBucket::Player, None, "sink")
        .expect_err("remaining unique unit cannot be burned as stack");
    assert!(
        matches!(err, SupplyLedgerError::UniqueSubsetExceeded { .. }),
        "{err:?}"
    );
    ledger.validate().expect("ledger still valid");

    let mut transfer_ledger = SupplyLedger::default();
    transfer_ledger
        .record_mint(
            "mixed2",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_m2"),
            "seed",
        )
        .expect("mint unique");
    transfer_ledger
        .record_mint("mixed2", 1, SupplyOwnerBucket::Player, None, "seed")
        .expect("mint stack");
    transfer_ledger
        .record_transfer(
            "mixed2",
            1,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect("transfer stack only when unique remains in source bucket");
    let supply = transfer_ledger.sku_supply("mixed2").expect("mixed2");
    assert_eq!(supply.player_units, 1);
    assert_eq!(supply.agent_units, 1);
    assert_eq!(supply.unique_units, 1);
    assert_eq!(
        transfer_ledger
            .unique_instance("inst_m2")
            .expect("unique record")
            .owner_bucket,
        SupplyOwnerBucket::Player
    );
    transfer_ledger.validate().expect("valid transfer ledger");
}

#[test]
fn validate_rejects_unique_registry_records_without_sku_counters() {
    let mut orphan = SupplyLedger::default();
    orphan.unique_instances.insert(
        "inst_orphan".to_string(),
        UniqueInstanceRecord {
            sku: "orphan_sku".to_string(),
            owner_bucket: SupplyOwnerBucket::Player,
            status: UniqueInstanceStatus::Live,
        },
    );
    let err = orphan
        .validate()
        .expect_err("live unique record with absent SKU entry rejected");
    assert!(
        matches!(err, SupplyLedgerError::UniqueRegistryMismatch { .. }),
        "{err:?}"
    );

    let mut mismatch = SupplyLedger::default();
    mismatch.skus.insert(
        "sku_x".to_string(),
        SkuSupply {
            minted_units: 1,
            player_units: 1,
            unique_units: 0,
            ..SkuSupply::default()
        },
    );
    mismatch.unique_instances.insert(
        "inst_x".to_string(),
        UniqueInstanceRecord {
            sku: "sku_x".to_string(),
            owner_bucket: SupplyOwnerBucket::Player,
            status: UniqueInstanceStatus::Live,
        },
    );
    let err = mismatch
        .validate()
        .expect_err("live registry count must match unique_units");
    assert!(
        matches!(err, SupplyLedgerError::UniqueRegistryMismatch { .. }),
        "{err:?}"
    );
}

#[test]
fn partial_locker_move_does_not_mint_supply() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Locker Ledger", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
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
    let stack_id = world
        .mint_stack(&profile, &stack_sku, 7, 700, "test", None, None)
        .expect("mint stack");
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let sku_minted_before = world
        .supply_ledger
        .sku_supply(&stack_sku)
        .expect("sku ledger")
        .minted_units;
    let result = world
        .move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackMoveRequest {
                    stack_id,
                    qty: Some(3),
                }],
                locker_id: Some("locker_3".to_string()),
            },
        )
        .expect("partial locker move");
    assert_eq!(result.moved_stack_units, 3);
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    assert_eq!(
        world
            .supply_ledger
            .sku_supply(&stack_sku)
            .expect("sku ledger")
            .minted_units,
        sku_minted_before
    );
    world
        .validate_supply_ledger()
        .expect("partial locker move preserves ledger consistency");
}

#[test]
fn collateral_pledge_and_release_do_not_mint_supply() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Collateral Ledger", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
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
        .mint_stack(&profile, &stack_sku, 5, 500, "test", None, None)
        .expect("mint stack");
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let add_request = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 3,
        }],
    };
    world
        .add_credit_collateral(&profile, &add_request, T0)
        .expect("pledge collateral");
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    world
        .validate_supply_ledger()
        .expect("collateral pledge preserves ledger consistency");

    let remove_request = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 2,
        }],
    };
    world
        .remove_credit_collateral(&profile, &remove_request, T0)
        .expect("release partial collateral");
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    world
        .validate_supply_ledger()
        .expect("collateral release preserves ledger consistency");
}

#[test]
fn vault_and_shop_stack_purchases_transfer_without_inflating_mint() {
    let (mut world, _catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Vault Stack Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let stack_sku = "sticker-34_stack";
    assert!(world.is_sku_retail_sellable(stack_sku));
    assert!(world.vault_concrete_house_qty(stack_sku) > 0);
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let house_before = world.vault_concrete_house_qty(stack_sku);
    let quote = engine::vault::sku_quote(&world, stack_sku, Some(&profile)).expect("stack quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.to_string()),
            qty: Some(2),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let result = world
        .execute_checkout(&profile, &request, T0)
        .expect("vault stack checkout");
    assert_eq!(result.purchased_stacks.len(), 1);
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    assert!(world.vault_concrete_house_qty(stack_sku) < house_before);
    world
        .validate_supply_ledger()
        .expect("vault stack sale preserves ledger consistency");

    let (mut shop_world, _) = common::market_world(T0);
    let shop_profile = shop_world
        .create_profile("Shop Stack Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    if let Some(profile) = shop_world.profile_mut(&shop_profile) {
        profile.balances.vault_cents = 1_000_000;
    }
    let give_sku = "sticker-34_stack";
    let receive_sku = "sticker-103_stack";
    let receive_price = shop_world
        .catalog
        .sku(receive_sku)
        .expect("receive sku")
        .seed_price_cents
        .max(1);
    shop_world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            receive_sku,
            5,
            receive_price.saturating_mul(5),
            "vault_initial",
            None,
            None,
        )
        .expect("house receive stack");
    shop_world.vault_adjust_stock(receive_sku, 5);
    shop_world
        .mint_stack(&shop_profile, give_sku, 5, 500, "test", None, None)
        .expect("profile give stack");
    let minted_before = shop_world.supply_ledger.total_minted_units();
    let live_before = shop_world.supply_ledger.total_live_units();
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: give_sku.to_string(),
            qty: 4,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(receive_sku.to_string()),
            qty: Some(2),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = shop_world
        .preview_shop_trade(&shop_profile, &request)
        .expect("shop preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    shop_world
        .execute_shop_trade(&shop_profile, &request, T0)
        .expect("shop stack trade");
    assert_eq!(shop_world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(shop_world.supply_ledger.total_live_units(), live_before);
    shop_world
        .validate_supply_ledger()
        .expect("shop stack trade preserves ledger consistency");
}

#[test]
fn virtual_offer_pool_generates_slots_above_255() {
    let (mut world, catalog) = common::market_world(T0);
    world.rules.vault.intake.initial.unique_skin_stock_range = vec![301, 301];
    let unique_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            let Some(meta) = world.catalog.sku(&sku.id) else {
                return false;
            };
            !meta.stackable
                && world.is_sku_retail_sellable(&sku.id)
                && meta.min_float_micro.is_some()
                && meta.max_float_micro.is_some()
                && world.catalog.sku_rarity_tier(meta) <= 4
        })
        .expect("unique float sku")
        .id
        .clone();
    // Keep the unique outside the price-cap bands (< $1) so the 301-unit
    // fallback range can materialize slots above 255.
    world
        .market
        .seeds
        .get_mut(&unique_sku)
        .expect("unique seed")
        .seed_price_cents = 50;
    let offers = virtual_offer_pool(&world, &unique_sku);
    assert_eq!(offers.len(), 301);
    let ids: BTreeSet<&str> = offers.iter().map(|offer| offer.id.as_str()).collect();
    assert_eq!(ids.len(), 301);
    let mut slots: Vec<u32> = offers
        .iter()
        .map(|offer| parse_virtual_instance_id(&offer.id).expect("slot").1)
        .collect();
    slots.sort_unstable();
    assert_eq!(slots, (0..=300).collect::<Vec<u32>>());
    assert_eq!(offers[256].id, virtual_instance_id(&unique_sku, 256));
    assert_eq!(offers[300].id, virtual_instance_id(&unique_sku, 300));
}

#[test]
fn sold_slots_set_is_sorted_u32_above_255() {
    let state = SkuVaultState {
        virtual_sold_slots: vec![300, 0, 256, 2],
        ..SkuVaultState::default()
    };
    let (mut world, _) = common::market_world(T0);
    world.vault.skus.insert("sku".to_string(), state);
    let slots = world.vault_virtual_sold_slots("sku");
    assert_eq!(
        slots.into_iter().collect::<Vec<u32>>(),
        vec![0, 2, 256, 300]
    );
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
fn snapshot_ledger_bytes_overhead_is_bounded() {
    let (world, _) = common::market_world(T0);
    let with_ledger = serde_json::to_vec(&world.to_snapshot_value().expect("snapshot"))
        .expect("encode")
        .len();
    let mut stripped = world.clone();
    stripped.supply_ledger = SupplyLedger::default().into();
    let without_ledger = serde_json::to_vec(&stripped.to_snapshot_value().expect("snapshot"))
        .expect("encode")
        .len();
    assert!(with_ledger > without_ledger);
    let base_overhead = with_ledger - without_ledger;
    assert!(
        base_overhead < 4_000_000,
        "fresh seeded ledger overhead {base_overhead} bytes"
    );

    let mut scaled = stripped;
    for index in 0..1_000u64 {
        let sku = format!("measure-stack-{index:04}");
        scaled
            .supply_ledger
            .record_mint(&sku, index + 1, SupplyOwnerBucket::Player, None, "measure")
            .expect("measure stack");
    }
    for index in 0..100 {
        let id = format!("inst_measure_{index:04}");
        scaled
            .supply_ledger
            .record_mint(
                "measure-unique",
                1,
                SupplyOwnerBucket::Player,
                Some(&id),
                "measure",
            )
            .expect("measure unique");
    }
    let scaled_with = serde_json::to_vec(&scaled.to_snapshot_value().expect("snapshot"))
        .expect("encode")
        .len();
    let scaled_overhead = scaled_with - without_ledger;
    assert!(
        scaled_overhead > 0,
        "scaled ledger overhead {scaled_overhead} should be positive"
    );
    assert!(
        scaled_overhead < 1_000_000,
        "1000 SKU + 100 unique ledger entries overhead {scaled_overhead} bytes"
    );
    assert!(
        scaled_overhead < base_overhead,
        "unexpected lexicographic sizing: scaled {scaled_overhead} >= base {base_overhead}"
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
