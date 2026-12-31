//! Reward loot minting, bounded value bands and worst-case caps.

use domain::enums::{LockKind, LockScope, Wallet};
use engine::WorldError;
use engine::progression::quests::rewards;

use super::support::*;

#[test]
fn reward_loot_minting_is_deterministic_with_reward_lock() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let spec = domain::content::LootSpec {
        category: Some("stickers".to_string()),
        rarity: Some("rarity_rare".to_string()),
        base_id: None,
        sku: None,
        loot_name: None,
        quantity: 2,
        note: None,
    };
    let first = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "test_loot",
        7,
        "quest_reward",
        T0,
    )
    .expect("loot");
    assert_eq!(first.qty, 2);
    assert!(first.cost_basis_cents > 0);
    assert!(first.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS);
    assert!(
        (domain::content::GENERIC_LOOT_MIN_UNIT_FVM_CENTS
            ..=domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS)
            .contains(&world.sku_fvm_cents(&first.sku))
    );
    assert_eq!(first.unlock_at_ms, T0 + 21_600_000);
    // Repeating with same seed and salt mints the same SKU.
    let second = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "test_loot",
        7,
        "quest_reward",
        T0,
    )
    .expect("loot2");
    assert_eq!(first.sku, second.sku);
    // Explicit SKU locks and FVM basis.
    let explicit = domain::content::LootSpec {
        sku: Some("crate-4669_stack".to_string()),
        quantity: 1,
        ..Default::default()
    };
    let grant = rewards::mint_loot(
        &mut world,
        &alice,
        &explicit,
        "explicit",
        1,
        "quest_reward",
        T0,
    )
    .expect("explicit loot");
    assert_eq!(grant.sku, "crate-4669_stack");
    assert_eq!(grant.qty, 1);
    let stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.id == grant.stack_id.clone().unwrap_or_default())
        .expect("stack");
    assert_eq!(stack.unlock_at_ms, Some(T0 + 21_600_000));
    assert_eq!(stack.lock_kind, Some(LockKind::Reward));
    assert_eq!(stack.lock_scope, LockScope::Market);

    // Generic unique loot includes the maximum float/pattern premium in its
    // unit bound and still stays inside the bounded cost-basis caps.
    let unique_spec = domain::content::LootSpec {
        base_id: Some("skin-f09be63883f9".to_string()),
        quantity: 1,
        ..Default::default()
    };
    let unique_grant = rewards::mint_loot(
        &mut world,
        &alice,
        &unique_spec,
        "unique_loot",
        9,
        "quest_reward",
        T0,
    )
    .expect("unique generic loot");
    let base_fvm = world.sku_fvm_cents(&unique_grant.sku);
    let max_premium_bps = i64::try_from(
        world
            .rules
            .crafting
            .unique_pricing
            .max_attribute_premium_bps(),
    )
    .expect("premium bps");
    let bound_cents = engine::vault::unique::apply_premium(base_fvm, max_premium_bps);
    assert!(unique_grant.cost_basis_cents >= base_fvm);
    assert!(
        unique_grant.cost_basis_cents <= bound_cents,
        "unique loot basis {} exceeds premium-aware bound {bound_cents}",
        unique_grant.cost_basis_cents
    );
    assert!(unique_grant.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS);
    let over_cap_unique = domain::content::LootSpec {
        base_id: Some("skin-e30d23329629".to_string()),
        quantity: 1,
        ..Default::default()
    };
    assert!(
        rewards::mint_loot(
            &mut world,
            &alice,
            &over_cap_unique,
            "unique_loot",
            10,
            "quest_reward",
            T0,
        )
        .is_err(),
        "unique base whose premium-adjusted bound exceeds 500c must be rejected"
    );
    let _ = (Wallet::Market, T0);
}

