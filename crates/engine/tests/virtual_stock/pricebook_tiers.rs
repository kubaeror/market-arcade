use std::collections::BTreeSet;

use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, IntakeState,
    SupplyTier, instance_quote, parse_virtual_instance_id, sku_quote,
};
use engine::world::World;

use super::support::*;

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_supply_tiers_drive_virtual_stock_and_rotation_fallback_deterministically() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(742);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let fallback_sku = fixture
        .catalog
        .skus
        .iter()
        .find(|sku| sku.market_hash_name.is_none())
        .map(|sku| sku.id.clone())
        .expect("unmapped catalog SKU");
    let stack_fallback = fixture.world.vault_stock_units(&stack_sku);
    let unique_fallback = fixture.world.vault_stock_units(&unique_sku);
    let fallback_stock = fixture.world.vault_stock_units(&fallback_sku);
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let book = pb_book(vec![
        pb_unavailable(&stack_name),
        pb_live(&unique_name, 501, 1_000),
    ]);
    let outcome = fixture
        .world
        .apply_pricebook(&book, &"a".repeat(64))
        .expect("apply tier book");
    assert!(outcome.is_applied());
    let world = &fixture.world;
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Finite)
    );
    assert_eq!(
        world.applied_supply_tier(&unique_sku),
        Some(SupplyTier::Abundant)
    );
    assert_eq!(world.applied_supply_tier(&fallback_sku), None);
    let stack_expected = SupplyTier::Finite.effective_base_units(true, "stickers", 33, 0);
    assert_eq!(stack_expected, 0);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_expected);
    let unique_meta = world.catalog.sku(&unique_sku).expect("unique meta").clone();
    let unique_expected = SupplyTier::Abundant.effective_base_units(
        false,
        &unique_meta.category,
        1_000,
        world.catalog.sku_rarity_tier(&unique_meta),
    );
    assert_eq!(
        unique_expected, 8,
        "$10 unique is capped at 8 units by the price band"
    );
    assert_eq!(world.vault_stock_units(&unique_sku), unique_expected);
    assert_eq!(
        world.vault_stock_units(&fallback_sku),
        fallback_stock,
        "unmapped SKU keeps deterministic seed-range fallback stock"
    );
    assert_eq!(
        world.vault_virtual_base_stock_for(&stack_sku),
        Some(stack_expected)
    );
    assert_eq!(
        world.vault_virtual_base_stock_for(&unique_sku),
        Some(unique_expected)
    );
    assert_eq!(world.vault_target_units_micro(&stack_sku), 1_000_000);
    assert_eq!(
        world.vault_target_units_micro(&unique_sku),
        i64::try_from(unique_expected + 1)
            .expect("target fits")
            .saturating_mul(1_000_000)
    );
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Open
    );
    assert_eq!(
        world.vault_effective_intake_state(&unique_sku),
        IntakeState::Open
    );
    let stack_state = world.vault_effective_sku_state(&stack_sku);
    assert_eq!(stack_state.target_units_micro, 1_000_000);
    assert_eq!(stack_state.intake_state, IntakeState::Open);
    let quote = sku_quote(world, &unique_sku, None).expect("unique quote");
    assert_eq!(quote.stock_units, unique_expected);
    assert!(quote.sale_cents > 0 && quote.buyback_cents.is_some());
    let offers = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(
        offers.len(),
        usize::try_from(unique_expected).expect("fits")
    );
    assert_eq!(
        offers,
        world.vault_available_offer_instances(&unique_sku),
        "deterministic offer list"
    );
    let ids: BTreeSet<&str> = offers.iter().map(|offer| offer.id.as_str()).collect();
    assert_eq!(ids.len(), offers.len());

    // Identical seed + book yields byte-identical virtual stock and offers.
    let mut twin = synthetic_virtual_fixture_relaxed_caps(742);
    twin.world
        .apply_pricebook(&book, &"a".repeat(64))
        .expect("apply twin book");
    assert_eq!(
        twin.world.to_snapshot_value().expect("twin snapshot"),
        fixture.world.to_snapshot_value().expect("snapshot"),
        "PriceBook supply tiers are deterministic across identical worlds"
    );
    assert_eq!(
        twin.world.vault_available_offer_instances(&unique_sku),
        offers
    );

    // Format-0 snapshots still hydrate as fallback and upgrade on same apply.
    let world = &mut fixture.world;
    let rotated = pb_book(vec![pb_live(&unique_name, 6, 1_000)]);
    world
        .apply_pricebook(&rotated, &"b".repeat(64))
        .expect("rotate book");
    assert!(
        !world.market.supply_tiers.is_empty(),
        "rotation rebuilds tiers for every catalog SKU matching the remaining entry"
    );
    assert_eq!(world.applied_supply_tier(&stack_sku), None);
    assert_eq!(
        world.applied_supply_tier(&unique_sku),
        Some(SupplyTier::Thin)
    );
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        stack_fallback,
        "removed tier metadata restores deterministic fallback stock"
    );
    let rotated_unique_expected = SupplyTier::Thin.effective_base_units(
        false,
        &unique_meta.category,
        1_000,
        world.catalog.sku_rarity_tier(&unique_meta),
    );
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        rotated_unique_expected
    );
    assert_eq!(rotated_unique_expected, 3);
    assert_eq!(world.vault_stock_units(&fallback_sku), fallback_stock);
    assert!((1..=6).contains(&unique_fallback));
    assert!(
        (10..=60).contains(&stack_fallback),
        "unmapped sticker fallback stays in [10, 60]"
    );
    assert_eq!(
        world.vault_target_units_micro(&stack_sku),
        i64::try_from(stack_fallback + 1)
            .expect("fallback fits")
            .saturating_mul(1_000_000),
        "fallback sticker target is fallback baseline + 1"
    );
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Open
    );
    let summary = world.applied_pricebook.as_ref().expect("summary");
    let mapped = u64::try_from(world.market.supply_tiers.len()).expect("mapped count");
    assert_eq!(summary.supply_tier_mapped, mapped);
    assert_eq!(summary.supply_tier_counts[2], mapped);
    assert_eq!(
        world.vault_available_offer_instances(&unique_sku).len(),
        usize::try_from(rotated_unique_expected).expect("fits")
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_supply_tiers_transaction_restart_catchup_and_no_restock() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(743);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let finite_sku = "sticker-14_stack".to_string();
    assert!(fixture.catalog.sku(&finite_sku).is_some());
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let finite_name = sku_market_hash_name(&fixture.catalog, &finite_sku);
    let book = pb_book(vec![
        pb_live(&stack_name, 501, 1_000),
        pb_live(&unique_name, 501, 1_000),
        pb_unavailable(&finite_name),
    ]);
    fixture
        .world
        .apply_pricebook(&book, &"c".repeat(64))
        .expect("apply tier book");
    {
        let world = &fixture.world;
        assert_eq!(
            world.vault_stock_units(&stack_sku),
            8,
            "abundant sticker at $10 is capped to 8 units"
        );
        assert_eq!(
            world.vault_stock_units(&unique_sku),
            8,
            "abundant unique at $10 is capped to 8 units"
        );
        assert_eq!(
            world.vault_stock_units(&finite_sku),
            0,
            "tier-0 finite sticker starts empty"
        );
    }
    let profile = funded_profile(&mut fixture.world, "PriceBook Supply Trader");
    let world = &mut fixture.world;
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let _ = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("unique quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("unique checkout");
    assert_eq!(world.vault_stock_units(&unique_sku), 7);
    // Tier-0 finite supply starts at 0, accepts a buyback to 1 and sells back
    // down to the zero floor.
    world
        .mint_stack(&profile, &finite_sku, 1, 100, "test_owned", None, None)
        .expect("player finite stack");
    let finite_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(finite_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&profile, &finite_buyback, world.world_time_ms)
        .expect("buyback creates finite tier-0 supply");
    assert_eq!(world.vault_stock_units(&finite_sku), 1);
    let _ = checkout_stack(world, &profile, &finite_sku, 1);
    assert_eq!(
        world.vault_stock_units(&finite_sku),
        0,
        "tier-0 finite sticker floor decrements back to zero"
    );
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let stack_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let stack_preview = world
        .preview_buyback(&profile, &stack_buyback)
        .expect("stack buyback preview");
    assert!(stack_preview.total_cents > 0);
    world
        .execute_buyback(&profile, &stack_buyback, world.world_time_ms)
        .expect("stack buyback");
    assert_eq!(world.vault_stock_units(&stack_sku), 7);
    let unique_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(bought.purchased_instances[0].clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let unique_preview = world
        .preview_buyback(&profile, &unique_buyback)
        .expect("unique buyback preview");
    assert!(unique_preview.total_cents <= quote.sale_cents);
    world
        .execute_buyback(&profile, &unique_buyback, world.world_time_ms)
        .expect("unique buyback");
    assert_eq!(world.vault_stock_units(&unique_sku), 8);
    let final_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    assert!(
        final_balance < initial_balance,
        "checkout/buyback round-trip cannot create free money"
    );

    // Catch-up ticks keep the applied tiers, sparse vault state and finite
    // tier-0 supply (campaigns/events must not restock it virtually).
    let tick_ms = world.rules.tick_ms.max(1);
    let summary = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    assert!(summary.ticks >= 1, "catch-up crossed a tick");
    assert_eq!(world.vault_stock_units(&finite_sku), 0);
    assert_eq!(world.vault_stock_units(&stack_sku), 7);
    assert_eq!(world.vault_stock_units(&unique_sku), 8);
    assert_eq!(
        world.applied_supply_tier(&finite_sku),
        Some(SupplyTier::Finite)
    );
    assert!(world.vault.skus.len() < 256);
    assert!(world.vault.stock_units.len() < 256);

    let snapshot_value = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot_value["market"].get("supply_tiers").is_some());
    let encoded = serde_json::to_vec(&snapshot_value).expect("encode snapshot");
    assert!(encoded.len() < 8 * 1024 * 1024);
    let mut loaded = World::from_snapshot_value(snapshot_value).expect("decode snapshot");
    loaded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate loaded snapshot");
    assert_eq!(
        loaded, *world,
        "restart preserves supply tiers and sparse state"
    );
    assert_eq!(
        loaded.market.supply_tiers, world.market.supply_tiers,
        "persisted supply metadata restores tier stock"
    );
    assert_eq!(loaded.vault_stock_units(&unique_sku), 8);
    assert_eq!(loaded.vault_stock_units(&finite_sku), 0);
    let stack_after = loaded.vault_stock_units(&stack_sku);
    let _ = checkout_stack(&mut loaded, &profile, &stack_sku, 1);
    assert_eq!(loaded.vault_stock_units(&stack_sku), stack_after - 1);
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_tier_rotation_reconciles_stack_overrides_and_unique_sold_slots() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(750);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let high_book = pb_book(vec![
        pb_live(&stack_name, 501, 1_000),
        pb_live(&unique_name, 501, 1_000),
    ]);
    let low_book = pb_book(vec![
        pb_unavailable(&stack_name),
        pb_unavailable(&unique_name),
    ]);
    fixture
        .world
        .apply_pricebook(&high_book, &"1".repeat(64))
        .expect("apply high tiers");
    let world = &mut fixture.world;
    {
        assert_eq!(world.vault_stock_units(&stack_sku), 8);
        assert_eq!(world.vault_stock_units(&unique_sku), 8);
    }
    let profile = funded_profile(world, "Tier Rotation Trader");
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let _ = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let (_, slot) = parse_virtual_instance_id(&offer.id).expect("virtual id parses");
    assert_eq!(slot, 0);
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let unique_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    world
        .execute_checkout(&profile, &unique_request, world.world_time_ms)
        .expect("unique checkout");
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    assert_eq!(world.vault_stock_units(&unique_sku), 7);
    assert!(world.vault_virtual_sold_slots(&unique_sku).contains(&0));

    let balance_before_rotate = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    world
        .apply_pricebook(&low_book, &"2".repeat(64))
        .expect("shrink to finite tier");
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before_rotate,
        "artifact rotation must not change wallets"
    );
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        0,
        "finite tier reconciliation clamps sold virtual units to the zero floor"
    );
    assert_eq!(world.vault_stock_units(&unique_sku), 0);
    assert_eq!(
        world.vault_virtual_sold_slots(&unique_sku),
        BTreeSet::from([0]),
        "sold slot identity is preserved across rotation"
    );
    assert!(
        world
            .vault_available_offer_instances(&unique_sku)
            .is_empty(),
        "no virtual offers may exceed the reconciled finite stock"
    );
    assert_eq!(
        sku_quote(world, &unique_sku, None)
            .expect("unique quote")
            .stock_units,
        0
    );
    let stack_quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    assert_eq!(stack_quote.stock_units, 0);
    let stale_checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let preview = world
        .preview_checkout(&profile, &stale_checkout)
        .expect("preview");
    assert!(!preview.all_available);
    assert_eq!(preview.lines[0].available, 0);
    let err = world
        .execute_checkout(&profile, &stale_checkout, world.world_time_ms)
        .expect_err("stale virtual stack stock must not be sellable");
    assert!(matches!(err, engine::WorldError::VaultOutOfStock { .. }));
    for category in ["stickers", "rifles"] {
        let expected_units: u64 = fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| sku.category == category)
            .map(|sku| world.vault_stock_units(&sku.id))
            .fold(0u64, u64::saturating_add);
        assert_eq!(
            world.vault_category_cap_status(category).units,
            expected_units,
            "{category} caps count reconciled stock"
        );
    }

    // Growing back preserves the cumulative virtual sales (sold 3 of 8 -> 5,
    // never reissuing freed stock even after repeated shrink/grow cycles).
    world
        .apply_pricebook(&high_book, &"3".repeat(64))
        .expect("grow back to abundant tier");
    assert_eq!(
        world.vault.skus[&stack_sku].virtual_sold_units,
        Some(3),
        "cumulative virtual stack sold units persist across rotation"
    );
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    assert_eq!(
        sku_quote(world, &stack_sku, Some(&profile))
            .expect("stack quote")
            .stock_units,
        5
    );
    assert_eq!(world.vault_stock_units(&unique_sku), 7);
    for cycle in 0..2_u64 {
        let low_sha = format!("{:064x}", 100 + cycle * 2);
        let high_sha = format!("{:064x}", 101 + cycle * 2);
        world
            .apply_pricebook(&low_book, &low_sha)
            .expect("repeated shrink to finite tier");
        assert_eq!(world.vault_stock_units(&stack_sku), 0);
        assert_eq!(world.vault_stock_units(&unique_sku), 0);
        assert_eq!(world.vault.skus[&stack_sku].virtual_sold_units, Some(3));
        world
            .apply_pricebook(&high_book, &high_sha)
            .expect("repeated grow back to abundant tier");
        assert_eq!(
            world.vault_stock_units(&stack_sku),
            5,
            "repeated shrink/grow must not reissue sold stack units"
        );
        assert_eq!(
            sku_quote(world, &stack_sku, Some(&profile))
                .expect("stack quote")
                .stock_units,
            5
        );
        assert_eq!(world.vault_stock_units(&unique_sku), 7);
        let offers = world.vault_available_offer_instances(&unique_sku);
        assert_eq!(offers.len(), 7);
        assert_eq!(
            sku_quote(world, &unique_sku, None)
                .expect("unique quote")
                .stock_units,
            7
        );
        let slots: BTreeSet<u32> = offers
            .iter()
            .map(|offer| {
                parse_virtual_instance_id(&offer.id)
                    .expect("virtual id parses")
                    .1
            })
            .collect();
        assert_eq!(slots, (1..=7).collect::<BTreeSet<u32>>());
        assert_eq!(
            world
                .profile(&profile)
                .expect("profile")
                .balances
                .vault_cents,
            balance_before_rotate,
            "rotation cycles never create wallet stock"
        );
    }
    assert!(balance_before_rotate < initial_balance);
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_tier_rotation_preserves_concrete_house_stock() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(751);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let high_book = pb_book(vec![
        pb_live(&stack_name, 501, 1_000),
        pb_live(&unique_name, 501, 1_000),
    ]);
    let low_book = pb_book(vec![
        pb_unavailable(&stack_name),
        pb_unavailable(&unique_name),
    ]);
    fixture
        .world
        .apply_pricebook(&high_book, &"4".repeat(64))
        .expect("apply high tiers");
    let profile = funded_profile(&mut fixture.world, "Concrete Rotation Trader");
    let unique_meta = fixture
        .catalog
        .sku(&unique_sku)
        .cloned()
        .expect("unique meta");
    let stack_seed = fixture
        .catalog
        .sku(&stack_sku)
        .map_or(100, |meta| meta.seed_price_cents.max(1));
    let world = &mut fixture.world;
    let _ = world
        .mint_stack(
            &profile,
            &stack_sku,
            2,
            stack_seed.saturating_mul(2),
            "test_owned",
            None,
            None,
        )
        .expect("player stack");
    let instance_id = world
        .mint_instance(
            &profile,
            &unique_sku,
            100_000,
            unique_meta.wear.clone(),
            unique_meta.edition.clone(),
            1_000,
            "test_owned",
            None,
            None,
        )
        .expect("player unique");
    let stack_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let _ = world
        .execute_buyback(&profile, &stack_buyback, world.world_time_ms)
        .expect("stack buyback");
    let unique_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id.clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let _ = world
        .execute_buyback(&profile, &unique_buyback, world.world_time_ms)
        .expect("unique buyback");
    assert_eq!(world.vault_stock_units(&stack_sku), 10);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    assert_eq!(world.vault_stock_units(&unique_sku), 9);
    assert_eq!(world.vault_concrete_house_qty(&unique_sku), 1);

    world
        .apply_pricebook(&low_book, &"5".repeat(64))
        .expect("shrink to finite tier");
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    assert_eq!(world.vault_concrete_house_qty(&unique_sku), 1);
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        2,
        "concrete 2 + new finite sticker virtual baseline 0"
    );
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        1,
        "concrete 1 + new finite virtual baseline 0"
    );
    let stack_quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    assert_eq!(stack_quote.stock_units, 2);
    let too_much = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(3),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let preview = world
        .preview_checkout(&profile, &too_much)
        .expect("stack preview");
    assert_eq!(preview.lines[0].available, 2);
    assert!(!preview.lines[0].valid);
    let offers = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(offers.len(), 1);
    assert!(
        offers.iter().any(|offer| offer.id == instance_id),
        "concrete house instance remains offerable"
    );
    assert_eq!(
        sku_quote(world, &unique_sku, None)
            .expect("unique quote")
            .stock_units,
        1
    );
    for (category, sku) in [("stickers", &stack_sku), ("rifles", &unique_sku)] {
        let expected_units: u64 = fixture
            .catalog
            .skus
            .iter()
            .filter(|meta| meta.category == category)
            .map(|meta| world.vault_stock_units(&meta.id))
            .fold(0u64, u64::saturating_add);
        let status = world.vault_category_cap_status(category);
        assert_eq!(status.units, expected_units, "{category} caps aligned");
        assert!(world.vault_stock_units(sku) <= status.units);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_tier_rotation_recomputes_materialized_intake_state_open_full() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(752);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    let low_book = pb_book(vec![pb_unavailable(&stack_name)]);
    fixture
        .world
        .apply_pricebook(&high_book, &"6".repeat(64))
        .expect("apply high tier");
    let profile = funded_profile(&mut fixture.world, "Intake Rotation Trader");
    let stack_seed = fixture
        .catalog
        .sku(&stack_sku)
        .map_or(100, |meta| meta.seed_price_cents.max(1));
    let world = &mut fixture.world;
    world.rules.vault.intake.quota.base_units_per_window = 1_000;
    world.rules.vault.intake.quota.per_sku_units_per_window = 1_000;
    let _ = world
        .mint_stack(
            &profile,
            &stack_sku,
            2,
            stack_seed.saturating_mul(2),
            "test_owned",
            None,
            None,
        )
        .expect("player stack");
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let _ = world
        .execute_buyback(&profile, &buyback, world.world_time_ms)
        .expect("buyback 2 concrete units");
    assert_eq!(world.vault_stock_units(&stack_sku), 10);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    let _ = world.refresh_vault_intake_sku(&stack_sku, world.world_time_ms);
    assert_eq!(
        world
            .vault
            .skus
            .get(&stack_sku)
            .expect("materialized state")
            .intake_state,
        IntakeState::Open
    );
    let open_since = world.vault.skus[&stack_sku].state_since_ms;

    // Open -> Full on shrink to finite sticker tier 0: stock becomes
    // concrete(2) + max(0 - sold(0), 0) = 2, which reaches the tier-0 hard cap 2.
    world.world_time_ms = world.world_time_ms.saturating_add(1_000);
    world
        .apply_pricebook(&low_book, &"7".repeat(64))
        .expect("shrink to finite tier");
    assert_eq!(world.vault_stock_units(&stack_sku), 2);
    let full_state = world
        .vault
        .skus
        .get(&stack_sku)
        .expect("materialized state");
    assert_eq!(full_state.intake_state, IntakeState::Full);
    assert_eq!(full_state.state_since_ms, world.world_time_ms);
    assert_ne!(full_state.state_since_ms, open_since);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Full
    );
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("quote");
    assert_eq!(quote.stock_units, 2);
    assert_eq!(quote.intake_state, IntakeState::Full);
    assert!(quote.buyback_cents.is_none());
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(!availability.available);
    assert_eq!(availability.reason.as_deref(), Some("vault_intake_full"));
    let _ = world
        .mint_stack(
            &profile,
            &stack_sku,
            1,
            stack_seed,
            "test_owned",
            None,
            None,
        )
        .expect("player stack for rejected buyback");
    let one_back = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let rejected = world
        .preview_buyback(&profile, &one_back)
        .expect_err("full materialized state rejects buyback preview");
    assert!(matches!(
        rejected,
        engine::WorldError::VaultIntakeFull { .. }
    ));

    // Full -> Open on growth back to abundant tier: concrete(2) + virtual(8)
    // = 10, below the new soft cap, so buyback opens again immediately.
    world.world_time_ms = world.world_time_ms.saturating_add(1_000);
    world
        .apply_pricebook(&high_book, &"8".repeat(64))
        .expect("grow back to abundant tier");
    assert_eq!(world.vault_stock_units(&stack_sku), 10);
    let open_state = world
        .vault
        .skus
        .get(&stack_sku)
        .expect("materialized state");
    assert_eq!(open_state.intake_state, IntakeState::Open);
    assert_eq!(open_state.state_since_ms, world.world_time_ms);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Open
    );
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("quote");
    assert_eq!(quote.stock_units, 10);
    assert_eq!(quote.intake_state, IntakeState::Open);
    assert!(quote.buyback_cents.is_some());
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(availability.available, "{availability:?}");
    let preview = world
        .preview_buyback(&profile, &one_back)
        .expect("reopened state accepts buyback preview");
    assert!(preview.total_cents > 0);
}
