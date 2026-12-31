//! Sniper valuation limits and partial-quantity relist basis.

use domain::enums::{Difficulty, Wallet};
use engine::inventory::AppliedSticker;
use engine::market::{OrderSide, OrderStatus, SkuMarketState};
use engine::valuation::mul_div_sat;
use engine::vault::pricing::{instance_cashout_value_cents, instance_value_cents};

use super::support::*;

#[test]
fn sniper_variant_valuation_respects_cashout_lock_and_fee_floor() {
    let mut world = clean_world();
    let seller = world
        .create_profile("Seller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let sniper = find_bot(&world, "sniper");
    isolate_other_bots(&mut world, std::slice::from_ref(&sniper.id));
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &sniper.actor_id, Wallet::Market, 500_000_000);

    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.min_float_micro.is_some())
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique skin");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    let sticker = world
        .catalog
        .skus_in_category("stickers")
        .first()
        .cloned()
        .expect("sticker sku");
    {
        let sticker_state = SkuMarketState::seeded(50_000);
        world.market.skus.insert(sticker.clone(), sticker_state);
    }
    let instance_id = world
        .mint_instance(
            &seller,
            &sku,
            meta.min_float_micro.unwrap_or(0),
            meta.wear.clone(),
            meta.edition.clone(),
            10,
            "test_seller",
            None,
            None,
        )
        .expect("mint seller instance");
    if let Some(instance) = world.inventory.instances.get_mut(&instance_id) {
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
        instance.pattern_seed = Some(7);
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: sticker,
            applied_at_ms: T0,
            cost_basis_cents: 1,
        });
    }
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .cloned()
        .expect("instance");
    let fair = instance_value_cents(&world, &instance);
    let cashout = instance_cashout_value_cents(&world, &instance);
    assert!(
        fair > cashout,
        "display sticker uplift must exceed cashout cap"
    );

    // Between the cashout limit and display fair value: must not buy.
    let ask_too_high = cashout + (fair - cashout) / 2;
    let order_high = seller_order(
        &mut world,
        &seller,
        &sku,
        ask_too_high,
        Some(vec![instance_id.clone()]),
    );
    for _ in 0..12 {
        world.advance_ticks(1);
        if world
            .inventory
            .instances
            .get(&instance_id)
            .is_some_and(|inst| inst.owner_id != seller)
        {
            break;
        }
    }
    assert_eq!(
        world
            .inventory
            .instances
            .get(&instance_id)
            .map(|inst| inst.owner_id.clone()),
        Some(seller.clone()),
        "sniper must respect attribute cashout limit and refuse overpaying above it"
    );
    world
        .cancel_order(&seller, &order_high, world.world_time_ms)
        .expect("cancel high ask");

    // Clearly underpriced below cashout: sniper buys after taking the book.
    let ask = (cashout * 8 / 10).max(1);
    let seller_cash_before = world.venue_balance(&seller, Wallet::Market);
    let _relist_ask = seller_order(
        &mut world,
        &seller,
        &sku,
        ask,
        Some(vec![instance_id.clone()]),
    );
    let mut bought = false;
    for _ in 0..24 {
        world.advance_ticks(1);
        if world
            .inventory
            .instances
            .get(&instance_id)
            .is_some_and(|inst| inst.owner_id == sniper.actor_id && inst.source == "market")
        {
            bought = true;
            break;
        }
    }
    assert!(bought, "sniper should buy underpriced variant offer");
    let owned = world
        .inventory
        .instances
        .get(&instance_id)
        .cloned()
        .expect("owned");
    assert!(
        owned
            .unlock_at_ms
            .is_some_and(|until| until > world.world_time_ms),
        "purchase lock applies to bought variant"
    );
    assert_eq!(
        owned.lock_scope,
        domain::enums::LockScope::NonMarket,
        "Market acquisition blocks Platform 2 only"
    );
    // Same-platform Market relist is unlocked immediately; no need to wait
    // for the Platform 2 purchase lock to expire.
    let mut relisted = false;
    for _ in 0..20 {
        world.advance_ticks(1);
        if world.market.orders.values().any(|order| {
            order.owner_id == sniper.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
                && order.escrow.instance_ids.contains(&instance_id)
        }) {
            relisted = true;
            break;
        }
    }
    assert!(relisted, "sniper relists variant on Market");
    let relist = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == sniper.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
                && order.escrow.instance_ids.contains(&instance_id)
        })
        .cloned()
        .expect("sniper relist");
    let price = relist.price_cents.expect("limit price");
    let fee = world.seller_fee_cents(&sniper.actor_id, price);
    assert!(
        price.saturating_sub(fee) >= owned.cost_basis_cents.max(ask),
        "relist price {price} minus fee {fee} must cover basis {}",
        owned.cost_basis_cents
    );
    assert_eq!(
        world.venue_balance(&seller, Wallet::Market),
        seller_cash_before + ask - world.seller_fee_cents(&seller, ask),
        "market purchase transfers buyer cash to seller minus fee only"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn sniper_stack_relist_uses_prorated_basis_for_partial_quantity() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let sniper = find_bot(&world, "sniper");
    isolate_other_bots(&mut world, std::slice::from_ref(&sniper.id));
    world.bots.initialized_tick = Some(u64::MAX);
    let owned_ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == sniper.actor_id)
        .map(|stack| stack.id.clone())
        .collect();
    for id in owned_ids {
        world.inventory.stacks.remove(&id);
    }
    let owned_instances: Vec<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == sniper.actor_id)
        .map(|instance| instance.id.clone())
        .collect();
    for id in owned_instances {
        world.inventory.instances.remove(&id);
    }
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    let sku = world
        .catalog
        .skus_in_category("stickers")
        .first()
        .cloned()
        .expect("sticker");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    let basis = meta.seed_price_cents.saturating_mul(5).max(1);
    world
        .mint_stack(
            &sniper.actor_id,
            &sku,
            5,
            basis,
            "test_duplicate",
            None,
            None,
        )
        .expect("sniper stack");
    let mut listing = None;
    for _ in 0..12 {
        world.advance_ticks(1);
        listing = world
            .market
            .orders
            .values()
            .find(|order| {
                order.owner_id == sniper.actor_id
                    && order.sku == sku
                    && order.side == OrderSide::Sell
                    && order.status != OrderStatus::Cancelled
            })
            .cloned();
        if listing.is_some() {
            break;
        }
    }
    let listing = listing.expect("sniper stack relist");
    assert!((1..=2).contains(&listing.qty));
    let price = listing.price_cents.expect("price");
    let net = price - world.seller_fee_cents(&sniper.actor_id, price);
    let prorated = mul_div_sat(basis, i64::try_from(listing.qty).unwrap_or(1), 5);
    assert!(
        net.saturating_mul(i64::try_from(listing.qty).unwrap_or(1)) >= prorated,
        "sniper partial relist must cover prorated basis"
    );
    assert!(
        price < basis,
        "sniper partial relist must not inherit whole-stack basis"
    );
    assert_bot_finance_invariants(&world);
}
