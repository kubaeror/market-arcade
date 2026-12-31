//! Container/key collateral handling when opening containers as unboxer bots.

use domain::enums::{Difficulty, Wallet};
use engine::inventory::StackMintSpec;
use engine::market::SkuMarketState;
use engine::world::World;

use super::support::*;

#[test]
fn container_opening_consumes_free_stacks_not_collateral() {
    let mut world = clean_world();
    let opener = world
        .create_profile("ContainerOpener", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    // Builds the transient owner index so the indexed fast path is exercised.
    world.advance_ticks(1);
    let container = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| container.requires_key && container.key_sku.is_some())
        .cloned()
        .expect("keyed container");
    let key_sku = container.key_sku.clone().expect("key sku");
    let container_sku = container.sku.clone();
    let col_container = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: container_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            collateral_id: Some("test_collateral".to_string()),
            ..StackMintSpec::default()
        })
        .expect("collateral container");
    let free_container = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: container_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            ..StackMintSpec::default()
        })
        .expect("free container");
    let col_key = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: key_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            collateral_id: Some("test_collateral".to_string()),
            ..StackMintSpec::default()
        })
        .expect("collateral key");
    let free_key = world
        .mint_stack_with_metadata(StackMintSpec {
            owner_id: opener.clone(),
            sku: key_sku.clone(),
            qty: 1,
            cost_basis_total_cents: 100,
            source: "test".to_string(),
            ..StackMintSpec::default()
        })
        .expect("free key");
    assert!(col_container < free_container);
    assert!(col_key < free_key);
    assert_ne!(col_container, free_container);
    assert_ne!(col_key, free_key);
    let result = world
        .open_containers(
            &opener,
            &engine::items::containers::ContainerOpenRequest {
                sku: container_sku.clone(),
                qty: Some(1),
                all_possible: None,
            },
            world.world_time_ms,
        )
        .expect("open container");
    assert_eq!(result.opened_qty, 1);
    assert_eq!(
        world.inventory.stacks.get(&col_container).map(|s| s.qty),
        Some(1),
        "collateralized container stack must stay intact"
    );
    assert_eq!(
        world.inventory.stacks.get(&col_key).map(|s| s.qty),
        Some(1),
        "collateralized key stack must stay intact"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_container),
        "free container should be consumed"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_key),
        "free key should be consumed"
    );
}

fn boosted_container_world(unboxer_id: &str) -> (World, String, engine::sim::bots::BotFirm) {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    let keep = vec![unboxer.id.clone()];
    isolate_other_bots(&mut world, &keep);
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    // Clear seeded unboxer stacks so collateral ownership is explicit.
    let ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id)
        .map(|stack| stack.id.clone())
        .collect();
    for id in ids {
        world.inventory.stacks.remove(&id);
    }
    let _ = unboxer_id;
    (world, String::new(), unboxer)
}

#[test]
fn unboxer_deep_path_ignores_collateral_only_container() {
    let (mut world, _, unboxer) = boosted_container_world("");
    let container = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| container.requires_key && container.key_sku.is_some())
        .cloned()
        .expect("keyed container");
    let key_sku = container.key_sku.clone().expect("key");
    let sku = container.sku.clone();
    let target = container.drop_table[0].target_sku.clone();
    {
        let state = world
            .market
            .skus
            .entry(target.clone())
            .or_insert_with(|| SkuMarketState::seeded(100_000));
        state.seed_price_cents = 100_000;
        state.reference_price_cents = 100_000;
        state.reference_anchor_cents = 100_000;
        state.fvm_cents = 100_000;
    }
    let col_container = world
        .mint_stack(&unboxer.actor_id, &sku, 1, 100, "test", None, None)
        .expect("collateral container");
    if let Some(stack) = world.inventory.stacks.get_mut(&col_container) {
        stack.collateral_id = Some("loan".to_string());
    }
    // Free container and key exist so only the other container holding is
    // collateralized; a legal open must consume the free stacks only.
    let free_container = world
        .mint_stack(&unboxer.actor_id, &sku, 1, 100, "test", None, None)
        .expect("free container");
    let free_key = world
        .mint_stack(&unboxer.actor_id, &key_sku, 1, 100, "test", None, None)
        .expect("free key");
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    let before = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    let mut opened = false;
    for _ in 0..30 {
        world.advance_ticks(1);
        let after = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
            .count()
            + world
                .inventory
                .instances
                .values()
                .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
                .count();
        if after > before {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "unboxer must open owned/free container despite collateral-only container"
    );
    assert_eq!(
        world.inventory.stacks.get(&col_container).map(|s| s.qty),
        Some(1),
        "collateral container remains intact"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_container),
        "free container consumed"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_key),
        "free key consumed"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn unboxer_deep_path_ignores_collateral_only_key() {
    let (mut world, _, unboxer) = boosted_container_world("");
    let container = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| container.requires_key && container.key_sku.is_some())
        .cloned()
        .expect("keyed container");
    let key_sku = container.key_sku.clone().expect("key");
    let sku = container.sku.clone();
    let target = container.drop_table[0].target_sku.clone();
    {
        let state = world
            .market
            .skus
            .entry(target.clone())
            .or_insert_with(|| SkuMarketState::seeded(100_000));
        state.seed_price_cents = 100_000;
        state.reference_price_cents = 100_000;
        state.reference_anchor_cents = 100_000;
        state.fvm_cents = 100_000;
    }
    let free_container = world
        .mint_stack(&unboxer.actor_id, &sku, 1, 100, "test", None, None)
        .expect("free container");
    let col_key = world
        .mint_stack(&unboxer.actor_id, &key_sku, 1, 100, "test", None, None)
        .expect("collateral key");
    if let Some(stack) = world.inventory.stacks.get_mut(&col_key) {
        stack.collateral_id = Some("loan".to_string());
    }
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    let before = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    let mut opened = false;
    for _ in 0..30 {
        world.advance_ticks(1);
        let after = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
            .count()
            + world
                .inventory
                .instances
                .values()
                .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
                .count();
        if after > before {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "unboxer must buy key and open despite collateral-only key"
    );
    assert_eq!(
        world.inventory.stacks.get(&col_key).map(|s| s.qty),
        Some(1),
        "collateral key remains intact"
    );
    assert!(
        !world.inventory.stacks.contains_key(&free_container),
        "free container consumed"
    );
    assert_bot_finance_invariants(&world);
}