#[test]
fn generic_quest_loot_respects_bounded_value_band_ev_and_determinism() {
    let mut world = full_pricebook_world_at(T0);
    let alice = profile(&mut world, "Alice");
    let spec = domain::content::LootSpec {
        category: Some("stickers".to_string()),
        rarity: Some("rarity_rare".to_string()),
        base_id: None,
        sku: None,
        loot_name: None,
        quantity: 2,
        note: None,
    };
    let mut band_values: Vec<i64> = Vec::new();
    let mut high_outliers = 0usize;
    for (sku, meta) in &world.catalog.skus {
        if meta.category != "stickers"
            || meta.rarity != "rarity_rare"
            || !world.is_sku_tradable(sku)
        {
            continue;
        }
        let fvm = world.sku_fvm_cents(sku);
        if fvm > domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS {
            high_outliers += 1;
        }
        if (domain::content::GENERIC_LOOT_MIN_UNIT_FVM_CENTS
            ..=domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS)
            .contains(&fvm)
        {
            band_values.push(fvm);
        }
    }
    assert!(
        high_outliers > 0,
        "full rare sticker pool must contain high-value outliers excluded by the band"
    );
    assert!(!band_values.is_empty());
    let sum: i128 = band_values.iter().map(|value| i128::from(*value)).sum();
    let count = i128::try_from(band_values.len()).expect("count");
    assert!(
        sum.saturating_mul(2)
            <= i128::from(domain::content::GENERIC_LOOT_MAX_EXPECTED_TOTAL_FVM_CENTS)
                .saturating_mul(count),
        "bounded pool expected total must stay under the configured EV cap"
    );

    let first = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "loot_bounds",
        42,
        "quest_reward",
        T0,
    )
    .expect("first loot");
    let second = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "loot_bounds",
        42,
        "quest_reward",
        T0,
    )
    .expect("repeat loot");
    assert_eq!(first.sku, second.sku, "same salt must resolve identically");

    let mut seen = std::collections::BTreeSet::new();
    for salt in 1..=64_u64 {
        let grant = rewards::mint_loot(
            &mut world,
            &alice,
            &spec,
            "loot_bounds",
            salt,
            "quest_reward",
            T0,
        )
        .expect("loot");
        assert_eq!(grant.qty, 2);
        let unit_fvm = world.sku_fvm_cents(&grant.sku);
        assert!(
            (domain::content::GENERIC_LOOT_MIN_UNIT_FVM_CENTS
                ..=domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS)
                .contains(&unit_fvm),
            "loot SKU {} unit FVM {unit_fvm} outside bounded band",
            grant.sku
        );
        assert_eq!(grant.cost_basis_cents, unit_fvm * 2);
        assert!(
            grant.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS
        );
        seen.insert(grant.sku);
    }
    assert!(
        seen.len() > 8,
        "deterministic sampling should span multiple bounded SKUs"
    );
}

#[test]
fn generic_loot_mint_rejects_quantity_total_above_worst_case_cap() {
    let mut world = new_world();
    let alice = profile(&mut world, "QuantityLoot");
    // Pick a stackable base whose every tradable SKU is individually inside
    // the generic band (>333c and <=500c) so quantity 3 exceeds the 1,000c
    // worst-case total even after deterministic resolution.
    let base_id = world
        .catalog
        .skus
        .iter()
        .find_map(|(sku, meta)| {
            if !meta.stackable || !world.is_sku_tradable(sku) {
                return None;
            }
            let base = meta.base_id.clone();
            let mut candidates = 0usize;
            for (other_sku, other_meta) in &world.catalog.skus {
                if other_meta.base_id != base || !world.is_sku_tradable(other_sku) {
                    continue;
                }
                let fvm = world.sku_fvm_cents(other_sku);
                if !other_meta.stackable || !(334..=500).contains(&fvm) {
                    return None;
                }
                candidates += 1;
            }
            (candidates > 0).then_some(base)
        })
        .expect("curated catalog has a stackable base in the 334..=500c band");
    let spec = domain::content::LootSpec {
        base_id: Some(base_id.clone()),
        quantity: 3,
        ..Default::default()
    };
    match rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "generic_total_cap",
        1,
        "quest_reward",
        T0,
    ) {
        Err(WorldError::QuestNotAvailable(message)) => {
            assert!(
                message.contains("generic loot value bound exceeded"),
                "unexpected rejection message: {message}"
            );
        }
        other => panic!("quantity-driven generic loot above total cap must fail: {other:?}"),
    }
    // Same base at quantity 2 (<= 1,000c with >333c units? 2*500 = 1000);
    // choose a unit <=500 so quantity 2 passes the total cap and mints.
    let ok_spec = domain::content::LootSpec {
        base_id: Some(base_id),
        quantity: 2,
        ..Default::default()
    };
    let grant = rewards::mint_loot(
        &mut world,
        &alice,
        &ok_spec,
        "generic_total_cap",
        1,
        "quest_reward",
        T0,
    )
    .expect("quantity 2 within worst-case cap");
    assert!(grant.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS);
}
