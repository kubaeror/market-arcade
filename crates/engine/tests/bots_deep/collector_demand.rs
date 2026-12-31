//! Collector/whale targeted demand and duplicate-stack listing behavior.

use std::collections::BTreeSet;

use domain::enums::Wallet;
use engine::market::OrderSide;
use engine::valuation::mul_div_sat;
use engine::wanted::WantedStatus;

use super::support::*;

#[test]
fn collector_and_whale_target_souvenirs_collections_crafts_and_boosters() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    let whale = find_bot(&world, "whale");
    let keep = vec![collector.id.clone(), whale.id.clone()];
    isolate_other_bots(&mut world, &keep);
    for bot_id in [&collector.id, &whale.id] {
        if let Some(bot) = world.bots.bots.get_mut(bot_id) {
            bot.weekly_budget_cents = 500_000_000;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
    }
    fund_bot(&mut world, &collector.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &collector.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &whale.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &whale.actor_id, Wallet::Vault, 500_000_000);
    world.wanted.ads.clear();

    // Seed a collection holding for collection completion.
    let collection = world
        .catalog
        .collection_skus
        .iter()
        .find(|(_, skus)| {
            skus.len() >= 2
                && skus
                    .iter()
                    .any(|sku| world.catalog.sku(sku).is_some_and(|meta| !meta.stackable))
        })
        .map(|(collection, skus)| (collection.clone(), skus.clone()))
        .expect("collection");
    let owned_sku = collection
        .1
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| !meta.stackable && meta.min_float_micro.is_some())
        })
        .or_else(|| {
            collection
                .1
                .iter()
                .find(|sku| world.catalog.sku(sku).is_some_and(|meta| !meta.stackable))
        })
        .cloned()
        .or_else(|| collection.1.first().cloned())
        .expect("owned sku");
    let owned_meta = world.catalog.sku(&owned_sku).cloned().expect("meta");
    if owned_meta.stackable {
        world
            .mint_stack(&collector.actor_id, &owned_sku, 1, 100, "test", None, None)
            .expect("seed collection stack");
    } else {
        world
            .mint_instance(
                &collector.actor_id,
                &owned_sku,
                owned_meta.min_float_micro.unwrap_or(0),
                owned_meta.wear.clone(),
                owned_meta.edition.clone(),
                100,
                "test",
                None,
                None,
            )
            .expect("seed collection instance");
    }

    let souvenir = world
        .catalog
        .skus_in_edition("souvenir")
        .first()
        .cloned()
        .expect("curated souvenir sku");
    if let Some(bot) = world.bots.bots.get_mut(&collector.id) {
        bot.focus_skus = vec![souvenir.clone()];
    }
    // Collector needs up to 5 cadence windows to fill bounded ad goals.
    for _ in 0..140 {
        world.advance_ticks(1);
        let ads: Vec<_> = world
            .wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == collector.actor_id && ad.status == WantedStatus::Open)
            .collect();
        if ads.iter().any(|ad| ad.title == "Collection completion")
            && ads.iter().any(|ad| ad.title == "Booster pack demand")
            && ads.iter().any(|ad| ad.title == "Rare craft demand")
            && ads.iter().any(|ad| {
                ad.criteria.sku.as_deref() == Some(souvenir.as_str())
                    && ad.criteria.edition.as_deref() == Some("souvenir")
            })
        {
            break;
        }
    }
    let ads: Vec<_> = world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.poster_id == collector.actor_id && ad.status == WantedStatus::Open)
        .collect();
    assert!(
        ads.iter().any(|ad| {
            ad.criteria.sku.as_deref() == Some(souvenir.as_str())
                && ad.criteria.edition.as_deref() == Some("souvenir")
        }),
        "collector targets souvenir edition"
    );
    let owned_collections: BTreeSet<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == collector.actor_id)
        .filter_map(|instance| world.catalog.sku(&instance.sku)?.collection.clone())
        .chain(
            world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == collector.actor_id)
                .filter_map(|stack| world.catalog.sku(&stack.sku)?.collection.clone()),
        )
        .collect();
    assert!(
        ads.iter().any(|ad| {
            ad.title == "Collection completion"
                && ad.criteria.sku.as_deref().is_some_and(|sku| {
                    world.catalog.sku(sku).is_some_and(|meta| {
                        meta.collection
                            .as_deref()
                            .is_some_and(|collection| owned_collections.contains(collection))
                    })
                })
        }),
        "collector targets missing collection SKU from an owned collection"
    );
    assert!(
        ads.iter().any(|ad| {
            ad.title == "Rare craft demand"
                && (ad.criteria.pattern_tier.is_some() || ad.criteria.float_max_micro.is_some())
        }),
        "collector posts rare craft criteria"
    );
    assert!(
        ads.iter().any(|ad| ad.title == "Booster pack demand"
            && ad
                .criteria
                .sku
                .as_deref()
                .is_some_and(|sku| world.catalog.container_by_sku(sku).is_some())),
        "collector targets booster/container demand"
    );
    assert!(
        ads.len() <= 5,
        "collector wanted ads are bounded, got {}",
        ads.len()
    );
    for ad in &ads {
        assert!(ad.price_per_unit_cents <= 500_000_000);
        assert!(ad.escrow_remaining_cents >= 0);
    }
    assert_bot_finance_invariants(&world);

    // Whale targeted demand: focus container -> booster market bid, then other targets.
    // The collector warm-up above also advances whale ticks, so the whale may
    // already sit at WHALE_MAX_OPEN_TARGET_ORDERS resting bids from its seeded
    // focus/hot targets. Cancel those open orders first so this focus override
    // exercises the targeted booster demand from a clean open-order budget.
    let whale_open_orders: Vec<String> = world
        .market
        .orders
        .values()
        .filter(|order| order.owner_id == whale.actor_id && order.status.is_open())
        .map(|order| order.id.clone())
        .collect();
    let cancel_now_ms = world.world_time_ms;
    for order_id in whale_open_orders {
        world
            .cancel_order(&whale.actor_id, &order_id, cancel_now_ms)
            .expect("cancel whale open order before focus override");
    }
    let container_sku = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| !container.drop_table.is_empty())
        .map(|container| container.sku.clone())
        .expect("container sku");
    if let Some(bot) = world.bots.bots.get_mut(&whale.id) {
        bot.focus_skus = vec![container_sku.clone()];
    }
    let external_before = world
        .bots
        .bots
        .get(&whale.id)
        .map_or(0, |bot| bot.external_inflow_cents);
    for _ in 0..80 {
        world.advance_ticks(1);
        if world.market.orders.values().any(|order| {
            order.owner_id == whale.actor_id
                && order.side == OrderSide::Buy
                && order.status.is_open()
                && order.sku == container_sku
        }) {
            break;
        }
    }
    let bid = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == whale.actor_id
                && order.side == OrderSide::Buy
                && order.status.is_open()
                && order.sku == container_sku
        })
        .cloned()
        .expect("whale booster market bid");
    assert!(bid.price_cents.unwrap_or(0) > 0);
    assert_eq!(
        world
            .bots
            .bots
            .get(&whale.id)
            .map_or(0, |bot| bot.external_inflow_cents),
        external_before,
        "targeted demand cannot create external inflow/faucet funds"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn collector_lists_duplicate_specialist_excess_fee_aware() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    isolate_other_bots(&mut world, std::slice::from_ref(&collector.id));
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&collector.id) {
        bot.focus_skus = vec![];
    }
    let owned_stack_ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == collector.actor_id)
        .map(|stack| stack.id.clone())
        .collect();
    for id in owned_stack_ids {
        world.inventory.stacks.remove(&id);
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
            &collector.actor_id,
            &sku,
            5,
            basis,
            "test_duplicate",
            None,
            None,
        )
        .expect("collector duplicate stack");
    let mut listed = None;
    for _ in 0..25 {
        world.advance_ticks(1);
        listed = world
            .market
            .orders
            .values()
            .find(|order| {
                order.owner_id == collector.actor_id
                    && order.sku == sku
                    && order.side == OrderSide::Sell
                    && order.status.is_open()
            })
            .cloned();
        if listed.is_some() {
            break;
        }
    }
    let listing = listed.expect("collector duplicate sell listing");
    assert!((1..=2).contains(&listing.qty));
    let price = listing.price_cents.expect("price");
    let net = price - world.seller_fee_cents(&collector.actor_id, price);
    let prorated_basis = mul_div_sat(basis, i64::try_from(listing.qty).unwrap_or(1), 5);
    assert!(
        net.saturating_mul(i64::try_from(listing.qty).unwrap_or(1)) >= prorated_basis,
        "duplicate listing price must respect prorated fee-aware basis"
    );
    assert!(
        price < basis,
        "partial stack listing must not inherit whole-stack fee basis (price {price} basis {basis})"
    );
    assert_bot_finance_invariants(&world);
}
