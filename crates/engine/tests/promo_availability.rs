//! Phase C effective promo availability and Market-independent engine helpers.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::LockKind;
use engine::vault::{
    CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, Promo, PromoCampaign,
};

const T0: i64 = 1_700_006_400_000;
const DAY: i64 = 86_400_000;
const STICKER: &str = "sticker-34_stack";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";
const KEY: &str = "key-1385_stack";

use engine::vault::sku_quote;

fn reset_promos(world: &mut engine::world::World) {
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
}

fn active_promo(world: &mut engine::world::World, sku: &str, qty_limit: u64) -> Promo {
    let now = world.world_time_ms;
    world
        .create_vault_promo(sku, "scheduled", 3_000, qty_limit, now, now + DAY)
        .expect("promo")
}

#[test]
fn effective_promo_units_are_capped_by_stock_remaining_and_lifecycle() {
    let (mut world, _) = common::market_world(T0);
    reset_promos(&mut world);
    // Stock < remaining: effective availability is stock.
    world.vault.stock_units.insert(STICKER.to_string(), 3);
    let promo = active_promo(&mut world, STICKER, 10);
    let quote = sku_quote(&world, STICKER, None).expect("quote");
    assert_eq!(quote.promo_available_units, Some(3));
    assert_eq!(
        quote
            .promo
            .as_ref()
            .and_then(|view| view.promo_available_units),
        Some(3)
    );
    assert_eq!(
        quote.promo.as_ref().map(|view| view.remaining_qty),
        Some(10)
    );
    assert_eq!(
        world.vault_effective_promo_available_units(STICKER),
        Some(3)
    );
    let views = world.vault_active_promo_views();
    assert!(views.iter().any(|view| {
        view.id == promo.id && view.promo_available_units == Some(3) && view.remaining_qty == 10
    }));

    // Remaining < stock: effective availability is remaining.
    world.vault.stock_units.insert(STICKER.to_string(), 20);
    world
        .vault
        .promos
        .iter_mut()
        .find(|p| p.id == promo.id)
        .expect("promo record")
        .qty_limit = 5;
    let quote = sku_quote(&world, STICKER, None).expect("quote remaining-capped");
    assert_eq!(quote.promo_available_units, Some(5));
    assert_eq!(
        quote
            .promo
            .as_ref()
            .and_then(|view| view.promo_available_units),
        Some(5)
    );

    // Zero stock with an active promo is sold out at the promo price (Some(0)).
    world.vault.stock_units.insert(STICKER.to_string(), 0);
    let quote = sku_quote(&world, STICKER, None).expect("quote zero stock");
    assert_eq!(quote.promo_available_units, Some(0));
    assert_eq!(
        quote
            .promo
            .as_ref()
            .and_then(|view| view.promo_available_units),
        Some(0)
    );

    // Exhaustion removes the promo and effective availability entirely.
    world.vault.stock_units.insert(STICKER.to_string(), 20);
    world.consume_vault_promo(&promo.id, 5);
    let quote = sku_quote(&world, STICKER, None).expect("quote exhausted");
    assert!(quote.promo.is_none());
    assert_eq!(quote.promo_available_units, None);
    assert_eq!(world.vault_effective_promo_available_units(STICKER), None);
    let history = world.vault_all_promo_views();
    let exhausted = history
        .iter()
        .find(|view| view.id == promo.id)
        .expect("history row");
    assert!(!exhausted.active);
    assert_eq!(exhausted.promo_available_units, None);
}

#[test]
fn expired_and_future_promos_never_expose_effective_units() {
    let (mut world, _) = common::market_world(T0);
    reset_promos(&mut world);
    world.vault.stock_units.insert(STICKER.to_string(), 4);
    // Future promo is inactive at the stored time.
    let future = world
        .create_vault_promo(STICKER, "scheduled", 3_000, 10, T0 + DAY, T0 + 2 * DAY)
        .expect("future promo");
    let quote = sku_quote(&world, STICKER, None).expect("quote future");
    assert!(quote.promo.is_none());
    assert_eq!(quote.promo_available_units, None);
    let history = world.vault_all_promo_views();
    let future_view = history
        .iter()
        .find(|view| view.id == future.id)
        .expect("future history row");
    assert!(!future_view.active);
    assert_eq!(future_view.promo_available_units, None);

    // Expiry after end_at_ms follows the same inactive rules.
    world.world_time_ms = T0 + 2 * DAY + 1;
    let quote = sku_quote(&world, STICKER, None).expect("quote expired");
    assert!(quote.promo.is_none());
    assert_eq!(quote.promo_available_units, None);
    assert_eq!(world.vault_active_promo_views().len(), 0);
}

