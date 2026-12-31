use std::collections::BTreeSet;
use std::time::Instant;

use domain::catalog::parse_catalog;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    IntakeState, SupplyTier, instance_quote, sku_quote,
};
use engine::world::initialize_new_world;

use crate::common;

use super::support::*;

#[test]
fn concrete_hidden_stock_excluded_from_virtual_caps_while_denominator_is_full_catalog() {
    let data_dir = repository_data_dir();
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read full catalog");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    assert!(world.vault_virtual_stock_enabled());
    let sticker_skus = catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers")
        .count();
    assert_eq!(sticker_skus, 11_927);
    let souvenir = catalog
        .skus
        .iter()
        .find(|sku| sku.tags.iter().any(|tag| tag == "souvenir_only"))
        .expect("souvenir-only sticker SKU");
    let collectible = catalog
        .skus
        .iter()
        .find(|sku| sku.category == "collectibles")
        .expect("collectible SKU");
    let key = catalog
        .skus
        .iter()
        .find(|sku| sku.category == "keys")
        .expect("key SKU");
    let baseline = world.vault_all_category_statuses();
    let stickers_before = baseline["stickers"].clone();
    let collectibles_before = baseline["collectibles"].clone();
    let keys_before = baseline["keys"].clone();
    assert_eq!(
        stickers_before.max_units, 727_256,
        "sticker unit cap scales by the full 11,927-SKU catalog denominator / 82 curated baseline: 5,000 * 11,927 / 82"
    );
    assert_eq!(world.vault_stock_units(&souvenir.id), 0);
    assert_eq!(world.vault_stock_units(&collectible.id), 0);

    // Materialized concrete stock overrides on hidden SKUs must not contribute
    // to units/FVM, while category cap scaling keeps the full catalog count.
    world.vault.stock_units.insert(souvenir.id.clone(), 123_456);
    world
        .vault
        .stock_units
        .insert(collectible.id.clone(), 654_321);
    let after_hidden = world.vault_all_category_statuses();
    assert_eq!(after_hidden["stickers"].units, stickers_before.units);
    assert_eq!(
        after_hidden["stickers"].fvm_cents,
        stickers_before.fvm_cents
    );
    assert_eq!(
        after_hidden["stickers"].max_units, stickers_before.max_units,
        "hidden stock exclusion must not change the catalog SKU denominator"
    );
    assert_eq!(after_hidden["collectibles"].units, 0);
    assert_eq!(after_hidden["collectibles"].fvm_cents, 0);
    assert_eq!(
        after_hidden["collectibles"].max_units,
        collectibles_before.max_units
    );
    let sticker_cap = world.vault_category_cap_status("stickers");
    assert_eq!(sticker_cap.units, stickers_before.units);
    assert_eq!(sticker_cap.fvm_cents, stickers_before.fvm_cents);
    assert_eq!(sticker_cap.max_units, stickers_before.max_units);
    assert_eq!(world.vault_category_cap_status("collectibles").units, 0);

    // Keys stay retail-sellable and remain counted in category caps.
    let key_stock = world.vault_stock_units(&key.id);
    world
        .vault
        .stock_units
        .insert(key.id.clone(), key_stock.saturating_add(5));
    let after_key = world.vault_all_category_statuses();
    assert_eq!(
        after_key["keys"].units,
        keys_before.units.saturating_add(5),
        "keys stay counted in category caps"
    );
}

