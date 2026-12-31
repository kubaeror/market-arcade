use std::collections::BTreeSet;

use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    SupplyTier, instance_quote, parse_virtual_instance_id, sku_quote,
};
use engine::world::World;

use super::support::*;

#[test]
#[allow(clippy::too_many_lines)]
fn virtual_lazy_materialization_supports_u32_offers_above_255_and_ledger_conservation() {
    let mut fixture = synthetic_virtual_fixture_with_config(760, |content| {
        content.config.vault.intake.initial.unique_skin_stock_range = vec![300, 300];
        for cap in content.config.vault.intake.category_caps.values_mut() {
            cap.max_units = u64::MAX / 4;
            cap.max_fvm_cents = i64::MAX / 4;
            cap.max_share_house_bps = 20_000;
        }
    });
    let profile = funded_profile(&mut fixture.world, "Virtual Ledger");
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    // Keep the sub-$1 unique outside the price-cap bands so its fallback
    // baseline can stay at 300 units and exercise u32 slots above 255.
    world
        .market
        .seeds
        .get_mut(&unique_sku)
        .expect("unique seed")
        .seed_price_cents = 50;
    let snapshot_bytes_before = serde_json::to_vec(&world.to_snapshot_value().expect("snapshot"))
        .expect("encode snapshot")
        .len();

    // Stackable lazy materialization records house allocation in the ledger.
    let stack_before = world.supply_float_view(&stack_sku);
    let stack_stock = world.vault_stock_units(&stack_sku);
    let baseline = world
        .ensure_vault_house_supply(&stack_sku)
        .expect("materialize stack baseline");
    assert_eq!(baseline, stack_stock);
    world
        .validate_supply_ledger()
        .expect("stack materialization valid");
    let stack_after = world.supply_float_view(&stack_sku);
    assert_eq!(
        stack_after.minted_units,
        stack_before.minted_units + baseline
    );
    assert_eq!(stack_after.house_units, stack_before.house_units + baseline);
    assert_eq!(stack_after.live_units, stack_before.live_units + baseline);

    // Phantom oversell is rejected before any mutation/materialization.
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    let oversell = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(stack_stock + 1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let before_failed = world.clone();
    let err = world
        .execute_checkout(&profile, &oversell, world.world_time_ms)
        .expect_err("phantom oversell rejected");
    assert!(
        matches!(err, engine::WorldError::VaultOutOfStock { .. }),
        "{err:?}"
    );
    assert_eq!(*world, before_failed);

    // Unique baseline materializes 300 concrete house offers including slots
    // above 255; checkout transfers the exact offer instance to the player.
    let unique_before = world.supply_float_view(&unique_sku);
    let unique_baseline = world
        .ensure_vault_house_supply(&unique_sku)
        .expect("materialize unique baseline");
    assert_eq!(unique_baseline, 300);
    world
        .validate_supply_ledger()
        .expect("unique materialization valid");
    let unique_after = world.supply_float_view(&unique_sku);
    assert_eq!(unique_after.minted_units, unique_before.minted_units + 300);
    assert_eq!(unique_after.unique_units, unique_before.unique_units + 300);
    assert_eq!(unique_after.house_units, unique_before.house_units + 300);
    let offers = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(offers.len(), 300);
    let high_offer = offers
        .iter()
        .find(|offer| parse_virtual_instance_id(&offer.id).is_some_and(|(_, slot)| slot == 299))
        .expect("slot 299 offer materialized")
        .clone();
    let high_quote = instance_quote(world, &high_offer, Some(&profile)).expect("high quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(high_offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(high_quote.sale_cents),
        }],
        expected_total_cents: Some(high_quote.sale_cents),
        accept_changed: false,
    };
    let result = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("slot 299 checkout");
    assert_eq!(result.purchased_instances, vec![high_offer.id.clone()]);
    assert_eq!(
        world
            .instance(&high_offer.id)
            .expect("transferred instance")
            .owner_id,
        profile
    );
    assert!(world.vault_virtual_sold_slots(&unique_sku).contains(&299));
    assert_eq!(world.vault_stock_units(&unique_sku), 299);
    world
        .validate_supply_ledger()
        .expect("ledger valid after slot 299 transfer");
    let unique_final = world.supply_float_view(&unique_sku);
    assert_eq!(
        unique_final.minted_units, unique_after.minted_units,
        "sale is a transfer, not a mint"
    );
    assert_eq!(unique_final.house_units, unique_after.house_units - 1);
    assert_eq!(unique_final.player_units, unique_after.player_units + 1);
    let snapshot_bytes_after = serde_json::to_vec(&world.to_snapshot_value().expect("snapshot"))
        .expect("encode snapshot")
        .len();
    assert!(
        snapshot_bytes_after >= snapshot_bytes_before
            && snapshot_bytes_after - snapshot_bytes_before < 4 * 1024 * 1024,
        "lazy materialization adds bounded state: before={snapshot_bytes_before} after={snapshot_bytes_after}"
    );
    assert!(
        snapshot_bytes_after < 8 * 1024 * 1024,
        "materialized virtual snapshot stays bounded: {snapshot_bytes_after} bytes"
    );
}

