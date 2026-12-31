use std::collections::BTreeSet;

use engine::vault::{BuybackLineRequest, BuybackRequest, IntakeState, sku_quote};

use crate::common;

use super::support::*;

#[test]
fn virtual_category_caps_and_buyback_guards_match_tracked_supply() {
    let mut fixture = synthetic_virtual_fixture_with_config(735, |content| {
        let stickers = content
            .config
            .vault
            .intake
            .category_caps
            .get_mut("stickers")
            .expect("stickers cap");
        stickers.max_units = 1_000;
        stickers.max_fvm_cents = 100_000;
        let rifles = content
            .config
            .vault
            .intake
            .category_caps
            .get_mut("rifles")
            .expect("rifles cap");
        rifles.max_units = 1_000;
        rifles.max_fvm_cents = 500_000;
    });
    let world = &mut fixture.world;
    let stickers = "stickers";
    // Virtual baseline stock tracks current market FVM for materialized SKUs
    // and the catalog seed valuation for untouched virtual SKUs; `sku_fvm_cents`
    // intentionally returns a live derived quote for all SKUs instead.
    let tracked_unit_fvm = |sku: &domain::catalog::Sku| -> i64 {
        world
            .market
            .skus
            .get(&sku.id)
            .map_or(sku.seed_price_cents.max(1), |state| state.fvm_cents.max(1))
    };
    let expected_units: u64 = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == stickers)
        .map(|sku| world.vault_stock_units(&sku.id))
        .sum();
    let expected_fvm: i64 = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == stickers)
        .map(|sku| {
            i64::try_from(world.vault_stock_units(&sku.id))
                .unwrap_or(i64::MAX)
                .saturating_mul(tracked_unit_fvm(sku))
        })
        .fold(0i64, i64::saturating_add);
    let total_tracked_fvm: i64 = fixture
        .catalog
        .skus
        .iter()
        .map(|sku| {
            i64::try_from(world.vault_stock_units(&sku.id))
                .unwrap_or(i64::MAX)
                .saturating_mul(tracked_unit_fvm(sku))
        })
        .fold(0i64, i64::saturating_add);
    let sticker_skus = u64::try_from(
        fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| sku.category == stickers)
            .count(),
    )
    .expect("sticker sku count");
    let status = world.vault_category_cap_status(stickers);
    assert_eq!(status.units, expected_units);
    assert_eq!(status.fvm_cents, expected_fvm);
    assert_eq!(
        status.max_units,
        1_000 * sticker_skus / 82,
        "configured virtual cap scales with sticker SKU count"
    );
    assert_eq!(
        status.max_fvm_cents,
        100_000 * i64::try_from(sticker_skus).expect("sku count") / 82
    );
    let house_capital = world
        .vault
        .house
        .treasury
        .reserve_cents
        .max(0)
        .saturating_add(total_tracked_fvm)
        .max(1);
    assert_eq!(
        status.capital_share_bps,
        engine::valuation::mul_div_sat(expected_fvm.max(0), 10_000, house_capital)
    );
    assert!(
        status.at_cap,
        "virtual baseline stock must count toward caps"
    );
    assert_eq!(status.state, IntakeState::Full);
    assert_eq!(
        world.vault_category_supply_headroom_units(stickers, 100),
        0,
        "at-cap virtual category has no supply headroom"
    );
    // Buyback guard parity: an Open SKU in a Full category is still blocked.
    let profile = funded_profile(world, "Virtual Guard");
    let all_statuses = world.vault_all_category_statuses();
    let cap_sku = fixture
        .catalog
        .skus
        .iter()
        .find(|sku| {
            !sku.stackable
                && all_statuses
                    .get(&sku.category)
                    .is_some_and(|status| status.at_cap)
                && world.vault_effective_intake_state(&sku.id) == IntakeState::Open
        })
        .cloned()
        .expect("open unique in at-cap category");
    let instance_id = world
        .mint_instance(
            &profile,
            &cap_sku.id,
            100_000,
            cap_sku.wear.clone(),
            cap_sku.edition.clone(),
            1_000,
            "test_owned",
            None,
            None,
        )
        .expect("mint player instance");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let err = world
        .preview_buyback(&profile, &request)
        .expect_err("at-cap virtual category rejects buyback");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    let err = world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect_err("at-cap virtual category rejects buyback execution");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before,
        "rejected capped buyback must not change player balance"
    );
}