#[test]
fn full_catalog_virtual_stock_smoke() {
    let data_dir = repository_data_dir();
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read full catalog");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    assert_eq!(catalog.base_items.len(), 17_969);
    assert_eq!(catalog.skus.len(), 38_330);
    assert_eq!(catalog.containers.len(), 473);
    assert_eq!(catalog.categories.len(), 17);
    assert_eq!(catalog.collections.len(), 110);
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let started = Instant::now();
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let init_ms = started.elapsed().as_millis();
    assert!(world.vault_virtual_stock_enabled());
    assert!(world.vault.skus.len() < 128, "sparse vault states");
    assert!(
        world.vault.stock_units.len() < 128,
        "sparse stock overrides"
    );
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
    );
    let statuses = world.vault_all_category_statuses();
    assert_eq!(statuses.len(), 17);
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "full-catalog caps need headroom: {statuses:?}"
    );
    assert!(
        statuses
            .values()
            .all(|status| status.max_units > status.units)
    );
    let stickers_status = &statuses["stickers"];
    assert!(
        !stickers_status.at_cap,
        "sticker stock must stay below category caps: {stickers_status:?}"
    );
    assert_ne!(stickers_status.state, IntakeState::Full);
    assert_eq!(stickers_status.max_units, 727_256);
    assert_eq!(stickers_status.max_share_house_bps, 8_000);
    let unmapped_stickers: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| {
            sku.category == "stickers"
                && sku.market_hash_name.is_none()
                && world.is_sku_retail_sellable(&sku.id)
        })
        .collect();
    assert!(
        !unmapped_stickers.is_empty(),
        "full catalog has unmapped stickers"
    );
    for sku in &unmapped_stickers {
        assert_eq!(world.applied_supply_tier(&sku.id), None);
        let base = world
            .vault_virtual_base_stock_for(&sku.id)
            .expect("sellable sticker baseline");
        assert!(
            (1..=60).contains(&base),
            "unmapped sticker fallback stock {base} out of [1, 60]"
        );
        let target = i64::try_from(base + 1)
            .expect("target fits")
            .saturating_mul(1_000_000);
        assert_eq!(world.vault_stock_units(&sku.id), base);
        assert_eq!(world.vault_target_units_micro(&sku.id), target);
        assert_eq!(
            world.vault_effective_sku_state(&sku.id).target_units_micro,
            target
        );
        assert_eq!(
            world.vault_effective_intake_state(&sku.id),
            IntakeState::Open,
            "unmapped sticker {} must not be Full",
            sku.id
        );
    }
    let vanilla = catalog
        .skus
        .iter()
        .find(|sku| !sku.stackable && sku.wear.is_none())
        .expect("vanilla unique SKU");
    let vanilla_offers = world.vault_available_offer_instances(&vanilla.id);
    assert!(!vanilla_offers.is_empty());
    assert!(vanilla_offers.iter().all(|offer| offer.wear.is_none()));
    let vanilla_quote = sku_quote(&world, &vanilla.id, None).expect("vanilla quote");
    assert!(vanilla_quote.sale_cents > 0 && vanilla_quote.stock_units > 0);
    let equipment = catalog
        .skus
        .iter()
        .find(|sku| sku.category == "equipment")
        .expect("equipment SKU");
    assert!(
        !world
            .vault_available_offer_instances(&equipment.id)
            .is_empty()
    );
    let equipment_quote = sku_quote(&world, &equipment.id, None).expect("equipment quote");
    assert!(equipment_quote.sale_cents > 0 && equipment_quote.stock_units > 0);
    let encoded =
        serde_json::to_vec(&world.to_snapshot_value().expect("snapshot")).expect("encode snapshot");
    eprintln!(
        "full_catalog smoke: init_ms={init_ms} snapshot_bytes={} vault_skus={} stock_overrides={}",
        encoded.len(),
        world.vault.skus.len(),
        world.vault.stock_units.len()
    );
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "snapshot must stay below 32 MB, got {}",
        encoded.len()
    );
    // A profile and checkout still work on the full catalog.
    let profile = funded_profile(&mut world, "Full Smoke Trader");
    let stack_sku = ready_stackable_sku(&world, &catalog);
    let stack_before = world.vault_stock_units(&stack_sku);
    let _ = checkout_stack(&mut world, &profile, &stack_sku, 1);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_before - 1);
    // Sticker buyback stays accepted and visibly adds stock without marking
    // the category Full.
    let sticker_sku = unmapped_stickers[0].id.clone();
    world
        .mint_stack(&profile, &sticker_sku, 1, 100, "test_owned", None, None)
        .expect("player sticker stack");
    let sticker_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sticker_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let sticker_availability = world.vault_buyback_availability(&profile, &sticker_sku);
    assert!(
        sticker_availability.available,
        "sticker buyback should be available: {sticker_availability:?}"
    );
    let sticker_units_before = world.vault_category_cap_status("stickers").units;
    let sticker_stock_before = world.vault_stock_units(&sticker_sku);
    let sticker_preview = world
        .preview_buyback(&profile, &sticker_request)
        .expect("sticker buyback preview");
    assert!(sticker_preview.total_cents > 0);
    let sticker_sold = world
        .execute_buyback(&profile, &sticker_request, world.world_time_ms)
        .expect("sticker buyback executes");
    assert_eq!(sticker_sold.sold_stacks.len(), 1);
    assert_eq!(
        world.vault_stock_units(&sticker_sku),
        sticker_stock_before + 1
    );
    assert_eq!(
        world.vault_category_cap_status("stickers").units,
        sticker_units_before + 1
    );
    assert_ne!(world.vault_category_state("stickers"), IntakeState::Full);
}

