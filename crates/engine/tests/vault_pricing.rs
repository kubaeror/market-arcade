//! VAULT730 pricing invariants: markup/pressure, buyback step-downs, hard
//! guard and promo no-arbitrage.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::Difficulty;
use engine::vault::{HOUSE_RETAIL_ACTOR, buyback_guard_cap, instance_quote, sku_quote};

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";

fn profile(world: &mut engine::world::World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

#[test]
fn guard_holds_for_every_sku_and_promos_never_arbitrage() {
    let (mut world, catalog) = common::market_world(T0);
    let margin = i64::try_from(world.rules.vault.min_buyback_margin_bps).expect("margin");
    assert_eq!(margin, 300);
    for sku in &catalog.skus {
        let quote = sku_quote(&world, &sku.id, None).expect("quote");
        assert!(quote.sale_cents >= 1);
        if let Some(buyback) = quote.buyback_cents {
            assert!(buyback >= 1);
            let cap = buyback_guard_cap(quote.sale_cents, margin);
            assert!(
                buyback <= cap,
                "buyback {buyback} > cap {cap} for {}",
                sku.id
            );
            assert!(buyback < quote.sale_cents);
        }
    }
    // Promo prices lower the effective sale and the guard is recalculated.
    let promo = world
        .create_vault_promo(
            STICKER,
            "scheduled",
            5_000,
            100,
            world.world_time_ms,
            world.world_time_ms + 3_600_000,
        )
        .expect("promo");
    let quote = sku_quote(&world, STICKER, None).expect("quote");
    assert!(quote.promo.is_some());
    assert_eq!(quote.promo.as_ref().map(|p| p.id.clone()), Some(promo.id));
    if let Some(buyback) = quote.buyback_cents {
        assert!(buyback <= buyback_guard_cap(quote.sale_cents, margin));
        assert!(buyback < quote.sale_cents);
    }
    // A unique instance under promo also respects the guard.
    let buyer = profile(&mut world, "Buyer");
    let mut instance_id = None;
    for instance in world.inventory.instances.values() {
        if instance.sku == KNIFE && instance.owner_id == HOUSE_RETAIL_ACTOR {
            instance_id = Some(instance.id.clone());
            break;
        }
    }
    let instance_id = instance_id.expect("seeded knife instance");
    let _ = world
        .create_vault_promo(
            KNIFE,
            "scheduled",
            4_000,
            10,
            world.world_time_ms,
            world.world_time_ms + 3_600_000,
        )
        .expect("knife promo");
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    let iq = instance_quote(&world, &instance, Some(&buyer)).expect("instance quote");
    if let Some(buyback) = iq.buyback_cents {
        assert!(buyback <= buyback_guard_cap(iq.sale_cents, margin));
        assert!(buyback < iq.sale_cents);
    }
}

#[test]
fn pressure_demand_and_reserve_stepdown_change_quotes() {
    let (mut world, _) = common::market_world(T0);
    let base = sku_quote(&world, STICKER, None).expect("quote");
    // Low stock raises the sale price; overstock lowers it.
    let target = u64::try_from((world.vault_target_units_micro(STICKER) / 1_000_000).max(1))
        .expect("target");
    let stock_now = i64::try_from(world.vault_stock_units(STICKER)).expect("stock");
    world.vault_adjust_stock(STICKER, -stock_now);
    let low = sku_quote(&world, STICKER, None).expect("low stock");
    assert!(
        low.sale_cents >= base.sale_cents,
        "low stock should not be cheaper"
    );
    world.vault_adjust_stock(STICKER, i64::try_from(target * 3).expect("target stock"));
    let high = sku_quote(&world, STICKER, None).expect("high stock");
    assert!(high.sale_cents <= low.sale_cents);
    // Demand score raises the price.
    world.vault.skus.get_mut(STICKER).expect("state").demand_bps = 14_000;
    let hot = sku_quote(&world, STICKER, None).expect("hot");
    assert!(hot.sale_cents >= high.sale_cents);
    // Reserve step-down multiplier decreases as reserve depletes.
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
    assert_eq!(world.vault_reserve_multiplier_bps(), 10_000);
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents * 30 / 100;
    let mid = world.vault_reserve_multiplier_bps();
    assert!((9_000..10_000).contains(&mid));
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents * 10 / 100;
    let low_reserve = world.vault_reserve_multiplier_bps();
    assert!(low_reserve <= mid);
    // Buyback availability returns typed reserve error when reserve is below floor.
    world.vault.house.treasury.reserve_cents = 0;
    let availability = world.vault_buyback_availability("p_missing", STICKER);
    assert!(!availability.available);
    assert_eq!(availability.reason.as_deref(), Some("vault_reserve_low"));
    assert!(matches!(
        sku_quote(&world, STICKER, None),
        Ok(quote) if quote.buyback_cents.is_none()
    ));
}

#[test]
fn limited_state_applies_tiered_stepdown_and_expired_promos_are_inactive() {
    let (mut world, _) = common::market_world(T0);
    // Isolate promo lifecycle assertions from auto-seeded hero campaigns.
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    let soft = world.vault_soft_cap_units(STICKER);
    let hard = world.vault_hard_cap_units(STICKER);
    let state = world.vault.skus.get_mut(STICKER).expect("state");
    state.intake_state = engine::vault::IntakeState::Limited;
    // Open-ish stock at soft cap uses the mildest limited tier; near hard uses deeper tier.
    world.vault.stock_units.insert(STICKER.to_string(), soft);
    let mild = world.vault_limited_tier_multiplier_bps(STICKER);
    world
        .vault
        .stock_units
        .insert(STICKER.to_string(), hard.saturating_sub(1).max(soft));
    let deep = world.vault_limited_tier_multiplier_bps(STICKER);
    assert!(mild >= deep);
    assert!(deep >= 8_000);
    // Promo lifecycle + sold-out deactivation.
    let promo = world
        .create_vault_promo(
            STICKER,
            "clearance",
            2_500,
            2,
            world.world_time_ms,
            world.world_time_ms + 60_000,
        )
        .expect("promo");
    assert_eq!(world.vault_active_promos().len(), 1);
    world.consume_vault_promo(&promo.id, 2);
    assert!(world.vault_active_promo(STICKER).is_none());
    assert!(world.create_vault_promo(STICKER, "x", 0, 1, 0, 10).is_err());
}

#[test]
fn promo_views_evaluate_active_window_at_given_time() {
    let (mut world, _) = common::market_world(T0);
    let start = T0 + 60_000;
    let end = T0 + 120_000;
    let promo = world
        .create_vault_promo(STICKER, "scheduled", 2_000, 5, start, end)
        .expect("promo");
    let future = engine::vault::PromoView::from_promo(&promo, T0, 100);
    assert!(!future.active);
    let active = engine::vault::PromoView::from_promo(&promo, start + 1, 100);
    assert!(active.active);
    let expired = engine::vault::PromoView::from_promo(&promo, end + 1, 100);
    assert!(!expired.active);
    // Quote promo view honors current world time: inactive while future.
    let quote = sku_quote(&world, STICKER, None).expect("quote while future");
    assert_eq!(quote.promo.as_ref().map(|p| p.active), None);
    world.world_time_ms = start + 1;
    let quote = sku_quote(&world, STICKER, None).expect("quote while active");
    assert_eq!(quote.promo.as_ref().map(|p| p.active), Some(true));
    world.world_time_ms = end + 1;
    let quote = sku_quote(&world, STICKER, None).expect("quote after expiry");
    assert_eq!(quote.promo.as_ref().map(|p| p.active), None);
}

#[test]
fn clearance_selection_scans_past_candidates_on_cooldown() {
    let (mut world, _) = common::market_world(T0);
    let candidates = world.vault_clearance_candidates();
    assert!(
        candidates.len() >= 2,
        "expected at least two clearance candidates, got {}",
        candidates.len()
    );
    let now = world.world_time_ms;
    let target = candidates.last().expect("target candidate").sku.clone();
    for candidate in candidates
        .iter()
        .filter(|candidate| candidate.sku != target)
    {
        world
            .vault
            .skus
            .entry(candidate.sku.clone())
            .or_default()
            .last_promo_at_ms = Some(now);
    }
    let promo = world
        .refresh_vault_promos_tick()
        .expect("later eligible candidate selected");
    assert_eq!(promo.sku, target);
}

#[test]
fn buyback_pressure_lowers_stackable_and_unique_sale_and_next_buyback_quotes() {
    let (mut world, _) = common::market_world(T0);
    world.vault.promos.clear();
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
    let base = sku_quote(&world, STICKER, None).expect("base quote");
    let base_buyback = base.buyback_cents.expect("base buyback quote");
    world.vault_ensure_sku_state(STICKER).buyback_pressure_bps = 600;
    let pressured = sku_quote(&world, STICKER, None).expect("pressured quote");
    assert!(pressured.sale_cents < base.sale_cents);
    assert!(
        pressured
            .buyback_cents
            .is_some_and(|quote| quote < base_buyback),
        "pressure must also lower the next buyback quote"
    );

    let knife = world
        .inventory
        .instances
        .values()
        .find(|instance| instance.sku == KNIFE && instance.owner_id == HOUSE_RETAIL_ACTOR)
        .cloned()
        .expect("seeded knife instance");
    let base_instance = instance_quote(&world, &knife, None).expect("base instance quote");
    let base_instance_buyback = base_instance
        .buyback_cents
        .expect("base instance buyback quote");
    world.vault_ensure_sku_state(KNIFE).buyback_pressure_bps = 300;
    let pressured_instance =
        instance_quote(&world, &knife, None).expect("pressured instance quote");
    assert!(pressured_instance.sale_cents < base_instance.sale_cents);
    assert!(
        pressured_instance
            .buyback_cents
            .is_some_and(|quote| quote < base_instance_buyback),
        "unique instance quote must inherit pressure"
    );
}

#[test]
fn buyback_pressure_skips_promo_price_and_floors_normal_sale_at_500_bps() {
    let (mut world, _) = common::market_world(T0);
    world.vault.promos.clear();
    let baseline_buyback = sku_quote(&world, STICKER, None)
        .expect("baseline quote")
        .buyback_cents
        .expect("baseline buyback");
    let now = world.world_time_ms;
    world
        .create_vault_promo(STICKER, "scheduled", 5_000, 100, now, now + 3_600_000)
        .expect("promo");
    let promo_before = sku_quote(&world, STICKER, None).expect("promo quote");
    assert!(promo_before.promo.is_some());
    let promo_normal_buyback_before = promo_before
        .normal_buyback_cents
        .expect("promo-active normal buyback quote");
    let normal_before =
        engine::vault::pricing::sku_normal_sale_cents(&world, STICKER, None).expect("normal");
    world.vault_ensure_sku_state(STICKER).buyback_pressure_bps = 3_000;
    let promo_after = sku_quote(&world, STICKER, None).expect("promo quote after");
    assert_eq!(promo_after.sale_cents, promo_before.sale_cents);
    assert!(
        promo_after
            .normal_buyback_cents
            .is_some_and(|quote| quote < promo_normal_buyback_before),
        "next buyback quote must reflect pressure while the promo is active"
    );
    let normal_after =
        engine::vault::pricing::sku_normal_sale_cents(&world, STICKER, None).expect("normal after");
    assert!(normal_after < normal_before);

    // Once the promo expires/clears, normal sale and buyback reflect pressure.
    world.vault.promos.clear();
    let post_promo = sku_quote(&world, STICKER, None).expect("post-promo quote");
    assert!(post_promo.promo.is_none());
    assert_eq!(post_promo.sale_cents, normal_after);
    assert!(
        post_promo
            .buyback_cents
            .is_some_and(|quote| quote < baseline_buyback),
        "post-promo buyback quote must reflect accumulated pressure"
    );

    // Extreme corrupt pressure stops at the 500 bps sale floor without
    // overflowing or panicking in sale/buyback arithmetic.
    world.vault_ensure_sku_state(STICKER).buyback_pressure_bps = i64::MAX;
    let reference = world.market_reference_price(STICKER).expect("reference");
    let floored =
        engine::vault::pricing::sku_normal_sale_cents(&world, STICKER, None).expect("floored");
    assert_eq!(
        floored,
        engine::vault::pricing::round_bps(reference, 500).max(1)
    );
    let extreme = sku_quote(&world, STICKER, None).expect("extreme quote");
    assert_eq!(extreme.sale_cents, floored);
    assert!(
        extreme
            .normal_buyback_cents
            .is_none_or(|quote| quote <= extreme.sale_cents),
        "extreme pressure must not overflow the buyback ratio"
    );
}

#[test]
fn buyback_pressure_survives_unrelated_recomputes_and_decays_to_zero() {
    let (mut world, _) = common::market_world(T0);
    world.vault.skus.clear();
    world.vault_ensure_sku_state(STICKER).buyback_pressure_bps = 3_000;
    let _ = world.refresh_vault_intake_sku(STICKER, T0);
    let _ = world.refresh_vault_target(STICKER, 9_000_000);
    let _ = world.refresh_vault_category_state("stickers");
    assert_eq!(
        world
            .vault
            .skus
            .get(STICKER)
            .expect("state")
            .buyback_pressure_bps,
        3_000
    );
    world.vault.skus.retain(|sku, _| sku == STICKER);
    let mut previous = 3_000;
    let mut ticks = 0u64;
    while world
        .vault
        .skus
        .get(STICKER)
        .is_some_and(|state| state.buyback_pressure_bps > 0)
    {
        ticks += 1;
        assert!(ticks <= 500, "pressure must reach zero in bounded ticks");
        world.update_vault_meta_tick(ticks);
        let pressure = world
            .vault
            .skus
            .get(STICKER)
            .expect("state")
            .buyback_pressure_bps;
        assert!(pressure < previous, "pressure must decay every tick");
        previous = pressure;
    }
    assert_eq!(previous, 0);
    assert!(ticks > 0);
}
