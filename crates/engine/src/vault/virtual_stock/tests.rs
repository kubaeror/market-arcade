use std::collections::BTreeSet;

use domain::enums::{LockKind, LockScope};

use super::{insert_sold_slot, parse_virtual_instance_id, virtual_instance_id};
use crate::inventory::{ItemInstance, ItemStack};
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

fn parity_world() -> World {
    let (mut catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let template = catalog
        .skus
        .iter()
        .find(|sku| sku.stackable)
        .cloned()
        .expect("stackable template");
    let mut fill = 0usize;
    while catalog.skus.len() < super::VIRTUAL_STOCK_SKU_THRESHOLD + 7 {
        let mut sku = template.clone();
        sku.id = format!("{}_vault_parity_fill_{fill}", sku.id);
        catalog.skus.push(sku);
        fill += 1;
    }
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

fn parity_instance(id: &str, sku: &str, owner: &str, source: &str) -> ItemInstance {
    ItemInstance {
        id: id.to_string(),
        sku: sku.to_string(),
        owner_id: owner.to_string(),
        float_micro: 0,
        wear: None,
        edition: None,
        pattern_seed: None,
        acquired_at_ms: T0,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        cost_basis_cents: 0,
        source: source.to_string(),
        origin_source: source.to_string(),
        escrow_order_id: None,
        collateral_id: None,
        pattern_label: None,
        pattern_tier: None,
        stickers: Vec::new(),
        locker_id: None,
        provenance: crate::items::provenance::InstanceProvenance::default(),
        promo_purchase: false,
    }
}

fn parity_stack(id: &str, sku: &str, owner: &str, qty: u64, source: &str) -> ItemStack {
    ItemStack {
        id: id.to_string(),
        owner_id: owner.to_string(),
        sku: sku.to_string(),
        qty,
        cost_basis_total_cents: 0,
        acquired_at_ms: T0,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        source: source.to_string(),
        origin_source: source.to_string(),
        locker_id: None,
        collateral_id: None,
        promo_purchase: false,
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn vault_house_queries_match_indexed_and_full_scan_paths() {
    let mut world = parity_world();
    assert!(world.vault_virtual_stock_enabled());
    let unique_sku = "vault_parity_unique_sku".to_string();
    let stack_sku = "vault_parity_stack_sku".to_string();
    let other_sku = "vault_parity_other_sku".to_string();
    let now = world.world_time_ms;

    let concrete = parity_instance(
        "inst_parity_001",
        &unique_sku,
        HOUSE_RETAIL_ACTOR,
        "vault_buyback",
    );
    let mut locked = parity_instance(
        "inst_parity_002",
        &unique_sku,
        HOUSE_RETAIL_ACTOR,
        "vault_buyback",
    );
    locked.unlock_at_ms = Some(now + 1_000);
    locked.lock_kind = Some(LockKind::Purchase);
    locked.lock_scope = LockScope::Both;
    let mut escrowed = parity_instance(
        "inst_parity_003",
        &unique_sku,
        HOUSE_RETAIL_ACTOR,
        "vault_buyback",
    );
    escrowed.escrow_order_id = Some("order-1".to_string());
    let mut market_locked = parity_instance(
        "inst_parity_004",
        &unique_sku,
        HOUSE_RETAIL_ACTOR,
        "vault_buyback",
    );
    market_locked.unlock_at_ms = Some(now + 1_000);
    market_locked.lock_kind = Some(LockKind::Purchase);
    market_locked.lock_scope = LockScope::Market;
    let lazy_instance = parity_instance(
        &virtual_instance_id(&unique_sku, 0),
        &unique_sku,
        HOUSE_RETAIL_ACTOR,
        "vault_initial",
    );
    let other_owner = parity_instance("inst_parity_006", &unique_sku, "p_other", "vault_buyback");
    let other_item = parity_instance(
        "inst_parity_007",
        &other_sku,
        HOUSE_RETAIL_ACTOR,
        "vault_buyback",
    );
    for instance in [
        concrete,
        locked,
        escrowed,
        market_locked,
        lazy_instance,
        other_owner,
        other_item,
    ] {
        world
            .inventory
            .instances
            .insert(instance.id.clone(), instance);
    }

    let stacks = [
        parity_stack(
            "stk_parity_001",
            &stack_sku,
            HOUSE_RETAIL_ACTOR,
            3,
            "vault_buyback",
        ),
        parity_stack(
            "stk_parity_002",
            &stack_sku,
            HOUSE_RETAIL_ACTOR,
            4,
            "vault_buyback",
        ),
        parity_stack(
            "stk_parity_003",
            &stack_sku,
            HOUSE_RETAIL_ACTOR,
            5,
            "vault_initial",
        ),
        parity_stack(
            "stk_parity_004",
            &stack_sku,
            HOUSE_RETAIL_ACTOR,
            0,
            "vault_buyback",
        ),
        parity_stack("stk_parity_005", &stack_sku, "p_other", 2, "vault_buyback"),
        parity_stack(
            "stk_parity_006",
            &other_sku,
            HOUSE_RETAIL_ACTOR,
            6,
            "vault_buyback",
        ),
    ];
    for stack in stacks {
        world.inventory.stacks.insert(stack.id.clone(), stack);
    }

    world.inventory.clear_owner_index_for_test();
    world.inventory.ensure_owner_index();
    assert!(world.inventory.owner_index.is_some());
    assert!(
        world
            .inventory
            .indexed_instance_ids_for(HOUSE_RETAIL_ACTOR, "vault_parity_missing")
            .is_some_and(BTreeSet::is_empty)
    );
    assert!(
        world
            .inventory
            .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, "vault_parity_missing")
            .is_some_and(BTreeSet::is_empty)
    );

    let snapshot = |world: &World| {
        (
            world.vault_total_house_qty(&unique_sku),
            world.vault_concrete_house_qty(&unique_sku),
            world.vault_total_house_qty(&stack_sku),
            world.vault_concrete_house_qty(&stack_sku),
            world.vault_available_offer_instances_at(&unique_sku, now),
            world.vault_available_offer_instances_at(&unique_sku, now + 2_000),
            world.vault_available_offer_instances_at(&stack_sku, now),
            world.vault_available_offer_instances_at("vault_parity_missing_sku", now),
        )
    };

    let indexed = snapshot(&world);
    assert_eq!(indexed.0, 5);
    assert_eq!(indexed.1, 4);
    assert_eq!(indexed.2, 12);
    assert_eq!(indexed.3, 7);
    let lazy_id = virtual_instance_id(&unique_sku, 0);
    let now_ids: Vec<&str> = indexed.4.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        now_ids,
        vec!["inst_parity_001", "inst_parity_004", lazy_id.as_str()]
    );
    assert_eq!(indexed.5.len(), 4);
    assert!(indexed.6.is_empty());
    assert!(indexed.7.is_empty());

    world.inventory.clear_owner_index_for_test();
    let scanned = snapshot(&world);
    assert_eq!(
        indexed, scanned,
        "indexed and fallback full scans must match"
    );
}

#[test]
fn burn_vault_house_units_matches_indexed_and_full_scan_paths() {
    let mut world = parity_world();
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable)
        .map(|(id, _)| id.clone())
        .expect("stackable sku");
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable)
        .map(|(id, _)| id.clone())
        .expect("unique sku");
    let stack_id = world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            &stack_sku,
            4,
            400,
            "vault_buyback",
            None,
            None,
        )
        .expect("mint house stack");
    let instance_id = world
        .mint_instance(
            HOUSE_RETAIL_ACTOR,
            &unique_sku,
            100,
            None,
            None,
            100,
            "vault_buyback",
            None,
            None,
        )
        .expect("mint house instance");

    let mut indexed = world.clone();
    indexed.inventory.clear_owner_index_for_test();
    indexed.inventory.ensure_owner_index();
    let mut scanned = world.clone();
    scanned.inventory.clear_owner_index_for_test();
    assert!(indexed.inventory.owner_index.is_some());
    assert!(scanned.inventory.owner_index.is_none());

    indexed
        .burn_vault_house_units(&stack_sku, 2, "parity_sink")
        .expect("indexed stack burn");
    scanned
        .burn_vault_house_units(&stack_sku, 2, "parity_sink")
        .expect("scanned stack burn");
    assert_eq!(indexed.inventory.stacks, scanned.inventory.stacks);
    assert_eq!(indexed.supply_ledger, scanned.supply_ledger);
    assert!(
        indexed
            .inventory
            .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, &stack_sku)
            .is_some_and(|ids| ids.contains(&stack_id))
    );
    assert_eq!(
        indexed.vault_total_house_qty(&stack_sku),
        scanned.vault_total_house_qty(&stack_sku)
    );

    indexed
        .burn_vault_house_units(&stack_sku, 2, "parity_sink")
        .expect("indexed remaining stack burn");
    scanned
        .burn_vault_house_units(&stack_sku, 2, "parity_sink")
        .expect("scanned remaining stack burn");
    assert_eq!(indexed.inventory.stacks, scanned.inventory.stacks);
    assert!(!indexed.inventory.stacks.contains_key(&stack_id));
    assert!(
        indexed
            .inventory
            .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, &stack_sku)
            .is_some_and(BTreeSet::is_empty)
    );

    indexed
        .burn_vault_house_units(&unique_sku, 1, "parity_sink")
        .expect("indexed instance burn");
    scanned
        .burn_vault_house_units(&unique_sku, 1, "parity_sink")
        .expect("scanned instance burn");
    assert_eq!(indexed.inventory.instances, scanned.inventory.instances);
    assert!(!indexed.inventory.instances.contains_key(&instance_id));
    assert!(
        indexed
            .inventory
            .indexed_instance_ids_for(HOUSE_RETAIL_ACTOR, &unique_sku)
            .is_some_and(BTreeSet::is_empty)
    );
    assert_eq!(indexed.supply_ledger, scanned.supply_ledger);
    assert_eq!(
        indexed.vault_concrete_house_qty(&unique_sku),
        scanned.vault_concrete_house_qty(&unique_sku)
    );
}

#[test]
fn sold_slot_tracking_keeps_u32_slots_sorted_above_255() {
    let mut slots = Vec::new();
    insert_sold_slot(&mut slots, 300);
    insert_sold_slot(&mut slots, 256);
    insert_sold_slot(&mut slots, 0);
    insert_sold_slot(&mut slots, 256);
    assert_eq!(slots, vec![0, 256, 300]);
}

#[test]
fn virtual_instance_ids_roundtrip_u32_slots_above_255() {
    for slot in [256_u32, 300, u32::MAX] {
        let id = virtual_instance_id("AK-47 | Redline", slot);
        assert_eq!(
            parse_virtual_instance_id(&id),
            Some(("AK-47 | Redline", slot))
        );
    }
    assert_eq!(parse_virtual_instance_id("vinst_4294967296_sku"), None);
}