#[test]
fn sticker_category_fallback_target_and_callers_stay_consistent() {
    let mut fixture = synthetic_virtual_fixture(770);
    let sku = fixture.stack_sku.clone();
    let meta = fixture.catalog.sku(&sku).expect("sticker meta").clone();
    assert_eq!(meta.category, "stickers");
    let world = &mut fixture.world;
    assert_eq!(world.applied_supply_tier(&sku), None);
    let base = world.vault_virtual_base_stock_for(&sku).expect("base");
    assert!(
        (10..=60).contains(&base),
        "fallback sticker base {base} outside [10, 60]"
    );
    let target = i64::try_from(base + 1)
        .expect("target fits")
        .saturating_mul(1_000_000);
    assert_eq!(world.vault_stock_units(&sku), base);
    assert_eq!(world.vault_target_units_micro(&sku), target);
    let state = world.vault_effective_sku_state(&sku);
    assert_eq!(state.target_units_micro, target);
    assert_eq!(state.intake_state, IntakeState::Open);
    assert_eq!(world.vault_effective_intake_state(&sku), IntakeState::Open);
    assert_eq!(world.desired_vault_target_micro(&sku), target);
    let soft =
        u64::try_from((engine::valuation::mul_div_sat(target, 13_000, 10_000) / 1_000_000).max(1))
            .expect("soft cap");
    let hard =
        u64::try_from((engine::valuation::mul_div_sat(target, 20_000, 10_000) / 1_000_000).max(1))
            .expect("hard cap");
    assert_eq!(world.vault_soft_cap_units(&sku), soft);
    assert_eq!(world.vault_hard_cap_units(&sku), hard);
    assert!(base < hard, "fallback stock must stay below hard cap");
    let book = world.indicative_book(&sku).expect("book").expect("enabled");
    assert_eq!(
        book.levels[0].qty, base,
        "indicative fallback uses the shared effective baseline"
    );

    let sticker_status = world.vault_category_cap_status("stickers");
    assert_eq!(sticker_status.max_share_house_bps, 8_000);
    assert!(!sticker_status.at_cap);
    assert_ne!(sticker_status.state, IntakeState::Full);

    // Mapped sticker tiers use the deeper sticker table and target base + 1.
    world
        .market
        .supply_tiers
        .insert(sku.clone(), SupplyTier::Abundant);
    let price = world.market.seeds[&sku].seed_price_cents;
    let abundant_expected = SupplyTier::Abundant.effective_base_units(true, "stickers", price, 0);
    assert_eq!(abundant_expected, 400);
    assert_eq!(world.vault_stock_units(&sku), abundant_expected);
    assert_eq!(
        world.vault_target_units_micro(&sku),
        i64::try_from(abundant_expected + 1)
            .expect("target fits")
            .saturating_mul(1_000_000)
    );
    assert_eq!(
        world
            .indicative_book(&sku)
            .expect("book")
            .expect("enabled")
            .levels[0]
            .qty,
        abundant_expected
    );
}

