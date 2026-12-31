use engine::vault::{HOUSE_RETAIL_ACTOR, IntakeState, SupplyTier, sku_quote};
use engine::world::World;

use super::support::*;

#[test]
#[allow(clippy::too_many_lines)]
fn legacy_virtual_stack_sold_units_derived_once_on_hydration() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(755);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    let low_book = pb_book(vec![pb_unavailable(&stack_name)]);
    fixture
        .world
        .apply_pricebook(&high_book, &"a".repeat(64))
        .expect("apply high tier");
    let profile = funded_profile(&mut fixture.world, "Legacy Sold Units Trader");
    let _ = checkout_stack(&mut fixture.world, &profile, &stack_sku, 3);
    assert_eq!(fixture.world.vault_stock_units(&stack_sku), 5);
    assert_eq!(
        fixture.world.vault.skus[&stack_sku].virtual_sold_units,
        Some(3)
    );
    let mut snapshot = fixture
        .world
        .to_snapshot_value()
        .expect("snapshot with sold units");
    let state_object = snapshot["vault"]["skus"][&stack_sku]
        .as_object_mut()
        .expect("stack vault state object");
    assert_eq!(
        state_object.remove("virtual_sold_units"),
        Some(serde_json::Value::from(3))
    );
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode legacy snapshot");
    assert_eq!(decoded.vault.skus[&stack_sku].virtual_sold_units, None);
    decoded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate legacy snapshot");
    assert_eq!(
        decoded.vault.skus[&stack_sku].virtual_sold_units,
        Some(3),
        "legacy snapshot derives cumulative sold units once from stock/baseline"
    );
    let first_hydration = decoded.clone();
    decoded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate again");
    assert_eq!(
        decoded, first_hydration,
        "sold-unit derivation is idempotent on repeat hydration"
    );
    assert_eq!(
        decoded.to_snapshot_value().expect("reserialize")["vault"]["skus"][&stack_sku]["virtual_sold_units"],
        3
    );
    decoded
        .apply_pricebook(&low_book, &"b".repeat(64))
        .expect("shrink hydrated legacy world");
    assert_eq!(decoded.vault_stock_units(&stack_sku), 0);
    decoded
        .apply_pricebook(&high_book, &"c".repeat(64))
        .expect("grow hydrated legacy world");
    assert_eq!(
        decoded.vault_stock_units(&stack_sku),
        5,
        "derived sold units survive shrink/grow without reissuing stock"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_unrelated_apply_preserves_guarded_limited_intake_state() {
    // Reserve-warning Limited state.
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(756);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    fixture
        .world
        .apply_pricebook(&high_book, &"1".repeat(64))
        .expect("apply high tier");
    let world = &mut fixture.world;
    world.vault.house.treasury.reserve_cents = 8_000_000;
    let _ = world.refresh_vault_intake_sku(&stack_sku, world.world_time_ms);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited
    );
    let before_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(before_quote.intake_state, IntakeState::Limited);
    assert!(before_quote.tier_multiplier_bps < 10_000);
    let since = world.vault.skus[&stack_sku].state_since_ms;
    let unrelated = pb_book(vec![pb_live(&stack_name, 501, 1_001)]);
    world
        .apply_pricebook(&unrelated, &"2".repeat(64))
        .expect("apply unrelated artifact");
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited,
        "reserve-warning Limited state must not be upgraded by an unrelated apply"
    );
    let after_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(
        after_quote.tier_multiplier_bps,
        before_quote.tier_multiplier_bps
    );
    assert_eq!(world.vault.skus[&stack_sku].state_since_ms, since);

    // Category near-cap Limited state.
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(757);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    fixture
        .world
        .apply_pricebook(&high_book, &"3".repeat(64))
        .expect("apply high tier");
    let world = &mut fixture.world;
    let units = world.vault_category_cap_status("stickers").units;
    assert!(units > 0);
    let sticker_skus = u64::try_from(
        fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| sku.category == "stickers")
            .count(),
    )
    .expect("sticker sku count");
    let target = units.saturating_add((units / 100).max(1));
    let configured =
        (target.saturating_mul(82) + sticker_skus.saturating_sub(1)) / sticker_skus.max(1);
    if let Some(cap) = world.rules.vault.intake.category_caps.get_mut("stickers") {
        cap.max_units = configured.max(1);
    }
    let status = world.vault_category_cap_status("stickers");
    assert!(status.near_cap && !status.at_cap, "{status:?}");
    let _ = world.refresh_vault_intake_sku(&stack_sku, world.world_time_ms);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited,
        "near-cap category must make the state Limited"
    );
    let before_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(before_quote.intake_state, IntakeState::Limited);
    assert!(before_quote.tier_multiplier_bps < 10_000);
    let since = world.vault.skus[&stack_sku].state_since_ms;
    let unrelated = pb_book(vec![pb_live(&stack_name, 501, 1_001)]);
    world
        .apply_pricebook(&unrelated, &"4".repeat(64))
        .expect("apply unrelated artifact");
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited,
        "near-cap Limited state must not be upgraded by an unrelated apply"
    );
    let after_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(
        after_quote.tier_multiplier_bps,
        before_quote.tier_multiplier_bps
    );
    assert_eq!(world.vault.skus[&stack_sku].state_since_ms, since);
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_supply_tiers_keep_default_caps_headroom() {
    let mut fixture = synthetic_virtual_fixture(746);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    fixture
        .world
        .apply_pricebook(
            &pb_book(vec![
                pb_unavailable(&stack_name),
                pb_unavailable(&unique_name),
            ]),
            &"d".repeat(64),
        )
        .expect("apply finite tier book");
    let world = &fixture.world;
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        0,
        "tier-0 finite stock is zero"
    );
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        0,
        "tier-0 finite stock is zero"
    );
    assert_eq!(
        world.vault_target_units_micro(&stack_sku),
        1_000_000,
        "tier-0 target is one unit"
    );
    assert_eq!(world.vault_soft_cap_units(&stack_sku), 1);
    assert_eq!(world.vault_hard_cap_units(&stack_sku), 2);
    let statuses = world.vault_all_category_statuses();
    assert!(!statuses.is_empty());
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "PriceBook supply tiers must keep default virtual categories below cap: {statuses:?}"
    );
    assert!(
        statuses
            .values()
            .all(|status| status.max_units > status.units),
        "every category keeps unit headroom"
    );
    for category in ["stickers", "rifles"] {
        assert!(
            world.vault_category_supply_headroom_units(category, 100) > 0,
            "{category} keeps supply headroom"
        );
    }
    let quote = sku_quote(world, &stack_sku, None).expect("quote");
    assert!(quote.sale_cents > 0 && quote.stock_units == 0);
}

