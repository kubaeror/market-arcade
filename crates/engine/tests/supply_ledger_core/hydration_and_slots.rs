//! World mint hooks, snapshot hydration/reconciliation and virtual slots.

use std::collections::BTreeSet;

use domain::enums::Difficulty;
use engine::WorldError;
use engine::inventory::supply_ledger::{SupplyLedger, SupplyOwnerBucket, UniqueInstanceStatus};
use engine::vault::SkuVaultState;
use engine::vault::virtual_stock::{
    parse_virtual_instance_id, virtual_instance_id, virtual_offer_pool,
};
use engine::world::World;

use crate::common;

use super::support::T0;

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
