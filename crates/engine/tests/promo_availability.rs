//! Phase C effective promo availability and Market-independent engine helpers.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::LockKind;
use engine::vault::{CheckoutLineRequest, CheckoutRequest, Promo, PromoCampaign};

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
    let available = world.vault_available_offer_instances(KNIFE);
    let total = u64::try_from(available.len()).expect("count");
    assert!(
        total >= 1,
        "fixture needs at least one available knife offer"
    );
    let promo = active_promo(&mut world, KNIFE, total + 5);
    let quote = sku_quote(&world, KNIFE, None).expect("unique quote");
    assert_eq!(quote.promo_available_units, Some(total));

    let first_id = available[0].id.clone();
    let first = world
        .inventory
        .instances
        .get_mut(&first_id)
        .expect("first house instance");
    first.unlock_at_ms = Some(T0 + DAY);
    first.lock_kind = Some(LockKind::Purchase);
    let quote = sku_quote(&world, KNIFE, None).expect("locked quote");
    assert_eq!(quote.promo_available_units, Some(total - 1));

    if total >= 2 {
        let second_id = available[1].id.clone();
        world
            .inventory
            .instances
            .get_mut(&second_id)
            .expect("second house instance")
            .escrow_order_id = Some("ord_test_escrow".to_string());
    }
    let expected = total.saturating_sub(2);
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