fn house_units_for_sku(world: &World, sku: &str) -> u64 {
    let instances = u64::try_from(
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku)
            .count(),
    )
    .unwrap_or(u64::MAX);
    let stacks: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == sku)
        .map(|stack| stack.qty)
        .fold(0u64, u64::saturating_add);
    instances.saturating_add(stacks)
}

#[test]
#[allow(clippy::too_many_lines)]
fn lazy_house_baseline_growth_and_rotation_track_house_stock_and_ledger() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(762);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let unique_category = fixture
        .catalog
        .sku(&unique_sku)
        .expect("unique meta")
        .category
        .clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let low_book = pb_book(vec![
        pb_live(&stack_name, 3, 50),
        pb_live(&unique_name, 3, 50),
    ]);
    let high_book = pb_book(vec![
        pb_live(&stack_name, 501, 50),
        pb_live(&unique_name, 501, 50),
    ]);
    let profile = funded_profile(&mut fixture.world, "Growth Trader");
    let world = &mut fixture.world;

    world
        .apply_pricebook(&low_book, &"1".repeat(64))
        .expect("apply scarce tier");
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Scarce)
    );
    assert_eq!(
        world.applied_supply_tier(&unique_sku),
        Some(SupplyTier::Scarce)
    );
    let low_stack_baseline = SupplyTier::Scarce.effective_base_units(true, &stack_category, 50, 0);
    let low_unique_baseline =
        SupplyTier::Scarce.effective_base_units(false, &unique_category, 50, 0);
    assert_eq!(
        world
            .ensure_vault_house_supply(&stack_sku)
            .expect("stack low"),
        low_stack_baseline
    );
    assert_eq!(
        world
            .ensure_vault_house_supply(&unique_sku)
            .expect("unique low"),
        low_unique_baseline
    );
    // Sell one stack unit and one unique offer at the low tier so the
    // subsequent growth must preserve sold counters and sold slot identity.
    let stack_quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    let stack_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: Some(stack_quote.sale_cents),
        accept_changed: false,
    };
    world
        .execute_checkout(&profile, &stack_request, world.world_time_ms)
        .expect("low checkout stack");
    let low_offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let (_, sold_slot) =
        parse_virtual_instance_id(&low_offer.id).expect("low unique offer id parses");
    let low_quote = instance_quote(world, &low_offer, Some(&profile)).expect("low unique quote");
    let unique_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(low_offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(low_quote.sale_cents),
        }],
        expected_total_cents: Some(low_quote.sale_cents),
        accept_changed: false,
    };
    world
        .execute_checkout(&profile, &unique_request, world.world_time_ms)
        .expect("low checkout unique");
    assert_eq!(world.vault_stock_units(&stack_sku), low_stack_baseline - 1);
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        low_unique_baseline - 1
    );
    assert!(
        world
            .vault_virtual_sold_slots(&unique_sku)
            .contains(&sold_slot)
    );
    world
        .validate_supply_ledger()
        .expect("low tier ledger valid");

    let high_stack_baseline =
        SupplyTier::Abundant.effective_base_units(true, &stack_category, 50, 0);
    let high_unique_baseline =
        SupplyTier::Abundant.effective_base_units(false, &unique_category, 50, 0);
    for cycle in 0..2_u64 {
        world
            .apply_pricebook(&high_book, &format!("{:064x}", 20 + cycle * 2))
            .expect("grow to abundant tier");
        assert_eq!(world.vault_stock_units(&stack_sku), high_stack_baseline - 1);
        assert_eq!(
            house_units_for_sku(world, &stack_sku),
            world.vault_stock_units(&stack_sku),
            "growth materializes full house stock (cycle {cycle})"
        );
        assert_eq!(
            world.vault_stock_units(&unique_sku),
            high_unique_baseline - 1
        );
        assert_eq!(
            house_units_for_sku(world, &unique_sku),
            world.vault_stock_units(&unique_sku),
            "growth materializes full unique offers (cycle {cycle})"
        );
        let offers = world.vault_available_offer_instances(&unique_sku);
        assert_eq!(
            u64::try_from(offers.len()).unwrap_or(0),
            high_unique_baseline - 1,
            "offer count matches tracked stock (cycle {cycle})"
        );
        assert!(offers.iter().all(|offer| {
            parse_virtual_instance_id(&offer.id).is_some_and(|(_, slot)| slot != sold_slot)
        }));
        let ids: BTreeSet<&str> = offers.iter().map(|offer| offer.id.as_str()).collect();
        assert_eq!(ids.len(), offers.len());
        assert!(
            world
                .vault_virtual_sold_slots(&unique_sku)
                .contains(&sold_slot)
        );
        world
            .validate_supply_ledger()
            .expect("high tier ledger valid after growth");

        world
            .apply_pricebook(&low_book, &format!("{:064x}", 21 + cycle * 2))
            .expect("shrink back to scarce tier");
        assert_eq!(world.vault_stock_units(&stack_sku), low_stack_baseline - 1);
        assert_eq!(
            house_units_for_sku(world, &stack_sku),
            world.vault_stock_units(&stack_sku),
            "shrink retracts lazy house stock (cycle {cycle})"
        );
        assert_eq!(
            world.vault_stock_units(&unique_sku),
            low_unique_baseline - 1
        );
        assert_eq!(
            house_units_for_sku(world, &unique_sku),
            world.vault_stock_units(&unique_sku),
            "shrink retracts lazy unique offers (cycle {cycle})"
        );
        assert_eq!(
            u64::try_from(world.vault_available_offer_instances(&unique_sku).len()).unwrap_or(0),
            low_unique_baseline - 1
        );
        assert!(
            world
                .vault_virtual_sold_slots(&unique_sku)
                .contains(&sold_slot)
        );
        world
            .validate_supply_ledger()
            .expect("low tier ledger valid after shrink");
    }

    // Final growth must support a large checkout successfully (no stale
    // baseline cap and no phantom stock).
    world
        .apply_pricebook(&high_book, &"9".repeat(64))
        .expect("final growth");
    let large_qty = 100;
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("large quote");
    let large_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(large_qty),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(
            quote
                .sale_cents
                .saturating_mul(i64::try_from(large_qty).unwrap_or(i64::MAX)),
        ),
        accept_changed: false,
    };
    let preview = world
        .preview_checkout(&profile, &large_request)
        .expect("large preview");
    assert!(preview.all_available);
    world
        .execute_checkout(&profile, &large_request, world.world_time_ms)
        .expect("large checkout succeeds after tier growth");
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        high_stack_baseline - 1 - large_qty
    );
    assert_eq!(
        house_units_for_sku(world, &stack_sku),
        world.vault_stock_units(&stack_sku)
    );
    world
        .validate_supply_ledger()
        .expect("ledger valid after large sale");
}