#[test]
fn sticker_category_fallback_baselines_stay_open_and_accept_buyback() {
    let mut fixture = synthetic_virtual_fixture(771);
    let profile = funded_profile(&mut fixture.world, "Sticker Baseline Trader");
    let world = &mut fixture.world;
    let sticker_catalog: Vec<_> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers" && world.is_sku_retail_sellable(&sku.id))
        .collect();
    assert!(sticker_catalog.len() > 1_000, "synthetic sticker catalog");
    for sku in &sticker_catalog {
        let base = world
            .vault_virtual_base_stock_for(&sku.id)
            .expect("sellable sticker base");
        assert!(
            (1..=60).contains(&base),
            "sticker {} fallback stock {base} outside [1, 60]",
            sku.id
        );
        let target = i64::try_from(base + 1)
            .expect("target fits")
            .saturating_mul(1_000_000);
        assert_eq!(
            world.vault_target_units_micro(&sku.id),
            target,
            "sticker {} fallback target must be baseline + 1",
            sku.id
        );
        let state = world.vault_effective_intake_state(&sku.id);
        assert_ne!(
            state,
            IntakeState::Full,
            "unmapped sticker {} must not start Full",
            sku.id
        );
    }
    let sku = fixture.stack_sku.clone();
    let status_before = world.vault_category_cap_status("stickers");
    assert_ne!(status_before.state, IntakeState::Full);
    assert!(!status_before.at_cap);
    world
        .mint_stack(&profile, &sku, 2, 200, "test_owned", None, None)
        .expect("player sticker stack");
    let availability = world.vault_buyback_availability(&profile, &sku);
    assert!(availability.available, "{availability:?}");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let preview = world.preview_buyback(&profile, &request).expect("preview");
    assert!(preview.total_cents > 0);
    let stock_before = world.vault_stock_units(&sku);
    world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect("sticker buyback executes");
    assert_eq!(world.vault_stock_units(&sku), stock_before + 2);
    assert_eq!(
        world.vault_category_cap_status("stickers").units,
        status_before.units + 2
    );
    assert_ne!(world.vault_category_state("stickers"), IntakeState::Full);
}

#[test]
fn curated_seed_stickers_use_category_aware_stock_and_target() {
    let (world, catalog) = common::market_world(T0);
    let stickers: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers" && world.is_sku_retail_sellable(&sku.id))
        .collect();
    assert!(!stickers.is_empty());
    for sku in &stickers {
        let baseline = world
            .vault_virtual_base_stock_for(&sku.id)
            .expect("curated sticker fallback baseline");
        assert!(
            (1..=60).contains(&baseline),
            "curated sticker {} baseline {baseline} outside [1, 60]",
            sku.id
        );
        let stock = world.vault_stock_units(&sku.id);
        assert!(
            (1..=60).contains(&stock),
            "curated sticker {} stock {stock} outside [1, 60]",
            sku.id
        );
        assert!(
            stock >= baseline,
            "campaign restocking may top up curated stock above fallback baseline"
        );
        let target = i64::try_from(baseline + 1)
            .expect("target fits")
            .saturating_mul(1_000_000);
        assert_eq!(world.vault_target_units_micro(&sku.id), target);
        assert_eq!(world.desired_vault_target_micro(&sku.id), target);
        assert_eq!(
            world.vault_effective_intake_state(&sku.id),
            IntakeState::Open
        );
    }
    let status = world.vault_category_cap_status("stickers");
    assert!(!status.at_cap);
    assert_ne!(status.state, IntakeState::Full);
}