#[test]
fn non_tradable_keys_never_expose_promo_units_even_with_legacy_records() {
    let (mut world, _) = common::market_world(T0);
    reset_promos(&mut world);
    assert!(world.catalog.sku(KEY).is_some(), "fixture key sku");
    assert!(!world.is_sku_promo_eligible(KEY));
    world.vault.promos.push(Promo {
        id: "promo_legacy_key".to_string(),
        kind: "scheduled".to_string(),
        sku: KEY.to_string(),
        discount_bps: 5_000,
        qty_limit: 10,
        qty_sold: 0,
        start_at_ms: T0,
        end_at_ms: T0 + DAY,
        created_at_ms: T0,
        campaign_id: None,
        campaign_kind: None,
    });
    let quote = sku_quote(&world, KEY, None).expect("key quote");
    assert!(quote.promo.is_none());
    assert_eq!(quote.promo_available_units, None);
    assert_eq!(world.vault_effective_promo_available_units(KEY), None);
    assert_eq!(world.vault_active_promo_views().len(), 0);
    assert_eq!(world.vault_all_promo_views().len(), 0);
}

#[test]
fn unique_promo_units_exclude_locked_and_escrowed_offer_slots() {
    let (mut world, _) = common::market_world(T0);
    reset_promos(&mut world);
    let meta = world.catalog.sku(KNIFE).expect("knife meta").clone();
    let mut house_ids: Vec<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| {
            instance.owner_id == HOUSE_RETAIL_ACTOR
                && instance.sku == KNIFE
                && instance.unlock_at_ms.is_none_or(|unlock| unlock <= T0)
                && instance.escrow_order_id.is_none()
                && instance.collateral_id.is_none()
        })
        .map(|instance| instance.id.clone())
        .collect();
    house_ids.sort();
    // Guarantee at least two available concrete house offers so both the
    // locked and escrowed reductions are asserted unconditionally.
    while house_ids.len() < 2 {
        let extra = world
            .mint_instance(
                HOUSE_RETAIL_ACTOR,
                KNIFE,
                meta.min_float_micro.unwrap_or(0),
                meta.wear.clone(),
                meta.edition.clone(),
                meta.seed_price_cents.max(1),
                "vault_initial",
                None,
                None,
            )
            .expect("extra house knife");
        house_ids.push(extra);
        house_ids.sort();
    }
    let total = u64::try_from(house_ids.len()).expect("count");
    assert!(total >= 2);
    assert_eq!(
        u64::try_from(world.vault_available_offer_instances(KNIFE).len()).expect("offers"),
        total
    );
    let promo = active_promo(&mut world, KNIFE, total + 5);
    let quote = sku_quote(&world, KNIFE, None).expect("unique quote");
    assert_eq!(quote.promo_available_units, Some(total));

    let first_id = house_ids[0].clone();
    let first = world
        .inventory
        .instances
        .get_mut(&first_id)
        .expect("first house instance");
    first.unlock_at_ms = Some(T0 + DAY);
    first.lock_kind = Some(LockKind::Purchase);
    let quote = sku_quote(&world, KNIFE, None).expect("locked quote");
    assert_eq!(quote.promo_available_units, Some(total - 1));

    let second_id = house_ids[1].clone();
    world
        .inventory
        .instances
        .get_mut(&second_id)
        .expect("second house instance")
        .escrow_order_id = Some("ord_test_escrow".to_string());
    let expected = total - 2;
    let quote = sku_quote(&world, KNIFE, None).expect("escrowed quote");
    assert_eq!(quote.promo_available_units, Some(expected));
    let view = world
        .vault_all_promo_views()
        .into_iter()
        .find(|row| row.id == promo.id)
        .expect("promo view");
    assert_eq!(view.promo_available_units, Some(expected));
}