#[test]
fn virtual_untouched_sku_buyback_materializes_pressure_state_and_moves_quotes() {
    let mut fixture = synthetic_virtual_fixture(742);
    let profile = funded_profile(&mut fixture.world, "Virtual Pressure");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let world = &mut fixture.world;
    assert!(
        !world.vault.skus.contains_key(&stack_sku),
        "fixture SKU should be untouched before buyback"
    );
    let base = sku_quote(world, &stack_sku, Some(&profile)).expect("base quote");
    let base_sale = base.sale_cents;
    let base_buyback = base.buyback_cents.expect("base buyback");
    world
        .mint_stack(&profile, &stack_sku, 1, 100, "test_owned", None, None)
        .expect("owned stack");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect("virtual buyback");
    let state = world
        .vault
        .skus
        .get(&stack_sku)
        .expect("buyback materialized state for untouched virtual SKU");
    assert_eq!(state.buyback_pressure_bps, 300);
    let after = sku_quote(world, &stack_sku, Some(&profile)).expect("after quote");
    assert!(after.sale_cents < base_sale);
    assert!(
        after
            .buyback_cents
            .is_some_and(|quote| quote < base_buyback)
    );
}

#[test]
fn virtual_default_caps_leave_buyback_headroom_and_curated_stays_unscaled() {
    let mut fixture = synthetic_virtual_fixture(738);
    let statuses = fixture.world.vault_all_category_statuses();
    assert!(!statuses.is_empty());
    assert!(
        !statuses
            .values()
            .all(|status| status.at_cap || status.state == IntakeState::Full),
        "default virtual catalog must not start every category FULL/at-cap"
    );
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "default virtual caps should leave headroom for every category: {statuses:?}"
    );
    let stickers = statuses.get("stickers").expect("stickers status");
    assert!(stickers.max_units > stickers.units);
    assert!(
        fixture
            .world
            .vault_category_supply_headroom_units("stickers", 100)
            > 0
    );

    let profile = funded_profile(&mut fixture.world, "Virtual Default Trader");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let world = &mut fixture.world;
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let units_before_checkout = world.vault_category_cap_status(&category).units;
    let _ = checkout_stack(world, &profile, &stack_sku, 2);
    assert_eq!(
        world.vault_category_cap_status(&category).units,
        units_before_checkout - 2
    );
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(
        availability.available,
        "default virtual buyback should be available: {availability:?}"
    );
    let preview = world
        .preview_buyback(&profile, &buyback)
        .expect("default virtual buyback preview");
    assert!(preview.total_cents > 0);
    let units_before_buyback = world.vault_category_cap_status(&category).units;
    let sold = world
        .execute_buyback(&profile, &buyback, world.world_time_ms)
        .expect("default virtual buyback executes");
    assert_eq!(sold.sold_stacks.len(), 1);
    assert_eq!(
        world.vault_category_cap_status(&category).units,
        units_before_buyback + 1
    );
    assert!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents
            < initial_balance,
        "buyback round-trip cannot create free money"
    );

    // Curated catalog (<6000 SKUs) keeps configured caps verbatim.
    let (curated, _) = common::market_world(T0);
    assert!(!curated.vault_virtual_stock_enabled());
    let configured = curated
        .rules
        .vault
        .intake
        .category_caps
        .get("stickers")
        .expect("curated stickers cap")
        .clone();
    let curated_status = curated.vault_category_cap_status("stickers");
    assert_eq!(curated_status.max_units, configured.max_units);
    assert_eq!(curated_status.max_fvm_cents, configured.max_fvm_cents);
    assert_eq!(
        curated_status.max_share_house_bps,
        i64::try_from(configured.max_share_house_bps).unwrap_or(1_500)
    );
}