#[test]
fn pricebook_reconcile_propagates_house_supply_errors_and_rolls_back() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(763);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    let low_book = pb_book(vec![pb_unavailable(&stack_name)]);
    let world = &mut fixture.world;
    world
        .apply_pricebook(&high_book, &"a".repeat(64))
        .expect("apply high");
    let high_baseline = SupplyTier::Abundant.effective_base_units(true, "stickers", 1_000, 0);
    assert_eq!(high_baseline, 8);
    assert_eq!(
        world
            .ensure_vault_house_supply(&stack_sku)
            .expect("materialize high"),
        high_baseline
    );
    assert_eq!(world.vault_stock_units(&stack_sku), high_baseline);
    // Corrupt the ledger house bucket so shrinking cannot retract baseline
    // supply; the reconcile error must propagate and roll back the whole
    // artifact application.
    let supply = world
        .supply_ledger
        .skus
        .get_mut(&stack_sku)
        .expect("ledger supply");
    supply.house_units = 0;
    let before = world.clone();
    let err = world
        .apply_pricebook(&low_book, &"b".repeat(64))
        .expect_err("reconcile failure must propagate");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)), "{err:?}");
    assert_eq!(
        *world, before,
        "failed apply_pricebook rolls back all state"
    );
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Abundant)
    );
    assert_eq!(world.vault_stock_units(&stack_sku), high_baseline);
}