#[test]
fn projected_time_promo_campaign_and_deals_reads_evaluate_locks_at_evaluated_time() {
    let (mut world, _) = common::market_world(T0);
    reset_promos(&mut world);
    let now = world.world_time_ms;
    let lock_until = now + 1_000;
    let after_unlock = lock_until + 1;
    let knife_meta = world.catalog.sku(KNIFE).expect("knife meta").clone();
    let mut knife_offers: Vec<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| {
            instance.owner_id == HOUSE_RETAIL_ACTOR
                && instance.sku == KNIFE
                && instance.unlock_at_ms.is_none_or(|unlock| unlock <= now)
                && instance.escrow_order_id.is_none()
                && instance.collateral_id.is_none()
        })
        .map(|instance| instance.id.clone())
        .collect();
    knife_offers.sort();
    while knife_offers.len() < 2 {
        let extra = world
            .mint_instance(
                HOUSE_RETAIL_ACTOR,
                KNIFE,
                knife_meta.min_float_micro.unwrap_or(0),
                knife_meta.wear.clone(),
                knife_meta.edition.clone(),
                knife_meta.seed_price_cents.max(1),
                "vault_initial",
                None,
                None,
            )
            .expect("extra house knife");
        knife_offers.push(extra);
        knife_offers.sort();
    }
    let knife_total = u64::try_from(knife_offers.len()).expect("knife count");
    let sticker_stock = world.vault_stock_units(STICKER);
    assert!(sticker_stock > 0);
    // Promo creation requires positive purchasable stock; create both promos
    // before applying the projected-time lock fixture.
    let sticker_promo = active_promo(&mut world, STICKER, sticker_stock + 10);
    let knife_promo = active_promo(&mut world, KNIFE, knife_total + 10);
    // Lock one concrete unique offer and the concrete stack house stock until
    // `lock_until`.
    world
        .inventory
        .instances
        .get_mut(&knife_offers[0])
        .expect("house knife")
        .apply_trade_lock(
            Some(lock_until),
            Some(LockKind::Purchase),
            domain::enums::LockScope::Both,
        );
    let sticker_stack_ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == STICKER && stack.qty > 0
        })
        .map(|stack| stack.id.clone())
        .collect();
    assert!(
        !sticker_stack_ids.is_empty(),
        "fixture needs house sticker stack"
    );
    for id in &sticker_stack_ids {
        let stack = world
            .inventory
            .stacks
            .get_mut(id)
            .expect("house sticker stack");
        stack.unlock_at_ms = Some(lock_until);
        stack.lock_kind = Some(LockKind::Purchase);
        stack.lock_scope = domain::enums::LockScope::Both;
    }
    // Sanity: stack lock is only "effective" if all house concrete stock is
    // covered; otherwise expected availability is unlocked concrete + virtual.
    let unlocked_concrete: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.sku == STICKER
                && stack.qty > 0
                && stack.collateral_id.is_none()
                && stack.unlock_at_ms.is_none_or(|unlock| unlock <= now)
        })
        .map(|stack| stack.qty)
        .fold(0u64, u64::saturating_add);
    // Curated fixture has virtual stock disabled; availability is the
    // unlocked concrete stack quantity (zero while all concrete is locked).
    assert_eq!(unlocked_concrete, 0);
    assert_eq!(world.vault_purchasable_stock_units(STICKER), 0);

    let campaign = PromoCampaign {
        id: "camp_projected_locks".to_string(),
        template_id: "camp_projected_locks".to_string(),
        kind: "flash_sale".to_string(),
        title: "Projected Locks".to_string(),
        subtitle: "Evaluated time lock expiry".to_string(),
        featured_skus: vec![STICKER.to_string(), KNIFE.to_string()],
        starts_at_ms: now,
        ends_at_ms: now + DAY,
        ..PromoCampaign::default()
    };
    world.vault.promo_campaigns.push(campaign.clone());
    for promo in [&sticker_promo, &knife_promo] {
        world
            .vault
            .promos
            .iter_mut()
            .find(|row| row.id == promo.id)
            .expect("promo record")
            .campaign_id = Some(campaign.id.clone());
    }

    // At the stored time, locks are active: sticker stack has 0 purchasable
    // units and one unique knife offer is excluded.
    assert_eq!(world.vault_purchasable_stock_units_at(STICKER, now), 0);
    assert_eq!(
        world.vault_purchasable_stock_units_at(KNIFE, now),
        knife_total - 1
    );
    assert_eq!(
        world.vault_effective_promo_available_units_at(STICKER, now),
        Some(0)
    );
    assert_eq!(
        world.vault_effective_promo_available_units_at(KNIFE, now),
        Some(knife_total - 1)
    );
    let views_now = world.vault_active_promo_views_at(now);
    let sticker_view_now = views_now
        .iter()
        .find(|view| view.id == sticker_promo.id)
        .expect("sticker promo view");
    assert_eq!(sticker_view_now.promo_available_units, Some(0));
    let campaign_now = world
        .vault_campaign_view_at(&campaign, None, now)
        .expect("campaign now");
    assert_eq!(campaign_now.promo_available_units, knife_total - 1);
    let campaign_item_now = campaign_now
        .items
        .iter()
        .find(|item| item.sku == STICKER)
        .expect("sticker campaign item now");
    assert_eq!(campaign_item_now.promo_available_units, 0);
    let deals_now = world
        .vault_deal_sections_at(None, 20, now)
        .expect("deals now");
    assert!(
        deals_now
            .iter()
            .flat_map(|section| section.items.iter())
            .all(|item| item.sku != STICKER
                || item.promo_id.is_none()
                || item.promo_available_units > 0),
        "locked sticker promo row must be excluded while locked"
    );

    // Projected time past the lock expiry sees the same concrete items as
    // unlocked without mutating stored world time/state.
    assert_eq!(
        world.vault_purchasable_stock_units_at(STICKER, after_unlock),
        sticker_stock
    );
    assert_eq!(
        world.vault_purchasable_stock_units_at(KNIFE, after_unlock),
        knife_total
    );
    assert_eq!(
        world.vault_effective_promo_available_units_at(STICKER, after_unlock),
        Some(sticker_stock)
    );
    assert_eq!(
        world.vault_effective_promo_available_units_at(KNIFE, after_unlock),
        Some(knife_total)
    );
    let views_after = world.vault_active_promo_views_at(after_unlock);
    let sticker_view_after = views_after
        .iter()
        .find(|view| view.id == sticker_promo.id)
        .expect("sticker promo view after unlock");
    assert_eq!(
        sticker_view_after.promo_available_units,
        Some(sticker_stock)
    );
    let knife_view_after = views_after
        .iter()
        .find(|view| view.id == knife_promo.id)
        .expect("knife promo view after unlock");
    assert_eq!(knife_view_after.promo_available_units, Some(knife_total));
    let campaign_after = world
        .vault_campaign_view_at(&campaign, None, after_unlock)
        .expect("campaign after unlock");
    assert_eq!(
        campaign_after.promo_available_units,
        sticker_stock + knife_total
    );
    let sticker_item_after = campaign_after
        .items
        .iter()
        .find(|item| item.sku == STICKER)
        .expect("sticker campaign item after unlock");
    assert_eq!(sticker_item_after.promo_available_units, sticker_stock);
    let knife_item_after = campaign_after
        .items
        .iter()
        .find(|item| item.sku == KNIFE)
        .expect("knife campaign item after unlock");
    assert_eq!(knife_item_after.promo_available_units, knife_total);
    let deals_after = world
        .vault_deal_sections_at(None, 20, after_unlock)
        .expect("deals after unlock");
    let campaign_section = deals_after
        .iter()
        .find(|section| section.id == format!("campaign:{}", campaign.id))
        .expect("campaign deal section");
    let sticker_deal_after = campaign_section
        .items
        .iter()
        .find(|item| item.sku == STICKER)
        .expect("sticker deal row after unlock");
    assert_eq!(sticker_deal_after.promo_available_units, sticker_stock);
    let knife_deal_after = campaign_section
        .items
        .iter()
        .find(|item| item.sku == KNIFE)
        .expect("knife deal row after unlock");
    assert_eq!(knife_deal_after.promo_available_units, knife_total);
    assert_eq!(
        world.world_time_ms, T0,
        "projected reads must not mutate stored time"
    );
}