#[test]
#[ignore = "manual exhaustive full-catalog verification; run with --ignored"]
fn full_catalog_virtual_stock_manual_verification() {
    let full_path = repository_data_dir().join("catalog.json");
    let catalog_text = std::fs::read_to_string(&full_path).expect("full catalog fixture");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&repository_data_dir());
    let started = Instant::now();
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let init_ms = started.elapsed().as_millis();
    assert!(catalog.skus.len() >= 38_000, "full catalog SKU count");
    assert!(world.vault_virtual_stock_enabled());
    assert!(
        world.vault.skus.len() < 128,
        "sparse per-SKU vault state at init: {}",
        world.vault.skus.len()
    );
    assert!(
        world.vault.stock_units.len() < 128,
        "sparse stock overrides at init: {}",
        world.vault.stock_units.len()
    );
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
    );
    assert!(
        !world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
    );
    let statuses = world.vault_all_category_statuses();
    assert!(
        !statuses
            .values()
            .all(|status| status.at_cap || status.state == IntakeState::Full),
        "full-catalog default config must not start every category FULL/at-cap"
    );
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "full-catalog default caps should leave category headroom: {statuses:?}"
    );
    assert!(
        statuses
            .values()
            .all(|status| status.max_units > status.units),
        "full-catalog default caps leave unit headroom"
    );
    assert!(
        world.vault_category_supply_headroom_units("stickers", 100) > 0,
        "default full-catalog stickers category has supply room"
    );
    let mut missing_stock = 0usize;
    let mut missing_offers = 0usize;
    let mut vanilla_count = 0usize;
    let mut equipment_count = 0usize;
    let mut equipment_sku = None;
    let mut vanilla_sku = None;
    for sku in &catalog.skus {
        if world.vault_stock_units(&sku.id) == 0 {
            missing_stock += 1;
        }
        if sku.category == "equipment" || sku.category == "Equipment" {
            equipment_count += 1;
            equipment_sku.get_or_insert_with(|| sku.id.clone());
        }
        if !sku.stackable {
            let offers = world.vault_available_offer_instances(&sku.id);
            if offers.is_empty() {
                missing_offers += 1;
            } else if offers.iter().any(|offer| offer.wear.is_none()) {
                vanilla_count += 1;
                vanilla_sku.get_or_insert_with(|| sku.id.clone());
            }
        }
    }
    assert_eq!(missing_stock, 0, "every SKU has virtual stock");
    assert_eq!(
        missing_offers, 0,
        "every unique SKU has concrete virtual offers"
    );
    assert!(vanilla_count > 0, "optional-wear vanilla uniques covered");
    assert!(equipment_count > 0, "Equipment category covered");
    for sku in [equipment_sku, vanilla_sku].into_iter().flatten() {
        let quote = sku_quote(&world, &sku, None).expect("edge SKU quote");
        assert!(quote.sale_cents > 0 && quote.stock_units > 0);
    }
    let snapshot_value = world.to_snapshot_value().expect("snapshot");
    let encoded = serde_json::to_vec(&snapshot_value).expect("encode snapshot");
    eprintln!(
        "full_catalog perf: init_ms={init_ms} snapshot_bytes={} vault_skus={} stock_overrides={} vanilla_uniques={} equipment_skus={}",
        encoded.len(),
        world.vault.skus.len(),
        world.vault.stock_units.len(),
        vanilla_count,
        equipment_count,
    );
    assert!(encoded.len() < 32 * 1024 * 1024, "snapshot under 32 MB");
    let profile = funded_profile(&mut world, "Full Catalog Tester");
    let stack_sku = ready_stackable_sku(&world, &catalog);
    let stack_before = world.vault_stock_units(&stack_sku);
    let unique_sku = catalog
        .skus
        .iter()
        .find(|sku| !sku.stackable && !world.vault_available_offer_instances(&sku.id).is_empty())
        .map(|sku| sku.id.clone())
        .expect("full catalog unique SKU");
    let unique_before = world.vault_stock_units(&unique_sku);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let offer_quote = instance_quote(&world, &offer, Some(&profile)).expect("offer quote");
    let offer_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(offer_quote.sale_cents),
        }],
        expected_total_cents: Some(offer_quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &offer_request, world.world_time_ms)
        .expect("full catalog unique checkout");
    assert_eq!(bought.purchased_instances.len(), 1);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_before - 1);
    assert!(world.instance(&bought.purchased_instances[0]).is_some());
    let tick_ms = world.rules.tick_ms.max(1);
    let tick_started = Instant::now();
    let catchup = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    let tick_ms = tick_started.elapsed().as_millis();
    assert!(catchup.ticks >= 1, "full catalog tick/catch-up ran");
    let _ = checkout_stack(&mut world, &profile, &stack_sku, 1);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_before - 1);
    // Default full-catalog config accepts a normal buyback after init.
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let unique_id = bought.purchased_instances[0].clone();
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(unique_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let availability = world.vault_buyback_availability(&profile, &unique_sku);
    assert!(
        availability.available,
        "full catalog default buyback availability: {availability:?}"
    );
    let buyback_preview = world
        .preview_buyback(&profile, &buyback_request)
        .expect("full catalog buyback preview");
    assert!(buyback_preview.total_cents > 0);
    let sold = world
        .execute_buyback(&profile, &buyback_request, world.world_time_ms)
        .expect("full catalog buyback executes");
    assert_eq!(sold.sold_instances.len(), 1);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_before);
    eprintln!(
        "full_catalog caps: categories={} at_cap={} full={} stickers_units={} stickers_max={}",
        statuses.len(),
        statuses.values().filter(|status| status.at_cap).count(),
        statuses
            .values()
            .filter(|status| status.state == IntakeState::Full)
            .count(),
        world.vault_category_cap_status("stickers").units,
        world.vault_category_cap_status("stickers").max_units,
    );
    let reset_started = Instant::now();
    let reset_world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world resets");
    let reset_ms = reset_started.elapsed().as_millis();
    let reset_bytes = serde_json::to_vec(&reset_world.to_snapshot_value().expect("reset snapshot"))
        .expect("encode reset snapshot")
        .len();
    assert!(reset_bytes < 32 * 1024 * 1024);
    assert!(reset_world.vault.stock_units.is_empty());
    eprintln!(
        "full_catalog perf: catchup_tick_ms={tick_ms} tick_count={} concrete_house_stacks={} concrete_house_instances={} reset_ms={reset_ms} reset_snapshot_bytes={reset_bytes}",
        catchup.ticks,
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
            .count(),
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
            .count(),
    );
}

