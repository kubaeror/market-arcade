use domain::enums::Difficulty;

use super::projections::{instance_value_cents, inventory_totals, stack_value_cents};
use super::*;
use crate::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

fn test_world() -> World {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

#[test]
fn inventory_totals_match_indexed_and_full_scan_paths() {
    let mut world = test_world();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("tradable unique sku");
    let meta = world.catalog.sku(&unique).cloned().expect("meta");
    world
        .mint_instance(
            &alice,
            &unique,
            100_000,
            meta.wear.clone(),
            meta.edition.clone(),
            1_000,
            "test",
            None,
            None,
        )
        .expect("mint unique");
    let stack = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("tradable stack sku");
    world
        .mint_stack(&alice, &stack, 3, 3_000, "test", None, None)
        .expect("mint stack");

    assert!(world.inventory.owner_index.is_some());
    let instance = world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == alice)
        .expect("minted unique instance");
    let stack = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == alice)
        .expect("minted stack");
    let expected_value = instance_value_cents(&world, instance).saturating_add(
        stack_value_cents(&world, &stack.sku, None)
            .saturating_mul(i64::try_from(stack.qty).expect("stack qty")),
    );
    let indexed = inventory_totals(&world, &alice, None, None);
    assert_eq!(indexed, (expected_value, 4_000));

    world.inventory.clear_owner_index_for_test();
    let scanned = inventory_totals(&world, &alice, None, None);
    assert_eq!(
        indexed, scanned,
        "indexed and full-scan inventory totals must match"
    );
}

#[test]
fn maintenance_valuation_memo_matches_uncached_refresh() {
    let mut base = test_world();
    base.ensure_bots_initialized(T0);
    let actors: Vec<String> = base
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .take(12)
        .map(|bot| bot.actor_id.clone())
        .collect();
    assert!(!actors.is_empty(), "expected active bots");
    let mut memo_world = base.clone();
    let mut plain_world = base.clone();
    let memo = AccountingValuationMemo::default();
    for actor in &actors {
        let memo_fin = memo_world.refresh_agent_accounting_with_valuation_memo(actor, Some(&memo));
        let plain_fin = plain_world.refresh_agent_accounting(actor);
        assert_eq!(memo_fin, plain_fin, "accounting divergence for {actor}");
    }
    assert_eq!(
        memo_world, plain_world,
        "memoized and uncached refreshes must produce identical worlds"
    );

    // Clearing the memo after a valuation-input mutation restores fresh
    // SKU values while an uncleared memo keeps its pass-local value.
    let sku = base
        .catalog
        .skus
        .keys()
        .next()
        .cloned()
        .expect("catalog sku");
    let before = memo.sku_fvm_cents(&memo_world, &sku);
    let next_units = memo_world
        .supply_ledger
        .sku_supply(&sku)
        .map_or(0, |supply| supply.lazy_house_issued_units)
        .saturating_add(123);
    memo_world
        .supply_ledger
        .make_mut()
        .skus
        .entry(sku.clone())
        .or_default()
        .lazy_house_issued_units = next_units;
    assert_eq!(memo.sku_fvm_cents(&memo_world, &sku), before);
    memo.clear();
    assert_eq!(
        memo.sku_fvm_cents(&memo_world, &sku),
        memo_world.sku_fvm_cents(&sku)
    );
}