#[test]
fn unique_instance_checkout_preview_exposes_sku_effective_promo_units_without_losing_line_availability()
 {
    let (mut world, _) = common::market_world(T0);
    reset_promos(&mut world);
    let knife_meta = world.catalog.sku(KNIFE).expect("knife meta").clone();
    let mut house_ids: Vec<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| {
            instance.owner_id == HOUSE_RETAIL_ACTOR
                && instance.sku == KNIFE
                && instance.unlock_at_ms.is_none_or(|unlock| unlock <= T0)
                && instance.escrow_order_id.is_none()
                && instance.collateral_id.is_none()
        })
        .map(|instance| instance.id.clone())
        .collect();
    house_ids.sort();
    while house_ids.len() < 3 {
        let extra = world
            .mint_instance(
                HOUSE_RETAIL_ACTOR,
                KNIFE,
                knife_meta.min_float_micro.unwrap_or(0),
                knife_meta.wear.clone(),
                knife_meta.edition.clone(),
                knife_meta.seed_price_cents.max(1),
                "vault_initial",
                None,
                None,
            )
            .expect("extra house knife");
        house_ids.push(extra);
        house_ids.sort();
    }
    let total = u64::try_from(house_ids.len()).expect("count");
    assert!(total >= 3);
    let locked_id = house_ids[0].clone();
    world
        .inventory
        .instances
        .get_mut(&locked_id)
        .expect("locked offer")
        .apply_trade_lock(
            Some(T0 + DAY),
            Some(LockKind::Purchase),
            domain::enums::LockScope::Both,
        );
    let promo = active_promo(&mut world, KNIFE, total + 5);
    let expected_sku_units = total - 1;
    assert!(expected_sku_units > 1);
    let buyer = world
        .create_profile(
            "Preview Buyer",
            domain::enums::Difficulty::Standard,
            None,
            T0,
        )
        .expect("profile")
        .id;
    let preview_line = |instance_id: &str| {
        let preview = world
            .preview_checkout(
                &buyer,
                &CheckoutRequest {
                    items: vec![CheckoutLineRequest {
                        instance_id: Some(instance_id.to_string()),
                        sku: None,
                        qty: Some(1),
                        expected_unit_price_cents: None,
                    }],
                    expected_total_cents: None,
                    accept_changed: true,
                },
            )
            .expect("preview");
        preview.lines[0].clone()
    };
    // Locked line keeps per-line availability 0 but reports SKU-level
    // effective promo units so the UI does not announce the promo sold out
    // while other house offers remain purchasable.
    let locked_line = preview_line(&locked_id);
    assert_eq!(locked_line.kind, "instance");
    assert_eq!(locked_line.available, 0);
    assert!(!locked_line.valid);
    assert_eq!(locked_line.reason.as_deref(), Some("instance_unavailable"));
    assert_eq!(locked_line.promo_id.as_deref(), Some(promo.id.as_str()));
    assert_eq!(locked_line.promo_available_units, Some(expected_sku_units));
    assert_eq!(locked_line.promo_qty_limit, Some(promo.qty_limit));
    // Available line keeps per-line availability 1 and the same SKU-level
    // effective promo quantity (not just 1).
    let available_line = preview_line(&house_ids[1]);
    assert_eq!(available_line.available, 1);
    assert!(available_line.valid);
    assert_eq!(available_line.reason, None);
    assert_eq!(
        available_line.promo_available_units,
        Some(expected_sku_units)
    );
    assert_eq!(available_line.promo_qty_limit, Some(promo.qty_limit));
}