#[test]
fn purchasable_stack_units_do_not_double_count_materialized_lazy_baseline() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(764);
    let stack_sku = fixture.stack_sku.clone();
    let profile = funded_profile(&mut fixture.world, "Purchasable Trader");
    let world = &mut fixture.world;
    let baseline = world.vault_stock_units(&stack_sku);
    assert_eq!(
        world.vault_purchasable_stock_units(&stack_sku),
        baseline,
        "unmaterialized virtual stack exposes its full deterministic stock"
    );
    let now = world.world_time_ms;
    world
        .create_vault_promo(
            &stack_sku,
            "scheduled",
            2_000,
            baseline + 10,
            now,
            now + 3_600_000,
        )
        .expect("promo");
    assert_eq!(
        world.vault_effective_promo_available_units(&stack_sku),
        Some(baseline)
    );
    assert_eq!(
        world
            .ensure_vault_house_supply(&stack_sku)
            .expect("materialize"),
        baseline
    );
    assert_eq!(world.vault_purchasable_stock_units(&stack_sku), baseline);
    assert_eq!(
        world.vault_effective_promo_available_units(&stack_sku),
        Some(baseline)
    );

    // Sell 2 concrete units into the house, then make the concrete stack
    // non-purchasable (collateral). Only the unlocked lazy baseline remains
    // purchasable; the concrete stack must not be double-counted as virtual.
    world
        .mint_stack(&profile, &stack_sku, 2, 200, "test_owned", None, None)
        .expect("player stack");
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&profile, &buyback, now + 1)
        .expect("stack buyback");
    assert_eq!(world.vault_stock_units(&stack_sku), baseline + 2);
    assert_eq!(
        world.vault_purchasable_stock_units(&stack_sku),
        baseline + 2
    );
    let concrete_stack_id = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.sku == stack_sku
                && stack.source == "vault_buyback"
                && stack.qty == 2
        })
        .map(|stack| stack.id.clone())
        .expect("concrete buyback stack");
    if let Some(stack) = world.inventory.stacks.get_mut(&concrete_stack_id) {
        stack.collateral_id = Some("credit".to_string());
    }
    assert_eq!(
        world.vault_purchasable_stock_units(&stack_sku),
        baseline,
        "collateralized concrete stock is not purchasable and lazy baseline is not double-counted"
    );
    assert_eq!(
        world.vault_effective_promo_available_units(&stack_sku),
        Some(baseline.min(baseline + 10))
    );
    world.validate_supply_ledger().expect("ledger valid");
}

#[test]
fn shop_trade_ledger_failure_rolls_back_materialization_and_trade() {
    use engine::exchange::{ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest};

    let mut fixture = synthetic_virtual_fixture_relaxed_caps(765);
    let stack_sku = fixture.stack_sku.clone();
    let profile = funded_profile(&mut fixture.world, "Shop Rollback");
    let world = &mut fixture.world;
    world
        .mint_stack(&profile, &stack_sku, 2, 200, "test_owned", None, None)
        .expect("player give stack");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: stack_sku.clone(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world
        .preview_shop_trade(&profile, &request)
        .expect("shop preview");
    assert!(
        preview.valid && preview.can_execute,
        "preview issues: {:?}",
        preview.issues
    );
    // Corrupt the player bucket so the give-stack ledger transfer fails after
    // lazy materialization planning/top-up starts.
    world
        .supply_ledger
        .skus
        .get_mut(&stack_sku)
        .expect("ledger supply")
        .player_units = 0;
    let before = world.clone();
    let err = world
        .execute_shop_trade(&profile, &request, world.world_time_ms)
        .expect_err("shop trade ledger failure");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)), "{err:?}");
    assert_eq!(
        *world, before,
        "failed shop trade rolls back materialization, top-up and give stacks"
    );
    assert_eq!(
        house_units_for_sku(world, &stack_sku),
        0,
        "no baseline house mint survives failed shop trade"
    );
}