#[test]
fn virtual_default_caps_reject_buyback_once_category_is_full() {
    let mut fixture = synthetic_virtual_fixture(740);
    let profile = funded_profile(&mut fixture.world, "Virtual Cap Guard");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let world = &mut fixture.world;
    let before = world.vault_category_cap_status(&category);
    assert!(
        !before.at_cap,
        "default caps start with headroom for {category}"
    );
    let filler_sku = fixture
        .catalog
        .skus
        .iter()
        .find(|sku| sku.category == category && sku.id != stack_sku)
        .expect("filler SKU in same category")
        .id
        .clone();
    world.vault.stock_units.insert(filler_sku, before.max_units);
    let capped = world.vault_category_cap_status(&category);
    assert!(capped.at_cap, "category reaches cap after stock fill");
    let _ = world
        .mint_stack(&profile, &stack_sku, 1, 100, "test_owned", None, None)
        .expect("player stack");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(!availability.available);
    assert_eq!(availability.reason.as_deref(), Some("vault_intake_full"));
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let units_before = world.vault_category_cap_status(&category).units;
    let stock_before = world.vault_stock_units(&stack_sku);
    let err = world
        .preview_buyback(&profile, &request)
        .expect_err("default at-cap category rejects preview");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    let err = world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect_err("default at-cap category rejects execution");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before,
        "rejected default capped buyback must not change balance"
    );
    assert_eq!(
        world.vault_category_cap_status(&category).units,
        units_before
    );
    assert_eq!(world.vault_stock_units(&stack_sku), stock_before);
}

#[test]
fn virtual_scaled_share_cap_still_rejects_buyback_when_hit() {
    let mut fixture = synthetic_virtual_fixture_with_config(741, |content| {
        for cap in content.config.vault.intake.category_caps.values_mut() {
            cap.max_units = u64::MAX / 4;
            cap.max_fvm_cents = i64::MAX / 4;
        }
    });
    let profile = funded_profile(&mut fixture.world, "Virtual Share Guard");
    let category = "heavy";
    let sku_ids: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == category)
        .map(|sku| sku.id.clone())
        .collect();
    assert!(sku_ids.len() >= 2, "need filler and target heavy SKUs");
    let target_sku = sku_ids
        .iter()
        .find(|sku| fixture.world.vault_effective_intake_state(sku) == IntakeState::Open)
        .cloned()
        .expect("open target heavy SKU");
    let filler_sku = sku_ids
        .iter()
        .find(|sku| **sku != target_sku)
        .cloned()
        .expect("filler heavy SKU");
    let target_meta = fixture
        .catalog
        .sku(&target_sku)
        .expect("target meta")
        .clone();
    let world = &mut fixture.world;
    assert_eq!(
        world.vault_effective_intake_state(&target_sku),
        IntakeState::Open
    );
    let initial = world.vault_category_cap_status(category);
    assert!(!initial.at_cap);
    assert_eq!(
        initial.max_share_house_bps, 1_500,
        "heavy keeps its configured scaled share cap"
    );
    assert!(initial.max_share_house_bps < 10_000);
    let unit_fvm = world.sku_fvm_cents(&filler_sku).max(1);
    let share_headroom = world.vault_category_supply_headroom_units(category, unit_fvm);
    assert!(share_headroom > 0);
    world.vault_adjust_stock(
        &filler_sku,
        i64::try_from(share_headroom.saturating_add(1)).expect("share headroom fits i64"),
    );
    let hit = world.vault_category_cap_status(category);
    assert!(hit.at_cap, "heavy category hits active share cap: {hit:?}");
    assert_eq!(hit.state, IntakeState::Full);
    assert!(hit.units < hit.max_units, "unit cap not hit");
    assert!(hit.fvm_cents < hit.max_fvm_cents, "FVM cap not hit");
    assert!(
        hit.capital_share_bps >= hit.max_share_house_bps,
        "share cap hit: {hit:?}"
    );
    assert!(
        hit.max_share_house_bps < 10_000,
        "active below 100% ceiling"
    );
    let availability = world.vault_buyback_availability(&profile, &target_sku);
    assert!(!availability.available);
    assert_eq!(availability.reason.as_deref(), Some("vault_intake_full"));
    let instance_id = world
        .mint_instance(
            &profile,
            &target_sku,
            100_000,
            target_meta.wear.clone(),
            target_meta.edition.clone(),
            1_000,
            "test_owned",
            None,
            None,
        )
        .expect("player unique instance");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let units_before = world.vault_category_cap_status(category).units;
    let stock_before = world.vault_stock_units(&target_sku);
    let err = world
        .preview_buyback(&profile, &request)
        .expect_err("share-capped category rejects preview");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    let err = world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect_err("share-capped category rejects execution");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before,
        "rejected share-capped buyback must not change balance"
    );
    assert_eq!(
        world.vault_category_cap_status(category).units,
        units_before
    );
    assert_eq!(world.vault_stock_units(&target_sku), stock_before);
}