#[test]
fn campaign_deals_and_checkout_preview_report_effective_promo_fields() {
    let (mut world, _) = common::market_world(T0);
    reset_promos(&mut world);
    world.vault.stock_units.insert(STICKER.to_string(), 3);
    let now = world.world_time_ms;
    let promo = active_promo(&mut world, STICKER, 10);
    let campaign = PromoCampaign {
        id: "camp_phase_c".to_string(),
        template_id: "camp_phase_c".to_string(),
        kind: "flash_sale".to_string(),
        title: "Phase C Promo".to_string(),
        subtitle: "Effective availability".to_string(),
        featured_skus: vec![STICKER.to_string()],
        starts_at_ms: now,
        ends_at_ms: now + DAY,
        ..PromoCampaign::default()
    };
    world.vault.promo_campaigns.push(campaign.clone());
    world
        .vault
        .promos
        .iter_mut()
        .find(|row| row.id == promo.id)
        .expect("promo record")
        .campaign_id = Some(campaign.id.clone());

    let view = world
        .vault_campaign_view_at(&campaign, None, now + 1)
        .expect("campaign view");
    assert_eq!(view.state, "active");
    assert_eq!(view.stock_total, 10);
    assert_eq!(view.stock_left, 10);
    assert_eq!(view.promo_available_units, 3);
    let item = view.items.first().expect("campaign item");
    assert_eq!(item.sku, STICKER);
    assert_eq!(item.stock_units, 3);
    assert_eq!(item.promo_remaining, 10);
    assert_eq!(item.promo_available_units, 3);
    assert_eq!(item.promo_qty_limit, 10);

    let deals = world
        .vault_deal_sections_at(None, 20, now + 1)
        .expect("deals");
    let campaign_section = deals
        .iter()
        .find(|section| section.id == "campaign:camp_phase_c")
        .expect("campaign deal section");
    let deal_item = campaign_section.items.first().expect("campaign deal item");
    assert_eq!(deal_item.promo_available_units, 3);
    assert_eq!(deal_item.promo_qty_limit, 10);
    let best = deals
        .iter()
        .find(|section| section.id == "best_deals")
        .expect("best deals");
    let best_item = best
        .items
        .iter()
        .find(|row| row.sku == STICKER)
        .expect("sticker in best deals");
    assert_eq!(best_item.promo_available_units, 3);

    // Checkout previews expose the effective promo cap explicitly.
    let buyer = world
        .create_profile("Buyer", domain::enums::Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let preview = world
        .preview_checkout(
            &buyer,
            &CheckoutRequest {
                items: vec![CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(STICKER.to_string()),
                    qty: Some(2),
                    expected_unit_price_cents: None,
                }],
                expected_total_cents: None,
                accept_changed: true,
            },
        )
        .expect("preview");
    let line = &preview.lines[0];
    assert_eq!(line.available, 3);
    assert_eq!(line.promo_available_units, Some(3));
    assert_eq!(line.promo_qty_limit, Some(10));
    assert!(line.valid);

    // With zero effective stock the promo row is excluded from deals and the
    // preview reports sold-out promo availability.
    world.vault.stock_units.insert(STICKER.to_string(), 0);
    let view = world
        .vault_campaign_view_at(&campaign, None, now + 1)
        .expect("sold out campaign view");
    assert_eq!(view.promo_available_units, 0);
    assert_eq!(view.items[0].promo_available_units, 0);
    let deals = world
        .vault_deal_sections_at(None, 20, now + 1)
        .expect("sold out deals");
    assert!(
        deals
            .iter()
            .flat_map(|section| section.items.iter())
            .all(|row| row.sku != STICKER
                || row.promo_id.is_none()
                || row.promo_available_units > 0),
        "sold-out promo rows must not be advertised as purchasable deals"
    );
    let campaign_section = deals
        .iter()
        .find(|section| section.id == "campaign:camp_phase_c")
        .expect("campaign section still present");
    assert!(campaign_section.items.iter().all(|row| row.sku != STICKER));
    let preview = world
        .preview_checkout(
            &buyer,
            &CheckoutRequest {
                items: vec![CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(STICKER.to_string()),
                    qty: Some(1),
                    expected_unit_price_cents: None,
                }],
                expected_total_cents: None,
                accept_changed: true,
            },
        )
        .expect("sold out preview");
    let line = &preview.lines[0];
    assert_eq!(line.promo_available_units, Some(0));
    assert_eq!(line.promo_qty_limit, Some(10));
    assert!(!line.valid);
    assert!(!preview.all_available);
}
