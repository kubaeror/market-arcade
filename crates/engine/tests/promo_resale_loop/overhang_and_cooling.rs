//! Promo overhang cooling, negotiated OTC sell bands and checkout reference.

use crate::common;
use domain::enums::{ContactId, Difficulty, Wallet};
use engine::exchange::OtcQuoteRequest;
use engine::vault::{CheckoutLineRequest, CheckoutRequest, sku_quote};
use engine::world::World;

use super::support::{
    T0, advance_ticks_by, base_world, buy_stack, create_promo, ensure_house_stack, unlock,
};

#[test]
fn promo_overhang_persists_and_cools_linearly() {
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 30);
    let reference = world
        .quote(sku, None)
        .expect("quote")
        .reference_price_cents
        .max(1);
    world.rules.promos.promo_overhang_ms = 200_000;
    let desired = world.sku_fvm_cents(sku).max(1).saturating_mul(2);
    // Exhausted early: cooling starts at consumption time.
    let promo = create_promo(&mut world, sku, 6_000, 1, 2);
    let original_end = promo.end_at_ms;
    let expected_sale = engine::vault::pricing::round_bps(reference, 4_000).max(1);
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, world.world_time_ms),
        desired.min(expected_sale)
    );
    world.consume_vault_promo(&promo.id, 1);
    let overhang_start = world.world_time_ms;
    let exhausted_promo = world
        .vault
        .promos
        .iter()
        .find(|p| p.id == promo.id)
        .expect("exhausted promo");
    assert!(
        exhausted_promo.end_at_ms <= overhang_start,
        "early exhaustion must clamp the promo record end"
    );
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, overhang_start),
        desired.min(expected_sale),
        "at exhaustion cap equals the promo sale price"
    );
    let mid = overhang_start + 100_000;
    let mid_cap = world.promo_aware_max_buy_price_at(sku, desired, mid);
    let expected_mid = expected_sale.saturating_add(engine::valuation::mul_div_sat(
        desired.saturating_sub(expected_sale),
        100_000,
        200_000,
    ));
    assert_eq!(mid_cap, desired.min(expected_mid));
    assert!(mid_cap > expected_sale && mid_cap < desired);
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, overhang_start + 200_000),
        desired,
        "after cooling window normal bot caps resume"
    );
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, original_end + 1),
        desired,
        "early exhaustion must not restart cooling at the original promo end"
    );
    let mut synced = world.clone();
    synced.sync_promo_overhangs_tick(original_end + 1);
    assert_eq!(
        synced.promo_aware_max_buy_price_at(sku, desired, original_end + 2),
        desired,
        "tick sync must not resurrect a cooling window at the original end"
    );
    // Persisted serde-default state survives snapshot decode.
    let overhang = world
        .vault
        .promo_overhangs
        .get(sku)
        .cloned()
        .expect("persisted overhang");
    assert_eq!(overhang.discount_bps, 6_000);
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(snapshot).expect("decode");
    assert_eq!(decoded.vault.promo_overhangs.get(sku), Some(&overhang));
    // Legacy snapshot without the map deserializes with an empty default.
    let mut legacy = world.to_snapshot_value().expect("snapshot");
    legacy["vault"]
        .as_object_mut()
        .expect("vault object")
        .remove("promo_overhangs");
    let decoded_legacy = World::from_snapshot_value(legacy).expect("legacy decode");
    assert!(decoded_legacy.vault.promo_overhangs.is_empty());
    // Partially sold promo expiring naturally: cap is sale at expiry and ramps.
    let mut world = base_world();
    ensure_house_stack(&mut world, sku, 10);
    let promo2 = create_promo(&mut world, sku, 5_000, 5, 1);
    let buyer = world
        .create_profile("Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let sold = world.execute_checkout(
        &buyer,
        &CheckoutRequest {
            items: vec![CheckoutLineRequest {
                instance_id: None,
                sku: Some(sku.to_string()),
                qty: Some(1),
                expected_unit_price_cents: None,
            }],
            expected_total_cents: None,
            accept_changed: true,
        },
        T0,
    );
    let _ = sold;
    let expiry = promo2.end_at_ms;
    let partial_cap = world.promo_aware_max_buy_price_at(sku, desired, expiry);
    let sale2 = sku_quote(&world, sku, None).expect("quote").sale_cents;
    assert!(
        partial_cap <= sale2,
        "at promo expiry bot cap must be <= promo sale ({partial_cap} vs {sale2})"
    );
    let window = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, expiry + window),
        desired
    );
    // Legacy snapshot without the persisted map still derives cooling from the
    // promo history record at natural expiry.
    let mut legacy = world.to_snapshot_value().expect("snapshot");
    legacy["vault"]
        .as_object_mut()
        .expect("vault object")
        .remove("promo_overhangs");
    let mut decoded_legacy = World::from_snapshot_value(legacy).expect("legacy decode");
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    decoded_legacy
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate legacy snapshot");
    assert!(
        decoded_legacy.promo_aware_max_buy_price_at(sku, desired, expiry + 1) <= sale2.max(1),
        "fallback promo history must still cool legacy snapshots"
    );
}