#[test]
fn full_catalog_pricebook_supply_scale_caps_and_category_examples() {
    let data_dir = repository_data_dir();
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read full catalog");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let pricebook_text =
        std::fs::read_to_string(data_dir.join("pricebook.json")).expect("read pricebook");
    let book = domain::pricebook::parse_pricebook(&pricebook_text).expect("pricebook parses");
    world
        .apply_pricebook(
            &book,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .expect("apply pricebook");

    let mut total_units = 0_u64;
    let mut total_fvm_cents = 0_i64;
    let mut sticker_units = 0_u64;
    let mut sticker_fvm_cents = 0_i64;
    let mut high_price_high_stock = 0_usize;
    let mut verified_categories = BTreeSet::new();
    for sku in &catalog.skus {
        if !world.is_sku_retail_sellable(&sku.id) {
            continue;
        }
        let meta = world.catalog.sku(&sku.id).expect("catalog meta");
        let price_cents = world
            .market
            .seeds
            .get(&sku.id)
            .map_or(sku.seed_price_cents.max(1), |seed| {
                seed.seed_price_cents.max(1)
            });
        let rarity_tier = world.catalog.sku_rarity_tier(meta);
        let tier = world.vault_supply_tier(&sku.id);
        let expected = match tier {
            Some(tier) => {
                tier.effective_base_units(meta.stackable, &meta.category, price_cents, rarity_tier)
            }
            None => world
                .vault_virtual_base_stock_for(&sku.id)
                .expect("fallback baseline"),
        };
        let stock = world.vault_stock_units(&sku.id);
        assert_eq!(
            stock, expected,
            "stock for {} ({} tier {tier:?}) must match shared effective model",
            sku.id, meta.category
        );
        let expected_target = if expected == 0 { 1 } else { expected + 1 };
        assert_eq!(
            world.vault_target_units_micro(&sku.id),
            i64::try_from(expected_target)
                .expect("target fits")
                .saturating_mul(1_000_000),
            "target for {} is max(1, effective + 1)",
            sku.id
        );
        if stock > 0 {
            verified_categories.insert(meta.category.clone());
        }
        let fvm = i64::try_from(stock)
            .unwrap_or(i64::MAX)
            .saturating_mul(price_cents);
        total_units = total_units.saturating_add(stock);
        total_fvm_cents = total_fvm_cents.saturating_add(fvm);
        if meta.category == "stickers" {
            sticker_units = sticker_units.saturating_add(stock);
            sticker_fvm_cents = sticker_fvm_cents.saturating_add(fvm);
        }
        if price_cents >= 100_000 && stock >= 100 {
            high_price_high_stock += 1;
        }
    }
    assert!(
        (450_000..=475_000).contains(&total_units),
        "total price-aware stock scale: {total_units}"
    );
    assert!(
        (450_000_000..=520_000_000).contains(&total_fvm_cents),
        "total price-aware stock FVM cents: {total_fvm_cents}"
    );
    assert!(
        (300_000..=340_000).contains(&sticker_units),
        "sticker stock scale: {sticker_units}"
    );
    assert!(
        (100_000_000..=120_000_000).contains(&sticker_fvm_cents),
        "sticker stock FVM cents: {sticker_fvm_cents}"
    );
    assert_eq!(
        high_price_high_stock, 0,
        "no >=$1,000 SKU may hold >=100 units"
    );
    for category in [
        "agents",
        "charms",
        "keys",
        "music_kits",
        "patches",
        "pins",
        "graffiti",
        "knives",
        "gloves",
        "equipment",
    ] {
        assert!(
            verified_categories.contains(category),
            "expected retail category {category} to have priced stock"
        );
    }

    // Research/owner examples end to end.
    let vox = "sticker-80_stack";
    assert_eq!(world.vault_stock_units(vox), 1);
    assert_eq!(world.vault_target_units_micro(vox), 2_000_000);
    assert_eq!(world.vault_soft_cap_units(vox), 2);
    assert_eq!(world.vault_hard_cap_units(vox), 4);
    let capsule = "crate-4273_stack";
    assert_eq!(world.vault_stock_units(capsule), 1);
    assert_eq!(world.vault_target_units_micro(capsule), 2_000_000);
    let dragon_lore = "skin-4f8d99d09ded_fn_normal";
    assert_eq!(world.vault_stock_units(dragon_lore), 1);
    assert_eq!(world.vault_target_units_micro(dragon_lore), 2_000_000);

    let by_display = |name: &str| {
        catalog
            .skus
            .iter()
            .find(|sku| sku.display_name == name)
            .unwrap_or_else(|| panic!("catalog SKU {name}"))
            .id
            .as_str()
    };
    let agent = by_display("'Blueberries' Buckshot | NSWC SEAL");
    assert_eq!(world.vault_stock_units(agent), 8);
    assert_eq!(world.vault_target_units_micro(agent), 9_000_000);
    let kilowatt = by_display("Kilowatt Case");
    assert_eq!(world.vault_stock_units(kilowatt), 80);
    assert_eq!(world.vault_target_units_micro(kilowatt), 81_000_000);
    let cheap_sticker = by_display("Sticker | ANNIHILATION | Paris 2023");
    assert_eq!(world.vault_stock_units(cheap_sticker), 400);
    assert_eq!(world.vault_target_units_micro(cheap_sticker), 401_000_000);

    // All ten limited/unmapped containers stay in catalog/tradability/Vault
    // listing with deterministic single-unit finite supply and no promos.
    let limited_skus = [
        "crate-4600_stack",
        "crate-4614_stack",
        "crate-4719_stack",
        "crate-4729_stack",
        "crate-4779_stack",
        "crate-4783_stack",
        "crate-4795_stack",
        "crate-4871_stack",
        "crate-4872_stack",
        "crate-5124_highlight_stack",
    ];
    for sku_id in limited_skus {
        assert!(
            catalog.skus.iter().any(|sku| sku.id == sku_id),
            "limited container {sku_id} missing from catalog"
        );
        assert!(world.vault_limited_supply(sku_id));
        assert!(world.vault_finite_supply(sku_id));
        assert!(world.vault_finite_or_scarce_supply(sku_id));
        assert_eq!(world.applied_supply_tier(sku_id), None);
        assert_eq!(world.vault_stock_units(sku_id), 1);
        assert_eq!(world.vault_target_units_micro(sku_id), 2_000_000);
        assert_eq!(world.vault_soft_cap_units(sku_id), 2);
        assert_eq!(world.vault_hard_cap_units(sku_id), 4);
        assert!(world.is_sku_tradable(sku_id));
        assert!(world.is_sku_retail_sellable(sku_id));
        assert_eq!(world.vault_purchasable_stock_units(sku_id), 1);
        let quote = sku_quote(&world, sku_id, None).expect("limited quote");
        assert_eq!(quote.stock_units, 1);
        assert!(quote.sale_cents > 0);
        assert!(
            world
                .create_vault_promo(sku_id, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
                .is_err()
        );
    }
    let limited_in_catalog = catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "cases_capsules" && world.vault_limited_supply(&sku.id))
        .count();
    assert_eq!(
        limited_in_catalog, 10,
        "only the ten unmapped/limited containers are classified limited"
    );
    assert!(
        world
            .vault_clearance_candidates()
            .iter()
            .all(|candidate| !limited_skus.contains(&candidate.sku.as_str()))
    );
}