#[test]
fn pricebook_reconcile_does_not_resurrect_discontinued_container() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps_named_cases(790);
    let world = &mut fixture.world;
    let event = world
        .trigger_event_template("evt_case_discontinued", "test", T0)
        .expect("case discontinued");
    assert_eq!(event.targets.len(), 1);
    let sku = event.targets[0].clone();
    let fallback_baseline = world
        .vault_virtual_base_stock_for(&sku)
        .expect("fallback baseline");
    assert!(fallback_baseline <= 60);
    assert!(world.vault_discontinued_supply(&sku));
    assert_eq!(world.vault_stock_units(&sku), 0);
    assert_eq!(world.vault_purchasable_stock_units(&sku), 0);
    assert_eq!(world.vault_concrete_house_qty(&sku), 0);

    let name = sku_market_hash_name(&fixture.catalog, &sku);
    // Abundant (<$1 uncapped) baseline is 80, above the unmapped fallback
    // baseline range (10..=60); an old reconcile would resurrect 80-old units.
    let high_book = pb_book(vec![pb_live(&name, 501, 50)]);
    world
        .apply_pricebook(&high_book, &"f".repeat(64))
        .expect("apply raised baseline PriceBook");
    assert!(
        world.applied_supply_tier(&sku) == Some(SupplyTier::Abundant),
        "regression needs a higher baseline tier after rotation"
    );
    assert_eq!(
        world.vault_virtual_base_stock_for(&sku),
        Some(80),
        "raised baseline must exceed the old fallback baseline"
    );
    assert!(world.vault_discontinued_supply(&sku));
    assert_eq!(
        world.vault_stock_units(&sku),
        0,
        "discontinued container must not resurrect after PriceBook reconcile"
    );
    assert_eq!(world.vault_purchasable_stock_units(&sku), 0);
    assert_eq!(world.vault_concrete_house_qty(&sku), 0);
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.sku == sku
                && stack.qty > 0)
            .count(),
        0,
        "reconcile must not materialize house supply for a discontinued SKU"
    );
    assert_eq!(
        sku_quote(world, &sku, None)
            .expect("discontinued quote")
            .stock_units,
        0
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_price_only_rotation_uses_old_effective_reference_for_legacy_sold_units() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(781);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let low_price_book = pb_book(vec![pb_live(&stack_name, 501, 50)]);
    let high_price_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    fixture
        .world
        .apply_pricebook(&low_price_book, &"1".repeat(64))
        .expect("apply low-price abundant tier");
    let world = &mut fixture.world;
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Abundant)
    );
    assert_eq!(world.vault_stock_units(&stack_sku), 400);
    let profile = funded_profile(world, "Price Only Trader");
    let _ = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(world.vault_stock_units(&stack_sku), 397);
    assert_eq!(world.vault.skus[&stack_sku].virtual_sold_units, Some(3));
    // Simulate a legacy snapshot with a stock override but no persisted counter.
    world
        .vault
        .skus
        .get_mut(&stack_sku)
        .expect("materialized state")
        .virtual_sold_units = None;

    world
        .apply_pricebook(&high_price_book, &"2".repeat(64))
        .expect("apply high-price same tier");
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Abundant),
        "price-only rotation keeps the same supply tier"
    );
    assert_eq!(
        world.vault.skus[&stack_sku].virtual_sold_units,
        Some(3),
        "sold units derive from the old effective reference/baseline, not the new price cap"
    );
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        5,
        "new price-capped baseline 8 minus sold 3"
    );
    assert_eq!(world.vault_target_units_micro(&stack_sku), 9_000_000);
}

