use std::collections::BTreeSet;

use domain::enums::LockKind;
use domain::pricebook::PriceBookEntry;
use engine::vault::{HOUSE_RETAIL_ACTOR, SupplyTier, sku_quote};

use super::support::*;

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_finite_tier_rejects_boom_and_event_supply_restock() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(747);
    let mut sticker_names = BTreeSet::new();
    let mut sticker_skus = Vec::new();
    for sku in &fixture.catalog.skus {
        if sku.category == "stickers"
            && let Some(name) = &sku.market_hash_name
            && sticker_names.insert(name.clone())
        {
            sticker_skus.push(sku.id.clone());
        }
    }
    assert!(!sticker_names.is_empty());
    let entries: Vec<PriceBookEntry> = sticker_names
        .iter()
        .map(|name| pb_unavailable(name))
        .collect();
    fixture
        .world
        .apply_pricebook(&pb_book(entries), &"e".repeat(64))
        .expect("apply finite stickers");
    for sku in &sticker_skus {
        assert_eq!(
            fixture.world.applied_supply_tier(sku),
            Some(SupplyTier::Finite),
            "sticker {sku} is finite tier 0"
        );
        assert_eq!(fixture.world.vault_stock_units(sku), 0);
    }

    // Boom supply wave: every target is finite tier 0; finalization must not
    // inject any supply even with stock room and relaxed category caps.
    let world = &mut fixture.world;
    let event = world
        .trigger_boom_template("boom_sticker_boom", "test", world.world_time_ms)
        .expect("sticker boom");
    let boom_id = event.boom_id.clone().expect("boom runtime id");
    let targets = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.id == boom_id)
        .map(|boom| boom.targets.clone())
        .expect("active boom targets");
    assert!(!targets.is_empty());
    for sku in &targets {
        if world.vault_supply_tier(sku).is_none() {
            // Unmapped sticker SKUs (no market_hash_name) also simulate finite
            // tier metadata to exercise the event guard on every target.
            world
                .market
                .supply_tiers
                .insert(sku.clone(), SupplyTier::Finite);
        }
        world.vault.stock_units.insert(sku.clone(), 0);
    }
    assert!(targets.iter().all(|sku| world.vault_finite_supply(sku)));
    world.process_booms_tick(event.end_at_ms);
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.id == boom_id)
        .expect("boom history record");
    assert_eq!(
        record.supply_injected_qty, 0,
        "finite tier-0 targets must not receive boom supply"
    );
    for sku in &targets {
        assert_eq!(
            world.vault_stock_units(sku),
            0,
            "finite tier-0 target `{sku}` must stay out of stock"
        );
    }

    // Capsule flood event: all cases/capsules are finite tier 0; event must
    // not restock them either.
    let cases_skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "cases_capsules")
        .map(|sku| sku.id.clone())
        .collect();
    assert!(!cases_skus.is_empty());
    for sku in &cases_skus {
        world
            .market
            .supply_tiers
            .insert(sku.clone(), SupplyTier::Finite);
    }
    let before: Vec<u64> = cases_skus
        .iter()
        .map(|sku| world.vault_stock_units(sku))
        .collect();
    let capsule_event = world
        .trigger_event_template("evt_capsule_flood", "test", world.world_time_ms)
        .expect("capsule flood");
    assert_eq!(capsule_event.kind, "capsule_flood");
    assert_eq!(
        capsule_event.effects.supply_injected_qty, 0,
        "finite tier-0 cases must not be restocked by capsule flood"
    );
    for (sku, before_stock) in cases_skus.iter().zip(before) {
        assert_eq!(world.vault_stock_units(sku), before_stock);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn limited_containers_are_finite_single_unit_guarded_and_stay_listed() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(780);
    let world = &mut fixture.world;
    assert!(world.vault_virtual_stock_enabled());
    let limited = ["crate-4729_stack", "crate-5124_highlight_stack"];
    for sku in limited {
        let meta = world.catalog.sku(sku).expect("limited meta").clone();
        assert_eq!(meta.category, "cases_capsules");
        assert!(meta.stackable);
        assert!(world.vault_limited_supply(sku));
        assert!(world.vault_finite_supply(sku));
        assert!(world.vault_finite_or_scarce_supply(sku));
        assert_eq!(world.applied_supply_tier(sku), None);
        assert_eq!(world.vault_stock_units(sku), 1);
        assert_eq!(world.vault_target_units_micro(sku), 2_000_000);
        assert_eq!(world.vault_soft_cap_units(sku), 2);
        assert_eq!(world.vault_hard_cap_units(sku), 4);
        assert!(world.is_sku_tradable(sku));
        assert!(world.is_sku_retail_sellable(sku));
        assert_eq!(world.vault_purchasable_stock_units(sku), 1);
        let quote = sku_quote(world, sku, None).expect("limited container quote");
        assert_eq!(quote.stock_units, 1);
        assert!(quote.sale_cents > 0);
        let book = world
            .indicative_book(sku)
            .expect("indicative book")
            .expect("indicative enabled");
        assert_eq!(book.levels[0].qty, 1, "limited container depth is one unit");
        assert_eq!(book.supply_tier, None, "no persisted listing tier metadata");
        assert!(
            world
                .create_vault_promo(sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
                .is_err(),
            "limited containers must not receive promos"
        );
    }
    assert!(
        world
            .vault_clearance_candidates()
            .iter()
            .all(|candidate| !limited.contains(&candidate.sku.as_str()))
    );
    for seed in [0_u64, 1, 730, 999_999] {
        assert_eq!(
            engine::vault::virtual_stock::virtual_base_stock_with_profile(
                seed,
                &fixture.content.config.vault,
                "crate-4729_stack",
                true,
                "cases_capsules",
                123,
                0,
                None,
            ),
            1,
            "limited classification never depends on RNG"
        );
    }

    // Hero campaign generation skips finite/scarce/zero and limited SKUs.
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world.rules.promos.max_concurrent = 64;
    world.rules.promos.hero_min_active = 1;
    world.rules.promos.hero_target_active = 1;
    world.ensure_vault_campaigns();
    for campaign in &world.vault.promo_campaigns {
        for sku in &campaign.featured_skus {
            assert!(
                !world.vault_finite_or_scarce_supply(sku),
                "campaign featured finite/scarce SKU {sku}"
            );
            assert!(world.vault_stock_units(sku) > 0);
        }
    }
    for promo in &world.vault.promos {
        assert!(
            !world.vault_finite_or_scarce_supply(&promo.sku),
            "promo targeted finite/scarce SKU {}",
            promo.sku
        );
        assert!(world.vault_purchasable_stock_units(&promo.sku) > 0);
    }

    // Force a cases/capsules campaign: limited containers are real catalog
    // candidates (tradable/listed) but must never be featured or promoted.
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world
        .world_events
        .content
        .promo_campaigns
        .retain(|template| template.kind == "capsule_case_sale");
    world.rules.promos.max_hero_campaigns = 1;
    world.ensure_vault_campaigns();
    assert!(!world.vault.promo_campaigns.is_empty());
    for campaign in &world.vault.promo_campaigns {
        assert!(!campaign.featured_skus.is_empty());
        for sku in &campaign.featured_skus {
            assert!(!world.vault_limited_supply(sku));
            assert!(!limited.contains(&sku.as_str()));
            assert!(!world.vault_finite_or_scarce_supply(sku));
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn boom_and_capsule_flood_skip_scarce_price_capped_and_limited() {
    // Boom supply wave: scarce, price-capped and limited targets stay untouched
    // while an abundant target still receives a bounded wave.
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(781);
    let world = &mut fixture.world;
    let sticker_skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers")
        .map(|sku| sku.id.clone())
        .collect();
    assert!(sticker_skus.len() >= 3);
    let scarce = sticker_skus[0].clone();
    let capped = sticker_skus[1].clone();
    let abundant = sticker_skus[2].clone();
    let limited = "crate-4729_stack".to_string();
    let event = world
        .trigger_boom_template("boom_sticker_boom", "test", world.world_time_ms)
        .expect("sticker boom");
    let boom_id = event.boom_id.clone().expect("boom runtime id");

    world
        .market
        .supply_tiers
        .insert(scarce.clone(), SupplyTier::Scarce);
    world.vault.stock_units.insert(scarce.clone(), 1);
    assert!(world.vault_finite_or_scarce_supply(&scarce));

    world
        .market
        .seeds
        .get_mut(&capped)
        .expect("capped seed")
        .seed_price_cents = 100_000;
    world
        .market
        .supply_tiers
        .insert(capped.clone(), SupplyTier::Abundant);
    world.vault.stock_units.insert(capped.clone(), 1);
    assert_eq!(world.vault_stock_units(&capped), 1);
    assert!(world.vault_finite_or_scarce_supply(&capped));
    assert!(!world.vault_finite_supply(&capped));

    world
        .market
        .seeds
        .get_mut(&abundant)
        .expect("abundant seed")
        .seed_price_cents = 50;
    world
        .market
        .supply_tiers
        .insert(abundant.clone(), SupplyTier::Abundant);
    world.vault.stock_units.insert(abundant.clone(), 0);
    assert!(!world.vault_finite_or_scarce_supply(&abundant));

    {
        let boom = world
            .world_events
            .active_booms
            .iter_mut()
            .find(|boom| boom.id == boom_id)
            .expect("active boom");
        boom.targets = vec![
            scarce.clone(),
            capped.clone(),
            limited.clone(),
            abundant.clone(),
        ];
        boom.entry_target_units.clear();
    }
    world.process_booms_tick(event.end_at_ms);
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.id == boom_id)
        .expect("boom record");
    assert!(
        record.supply_injected_qty > 0,
        "abundant target should receive a bounded supply wave"
    );
    assert_eq!(world.vault_stock_units(&scarce), 1);
    assert_eq!(world.vault_stock_units(&capped), 1);
    assert_eq!(world.vault_stock_units(&limited), 1);
    assert!(
        world.vault_stock_units(&abundant) > 0,
        "abundant target receives boom supply"
    );
    assert!(
        world.vault_stock_units(&abundant)
            <= world.vault_hard_cap_units(&abundant).saturating_sub(1)
    );

    // Capsule flood: scarce and limited containers are skipped entirely.
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(782);
    let world = &mut fixture.world;
    let case_skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "cases_capsules" && sku.stackable)
        .map(|sku| sku.id.clone())
        .collect();
    assert!(case_skus.len() > 2);
    assert!(case_skus.iter().any(|sku| world.vault_limited_supply(sku)));
    for sku in &case_skus {
        if !world.vault_limited_supply(sku) {
            world
                .market
                .supply_tiers
                .insert(sku.clone(), SupplyTier::Scarce);
        }
    }
    let before: Vec<(String, u64)> = case_skus
        .iter()
        .map(|sku| (sku.clone(), world.vault_stock_units(sku)))
        .collect();
    let scarce_event = world
        .trigger_event_template("evt_capsule_flood", "test-scarce", world.world_time_ms)
        .expect("capsule flood scarce");
    assert_eq!(scarce_event.kind, "capsule_flood");
    assert_eq!(
        scarce_event.effects.supply_injected_qty, 0,
        "scarce and limited containers must not be flooded"
    );
    for (sku, stock) in &before {
        assert_eq!(world.vault_stock_units(sku), *stock, "{sku} changed");
    }

    // Abundant but hard-capped containers are skipped; others receive
    // bounded injection staying strictly below their hard cap.
    for sku in &case_skus {
        if world.vault_limited_supply(sku) {
            continue;
        }
        world
            .market
            .seeds
            .get_mut(sku)
            .expect("case seed")
            .seed_price_cents = 50;
        world
            .market
            .supply_tiers
            .insert(sku.clone(), SupplyTier::Abundant);
        world.vault.stock_units.insert(sku.clone(), 0);
    }
    let event = world
        .trigger_event_template(
            "evt_capsule_flood",
            "test-abundant",
            world.world_time_ms + 1_000,
        )
        .expect("capsule flood abundant");
    assert!(event.effects.supply_injected_qty > 0);
    for sku in &event.targets {
        assert!(world.vault_stock_units(sku) <= world.vault_hard_cap_units(sku).saturating_sub(1));
        assert!(!world.vault_finite_or_scarce_supply(sku));
    }
    let mut hard_capped_skus: Vec<(String, u64)> = Vec::new();
    for sku in &case_skus {
        if world.vault_limited_supply(sku) {
            continue;
        }
        let hard = world.vault_hard_cap_units(sku);
        let near = hard.saturating_sub(1);
        world.vault.stock_units.insert(sku.clone(), near);
        hard_capped_skus.push((sku.clone(), near));
    }
    let event = world
        .trigger_event_template(
            "evt_capsule_flood",
            "test-hard-cap",
            world.world_time_ms + 2_000,
        )
        .expect("capsule flood hard capped");
    assert_eq!(
        event.effects.supply_injected_qty, 0,
        "capsule flood must respect hard cap headroom"
    );
    for (sku, stock) in hard_capped_skus {
        assert_eq!(world.vault_stock_units(&sku), stock);
    }
}

#[test]
fn virtual_create_promo_rejects_finite_and_zero_stock() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(783);
    let world = &mut fixture.world;
    let limited = "crate-4729_stack";
    assert!(world.vault_finite_supply(limited));
    assert!(
        world
            .create_vault_promo(limited, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
            .is_err()
    );
    let finite_sku = fixture.stack_sku.clone();
    world
        .market
        .supply_tiers
        .insert(finite_sku.clone(), SupplyTier::Finite);
    assert_eq!(world.vault_stock_units(&finite_sku), 0);
    assert!(world.vault_finite_supply(&finite_sku));
    assert!(
        world
            .create_vault_promo(&finite_sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
            .is_err()
    );
    let scarce_sku = fixture.stack_sku.clone();
    world
        .market
        .supply_tiers
        .insert(scarce_sku.clone(), SupplyTier::Scarce);
    assert!(world.vault_stock_units(&scarce_sku) > 0);
    assert!(
        world
            .create_vault_promo(&scarce_sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
            .is_ok(),
        "scarce SKU with purchasable stock may still be promoted"
    );
}

#[test]
fn virtual_create_promo_rejects_zero_purchasable_stock_with_positive_tracked_stock() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(785);
    let world = &mut fixture.world;
    let sku = fixture.stack_sku.clone();
    let stock = world.vault_stock_units(&sku);
    assert!(stock > 0);
    assert!(
        !world.vault_finite_supply(&sku),
        "fixture needs a non-finite SKU with positive tracked stock"
    );
    // Materialize a locked concrete house stack covering the tracked stock so
    // the effective purchasable units drop to zero even though tracked stock
    // and finite status remain unchanged.
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            &sku,
            stock,
            100,
            "test_locked_stock",
            Some(T0 + 86_400_000),
            Some(LockKind::Purchase),
        )
        .expect("locked house stack");
    assert!(world.vault_stock_units(&sku) > 0);
    assert_eq!(world.vault_purchasable_stock_units(&sku), 0);
    let err = world
        .create_vault_promo(&sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
        .expect_err("zero purchasable stock must reject promo creation");
    assert!(
        err.to_string().contains("purchasable stock"),
        "unexpected error: {err:?}"
    );
}

#[test]
fn virtual_event_promos_skip_finite_scarce_and_limited_skus() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(784);
    let world = &mut fixture.world;
    for sku in fixture.catalog.skus.iter().filter(|sku| {
        matches!(
            sku.category.as_str(),
            "stickers" | "cases_capsules" | "rifles"
        )
    }) {
        world
            .market
            .supply_tiers
            .insert(sku.id.clone(), SupplyTier::Finite);
    }
    let flash = world
        .trigger_event_template("evt_vault_flash_sale", "test", world.world_time_ms)
        .expect("vault flash sale");
    assert!(
        flash.effects.promo_ids.is_empty(),
        "finite/limited candidates must not receive flash-sale promos"
    );
    assert!(flash.targets.is_empty());
    let clearance = world
        .trigger_event_template("evt_vault_clearance", "test", world.world_time_ms)
        .expect("vault clearance");
    assert!(
        clearance.effects.promo_ids.is_empty(),
        "finite/limited candidates must not receive clearance promos"
    );
    assert!(clearance.targets.is_empty());
}