#[test]
fn virtual_all_full_category_becomes_full_without_cap_hit() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(736);
    let world = &mut fixture.world;
    let category = "stickers";
    let skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == category)
        .map(|sku| sku.id.clone())
        .collect();
    assert!(!skus.is_empty());
    for sku in &skus {
        let hard = world.vault_hard_cap_units(sku).max(1);
        world.vault.stock_units.insert(sku.clone(), hard);
        world.vault_ensure_sku_state(sku).intake_state = IntakeState::Full;
    }
    let status = world.vault_category_cap_status(category);
    assert!(!status.at_cap, "relaxed caps should not be hit");
    assert_eq!(
        status.state,
        IntakeState::Full,
        "all-Full SKUs aggregate category Full"
    );
}

#[test]
fn virtual_clearance_candidates_are_bounded_and_virtual_aware() {
    let mut fixture = synthetic_virtual_fixture(737);
    let world = &mut fixture.world;
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    assert!(
        world.vault_clearance_candidates().is_empty(),
        "fresh virtual stock starts at effective baseline below target, so no SKU is overstocked"
    );
    let overstocked_sku = ready_stackable_sku(world, &fixture.catalog);
    let soft = world.vault_soft_cap_units(&overstocked_sku);
    let current = world.vault_stock_units(&overstocked_sku);
    let delta = soft.saturating_add(1).saturating_sub(current).max(1);
    world.vault_adjust_stock(
        &overstocked_sku,
        i64::try_from(delta).expect("delta fits i64"),
    );
    let candidates = world.vault_clearance_candidates();
    assert!(!candidates.is_empty());
    assert!(
        candidates.len() <= 512,
        "virtual clearance candidates are bounded: {}",
        candidates.len()
    );
    for candidate in &candidates {
        assert!(
            candidate.stock_units > 0,
            "no zero-stock virtual candidates"
        );
        assert_eq!(
            candidate.stock_units,
            world.vault_stock_units(&candidate.sku)
        );
    }
    let untouched_open_unique = {
        let mut list: Vec<&str> = fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| {
                !sku.stackable
                    && world.vault_effective_intake_state(&sku.id) == IntakeState::Open
                    && world.vault_stock_units(&sku.id) > 0
            })
            .map(|sku| sku.id.as_str())
            .collect();
        list.sort_unstable();
        list.remove(0)
    };
    assert!(
        candidates
            .iter()
            .all(|candidate| candidate.sku != untouched_open_unique),
        "untouched open unique is not flooded as a no-sales clearance candidate"
    );
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.sku == overstocked_sku),
        "overstocked virtual SKU is a clearance candidate"
    );
    let promo = world
        .refresh_vault_promos_tick()
        .expect("virtual clearance promo created from candidate");
    assert_eq!(promo.kind, "clearance");
    assert_eq!(promo.sku, overstocked_sku);
    assert!(promo.qty_limit > 0);
    assert!(world.vault_stock_units(&promo.sku) > 0);
}

#[test]
fn virtual_clearance_scan_skips_active_promo_cooldown_candidates() {
    let mut fixture = synthetic_virtual_fixture(739);
    let world = &mut fixture.world;
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    let now = world.world_time_ms;
    let mut stackables: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.stackable)
        .map(|sku| sku.id.clone())
        .collect();
    stackables.sort();
    assert!(
        stackables.len() >= 700,
        "enough stackables for cooldown cap"
    );
    let mut cooled = BTreeSet::new();
    for (index, sku) in stackables.iter().take(700).enumerate() {
        world.vault.stock_units.insert(sku.clone(), 1_000);
        if index < 512 {
            world.vault_ensure_sku_state(sku).last_promo_at_ms = Some(now);
            cooled.insert(sku.clone());
        }
    }
    let candidates = world.vault_clearance_candidates();
    assert!(candidates.len() <= 512);
    assert!(
        !candidates.is_empty(),
        "eligible candidates after the 512-candidate limit must not be hidden"
    );
    assert!(
        candidates
            .iter()
            .all(|candidate| !cooled.contains(&candidate.sku)),
        "virtual clearance scan returned a candidate still in promo cooldown"
    );
    let promo = world
        .refresh_vault_promos_tick()
        .expect("cooldown-aware clearance candidate creates promo");
    assert_eq!(promo.kind, "clearance");
    assert!(!cooled.contains(&promo.sku));
}