#[test]
fn nonpositive_and_missing_effective_references_use_clamped_uncapped_semantics() {
    let mut fixture = synthetic_virtual_fixture(783);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Abundant);
    world
        .market
        .supply_tiers
        .insert(unique_sku.clone(), SupplyTier::Abundant);

    for price in [0_i64, -500] {
        world
            .market
            .seeds
            .get_mut(&stack_sku)
            .expect("stack seed")
            .seed_price_cents = price;
        world
            .market
            .seeds
            .get_mut(&unique_sku)
            .expect("unique seed")
            .seed_price_cents = price;
        assert_eq!(
            world.vault_stock_units(&stack_sku),
            400,
            "non-positive price clamps to $0.01 (< $1 uncapped band)"
        );
        assert_eq!(world.vault_target_units_micro(&stack_sku), 401_000_000);
        assert_eq!(world.vault_stock_units(&unique_sku), 10);
        assert_eq!(world.vault_target_units_micro(&unique_sku), 11_000_000);
    }

    world.market.seeds.remove(stack_sku.as_str());
    world.market.seeds.remove(unique_sku.as_str());
    let stack_meta = world.catalog.sku(&stack_sku).expect("stack meta").clone();
    let stack_expected = SupplyTier::Abundant.effective_base_units(
        true,
        &stack_meta.category,
        stack_meta.seed_price_cents.max(1),
        world.catalog.sku_rarity_tier(&stack_meta),
    );
    assert_eq!(stack_expected, 400);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_expected);
    let unique_meta = world.catalog.sku(&unique_sku).expect("unique meta").clone();
    let unique_expected = SupplyTier::Abundant.effective_base_units(
        false,
        &unique_meta.category,
        unique_meta.seed_price_cents.max(1),
        world.catalog.sku_rarity_tier(&unique_meta),
    );
    assert_eq!(unique_expected, 10);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_expected);
}

#[test]
fn finite_or_scarce_predicate_covers_tier0_scarce_and_price_capped_supply() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(780);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;

    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Finite);
    assert!(world.vault_finite_supply(&stack_sku));
    assert!(world.vault_finite_or_scarce_supply(&stack_sku));
    assert_eq!(world.vault_stock_units(&stack_sku), 0);
    assert_eq!(world.vault_target_units_micro(&stack_sku), 1_000_000);
    assert_eq!(world.vault_soft_cap_units(&stack_sku), 1);
    assert_eq!(world.vault_hard_cap_units(&stack_sku), 2);

    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Scarce);
    assert!(!world.vault_finite_supply(&stack_sku));
    assert!(world.vault_finite_or_scarce_supply(&stack_sku));
    assert_eq!(world.vault_stock_units(&stack_sku), 8);

    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Abundant);
    assert!(!world.vault_finite_or_scarce_supply(&stack_sku));
    assert_eq!(world.vault_stock_units(&stack_sku), 400);

    // A price-capped abundant unique ($1,000+ -> 1 unit) is scarce even though
    // its listing-depth tier is Abundant.
    world
        .market
        .seeds
        .get_mut(&unique_sku)
        .expect("unique seed")
        .seed_price_cents = 100_000;
    world
        .market
        .supply_tiers
        .insert(unique_sku.clone(), SupplyTier::Abundant);
    assert_eq!(world.vault_stock_units(&unique_sku), 1);
    assert!(!world.vault_finite_supply(&unique_sku));
    assert!(world.vault_finite_or_scarce_supply(&unique_sku));
}