#[test]
fn otc_negotiated_sell_band_preserves_cooling_headroom_within_cap() {
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 80);
    world
        .vault
        .skus
        .entry(sku.to_string())
        .or_default()
        .target_units_micro = i64::try_from(world.vault_stock_units(sku).saturating_add(200))
        .expect("target fits i64")
        .saturating_mul(1_000_000);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    {
        let profile = world.profile_mut(&alice).expect("profile");
        profile.balances.vault_cents = 50_000_000;
        profile.balances.market_cents = 5_000_000;
    }
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    // Keep the promo allocation above the available stock so bot promo buying
    // under the lower price-aware stock scale cannot exhaust it before expiry.
    let promo = create_promo(&mut world, sku, 5_000, 200, 2);
    let (cost, sale) = buy_stack(&mut world, &alice, sku, 40);
    assert_eq!(cost, sale.saturating_mul(40));
    // This test isolates the promo-aware cooling ramp from the permanent A-1
    // promo-purchase cost-basis guard (covered by dedicated tradability tests).
    for stack in world.inventory.stacks.values_mut() {
        if stack.owner_id == alice && stack.sku == sku {
            stack.promo_purchase = false;
        }
    }
    advance_ticks_by(&mut world, 16);
    let desk = world
        .otc_desks(Some(&alice))
        .into_iter()
        .find(|desk| desk.desk == "liquidity")
        .expect("liquidity desk");
    let wallet = if desk.wallet == "market" {
        Wallet::Market
    } else {
        Wallet::Vault
    };
    world.credit_venue_wallet(
        &desk.actor_id,
        wallet,
        100_000_000,
        engine::ledger::LedgerKind::ExternalFlow,
        None,
        "test desk funding",
        world.world_time_ms,
    );
    let min_qty = u64::try_from(
        desk.min_ticket_cents
            .saturating_add(sale.saturating_sub(1))
            .saturating_div(sale.max(1))
            .max(1),
    )
    .unwrap_or(1);
    let request = OtcQuoteRequest {
        desk: "liquidity".to_string(),
        side: "sell".to_string(),
        sku: sku.to_string(),
        qty: min_qty,
        unit_price_cents: None,
    };
    let window = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    assert!(window > 0);
    world.world_time_ms = promo.end_at_ms.saturating_add(window / 2);
    assert!(
        world
            .vault_active_promo_at(sku, world.world_time_ms)
            .is_none(),
        "promo must be expired at the cooling midpoint"
    );
    let mut uncapped = world.clone();
    uncapped.vault.promos.clear();
    uncapped.vault.promo_overhangs.clear();
    let normal = uncapped
        .quote_otc(&alice, &request)
        .expect("normal otc quote");
    assert!(
        normal.quote_price_cents > sale,
        "test expects normal desk bid above promo sale"
    );

    let quote = world
        .quote_otc(&alice, &request)
        .expect("cooling otc quote");
    let expected_quote = world
        .promo_aware_max_buy_price(sku, normal.quote_price_cents)
        .max(1);
    let expected_max = world
        .promo_aware_max_buy_price(sku, normal.max_unit_price_cents)
        .max(expected_quote);
    assert_eq!(quote.quote_price_cents, expected_quote);
    assert_eq!(quote.max_unit_price_cents, expected_max);
    assert!(
        quote.max_unit_price_cents > quote.quote_price_cents,
        "cooling must preserve partial +5% negotiated headroom: max {} quote {}",
        quote.max_unit_price_cents,
        quote.quote_price_cents
    );
    assert!(
        quote.max_unit_price_cents < normal.max_unit_price_cents,
        "cooling cap {} must stay below normal negotiated band {}",
        quote.max_unit_price_cents,
        normal.max_unit_price_cents
    );

    let negotiated = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.max_unit_price_cents),
                ..request.clone()
            },
        )
        .expect("negotiated cooling quote");
    assert!(
        negotiated.executable,
        "negotiated cooling top-of-band must execute: {:?}",
        negotiated.reason
    );
    let balance_before = match wallet {
        Wallet::Market => {
            world
                .profile(&alice)
                .expect("profile")
                .balances
                .market_cents
        }
        Wallet::Vault => world.profile(&alice).expect("profile").balances.vault_cents,
    };
    world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.max_unit_price_cents),
                ..request.clone()
            },
            world.world_time_ms,
        )
        .expect("negotiated cooling execute");
    let balance_after = match wallet {
        Wallet::Market => {
            world
                .profile(&alice)
                .expect("profile")
                .balances
                .market_cents
        }
        Wallet::Vault => world.profile(&alice).expect("profile").balances.vault_cents,
    };
    let delta = balance_after.saturating_sub(balance_before);
    assert_eq!(
        delta, negotiated.sell_credit_cents,
        "cooling OTC settlement must pay exactly the negotiated top-of-band net credit"
    );

    let over = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.max_unit_price_cents.saturating_add(1)),
                ..request
            },
        )
        .expect("over-band quote");
    assert!(!over.executable);
    assert!(
        over.reason
            .as_deref()
            .is_some_and(|reason| reason.contains("outside negotiated band"))
    );
}

#[test]
fn promo_vault_checkout_print_does_not_drag_reference() {
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 10);
    let alice = world
        .create_profile("Promo Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&alice)
        .expect("profile")
        .balances
        .vault_cents = 5_000_000;
    let promo = create_promo(&mut world, sku, 5_000, 10, 1);
    let before = world
        .quote(sku, None)
        .expect("quote before")
        .reference_price_cents;
    let (_, sale) = buy_stack(&mut world, &alice, sku, 1);
    assert!(
        sale < before,
        "promo sale {sale} must be below reference {before}"
    );
    let after = world
        .quote(sku, None)
        .expect("quote after")
        .reference_price_cents;
    assert_eq!(
        after, before,
        "reference-derived promo checkout print must not move reference ({before} -> {after})"
    );
    assert!(
        world.tape.entries.iter().any(|entry| {
            entry.venue == domain::enums::Venue::VaultRetail
                && entry.related_ids.contains(&promo.id)
        }),
        "promo tape print must remain recorded"
    );
}
