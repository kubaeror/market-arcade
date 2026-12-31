//! Promo-aware bot caps, full-catalog bounds and long-book performance.

use std::time::Instant;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};
use engine::vault::pricing::instance_value_cents;
use engine::vault::sku_quote;
use engine::wanted::WantedStatus;
use engine::world::World;

use crate::common;

use super::support::*;

fn load_without_population(data_dir: &std::path::Path) -> (World, Catalog, ContentBundle) {
    let (catalog, mut content) = common::load_catalog_and_content(data_dir);
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    (world, catalog, content)
}

#[test]
fn full_production_catalog_bot_ticks_bounded_deterministic_and_restart_safe() {
    let (mut world, catalog, content) = load(&common::repository_data_dir());
    let _profile = world
        .create_profile("ProdTrader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let init_start = Instant::now();
    world.advance_ticks(1);
    let init_elapsed = init_start.elapsed();
    assert!(world.bots.initialized);
    assert!(world.bots.active_count() >= 20);
    let start = Instant::now();
    world.advance_ticks(4);
    let tick_elapsed = start.elapsed();
    println!(
        "full catalog init={init_elapsed:?} 4 bot ticks={tick_elapsed:?} active={} actions={}",
        world.bots.active_count(),
        world.bots.total_actions
    );
    let limit_ms = if cfg!(debug_assertions) {
        30_000
    } else {
        2_000
    };
    assert!(
        tick_elapsed.as_millis() < limit_ms,
        "full-catalog bot ticks too slow: {tick_elapsed:?}"
    );
    assert_bot_finance_invariants(&world);
    // Bounded per-firm actions/orders: no bot may accumulate unbounded wanted ads.
    let mut ads_per_firm: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    for ad in world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.status == WantedStatus::Open)
    {
        *ads_per_firm.entry(ad.poster_id.as_str()).or_insert(0) += 1;
    }
    for (actor, count) in ads_per_firm {
        assert!(count <= 5, "unbounded wanted ads for {actor}: {count}");
    }
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut replay = World::from_snapshot_value(snapshot).expect("decode");
    replay
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    let mut original = world;
    original.advance_ticks(4);
    replay.advance_ticks(4);
    assert_eq!(
        replay.to_snapshot_value().expect("replay"),
        original.to_snapshot_value().expect("original"),
        "restart/hydration plus identical bot ticks must be deterministic"
    );

    // Full-catalog specialist category sample: use an isolated legacy-roster
    // world (concrete curated economy without enabled liquidity desks) so the
    // sampled specialist is the only counterparty for the underpriced ask.
    let (mut original, _catalog, _content) =
        load_without_population(&common::repository_data_dir());
    original.ensure_bots_initialized(T0);
    let tick_ms = original.rules.tick_ms.max(1);
    let next_tick = u64::try_from(original.world_time_ms / tick_ms).unwrap_or(0) + 1;
    let unboxers: Vec<engine::sim::bots::BotFirm> = original
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "unboxer_alchemist")
        .cloned()
        .collect();
    assert!(!unboxers.is_empty());
    let fnv1a = |bytes: &[u8]| -> u64 {
        let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        hash
    };
    let mut best: Option<(u64, u64, engine::sim::bots::BotFirm)> = None;
    for bot in unboxers {
        let offset = domain::rng::splitmix64(original.seed ^ fnv1a(bot.id.as_bytes())) % 20;
        let wait = (20 - ((next_tick + offset) % 20)) % 20;
        if best
            .as_ref()
            .is_none_or(|(best_wait, _, _)| wait < *best_wait)
        {
            best = Some((wait, next_tick + wait, bot));
        }
    }
    let (wait, target_tick, target_bot) = best.expect("unboxer target");
    let sample_pool = original.catalog.skus_in_category("stickers");
    let tick_mix = domain::rng::splitmix64(
        original.seed
            ^ fnv1a(target_bot.id.as_bytes())
            ^ target_tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    let sample_mix = domain::rng::splitmix64(tick_mix ^ fnv1a(b"stickers"));
    let sample_sku = sample_pool
        .get(
            usize::try_from(sample_mix % u64::try_from(sample_pool.len()).unwrap_or(1))
                .unwrap_or(0),
        )
        .cloned()
        .expect("sampled specialist sku");
    let seller = original
        .create_profile(
            "ProdSpecSeller",
            Difficulty::Standard,
            None,
            original.world_time_ms,
        )
        .expect("seller")
        .id;
    let keep = vec![target_bot.id.clone()];
    isolate_other_bots(&mut original, &keep);
    if let Some(bot) = original.bots.bots.get_mut(&target_bot.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    fund_bot(
        &mut original,
        &target_bot.actor_id,
        Wallet::Market,
        500_000_000,
    );
    fund_bot(
        &mut original,
        &target_bot.actor_id,
        Wallet::Vault,
        500_000_000,
    );
    let fair = original
        .quote(&sample_sku, None)
        .expect("quote")
        .fvm_cents
        .max(1);
    let ask = (fair * 6 / 10).max(1);
    original
        .mint_stack(&seller, &sample_sku, 1, fair, "test", None, None)
        .expect("seller stack");
    let _ = seller_order(&mut original, &seller, &sample_sku, ask, None);
    let before_units = bot_specialist_units(&original, &target_bot.actor_id, &sample_sku);
    original.advance_ticks(wait + 1);
    let after_units = bot_specialist_units(&original, &target_bot.actor_id, &sample_sku);
    assert!(
        after_units > before_units,
        "full-production category-sampled specialist {sample_sku} must be considered/bought"
    );
    assert_bot_finance_invariants(&original);
}

#[test]
fn deeper_bot_paths_respect_promo_caps_and_no_free_money_invariants() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    let whale = find_bot(&world, "whale");
    let unboxer = find_bot(&world, "unboxer_alchemist");
    let keep = vec![collector.id.clone(), whale.id.clone(), unboxer.id.clone()];
    isolate_other_bots(&mut world, &keep);
    for bot_id in [&collector.id, &whale.id, &unboxer.id] {
        if let Some(bot) = world.bots.bots.get_mut(bot_id) {
            bot.weekly_budget_cents = 500_000_000;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
    }
    fund_bot(&mut world, &collector.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &collector.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &whale.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    world.wanted.ads.clear();

    // Promo on unique focus SKU: collector/whale demand must be capped.
    let unique = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 1_000)
        .map(|(sku, _)| sku.clone())
        .expect("unique");
    let promo_sale = sku_quote(&world, &unique, None)
        .expect("quote")
        .sale_cents
        .min(world.sku_fvm_cents(&unique).max(1));
    let discount = 3_000u64;
    let reference = world
        .quote(&unique, None)
        .expect("quote")
        .reference_price_cents
        .max(1);
    let promo_discount = promo_sale.saturating_sub(1).max(0);
    let _ = promo_discount;
    let _promo = world
        .create_vault_promo(
            &unique,
            "scheduled",
            discount,
            50,
            world.world_time_ms,
            world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    let cap = world.promo_aware_max_buy_price(&unique, i64::MAX / 4);
    assert!(cap < reference, "promo cap must bind below reference");
    if let Some(bot) = world.bots.bots.get_mut(&collector.id) {
        bot.focus_skus = vec![unique.clone()];
    }
    if let Some(bot) = world.bots.bots.get_mut(&whale.id) {
        bot.focus_skus = vec![unique.clone()];
    }
    // Promo container: low EV must not be bought/opened even though promo is cheap.
    let container_sku = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| {
            !container.requires_key
                && !container.drop_table.is_empty()
                && world
                    .catalog
                    .sku(&container.sku)
                    .is_some_and(|meta| !meta.seed_price_cents.eq(&0))
        })
        .map(|container| container.sku.clone())
        .expect("container");
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![container_sku.clone()];
    }
    let _container_promo = world
        .create_vault_promo(
            &container_sku,
            "scheduled",
            5_000,
            50,
            world.world_time_ms,
            world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    let promo_qty_before: u64 = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.sku == container_sku)
        .map(|promo| promo.qty_sold)
        .sum();
    let unboxer_vault_before = world.venue_balance(&unboxer.actor_id, Wallet::Vault);
    let collector_vault_before = world.venue_balance(&collector.actor_id, Wallet::Vault);
    let mut max_cap = cap;
    let mut whale_bid_observed = None;
    // T40 derived prices move every tick, so the promo-aware cap based on the
    // live reference moves too; track the maximum allowed cap across ticks and
    // assert every observed bot bid/ad stayed within the cap active then.
    for _ in 0..60 {
        world.advance_ticks(1);
        let current_cap = world.promo_aware_max_buy_price(&unique, i64::MAX / 4);
        max_cap = max_cap.max(current_cap);
        for order in world.market.orders.values().filter(|order| {
            order.status.is_open()
                && order.side == OrderSide::Buy
                && order.owner_id == whale.actor_id
                && order.sku == unique
        }) {
            let price = order.price_cents.unwrap_or(0);
            // Orders placed during bots run before the following market tick
            // advances derived reference; allow the max cap active over the
            // window but never anything above it.
            assert!(
                price <= max_cap,
                "whale bid {price} above max observed promo cap {max_cap}"
            );
            whale_bid_observed.get_or_insert_with(|| order.clone());
        }
    }
    for order in world.market.orders.values().filter(|order| {
        order.status.is_open()
            && order.side == OrderSide::Buy
            && matches!(
                order.owner_id.as_str(),
                id if id == collector.actor_id || id == whale.actor_id
            )
    }) {
        if order.sku == unique {
            assert!(
                order.price_cents.unwrap_or(0) <= max_cap,
                "bot buy order above promo cap"
            );
        }
    }
    let mut collector_ad_seen = false;
    for ad in world.wanted.ads.values().filter(|ad| {
        ad.status == WantedStatus::Open
            && (ad.poster_id == collector.actor_id || ad.poster_id == whale.actor_id)
            && ad.criteria.sku.as_deref() == Some(unique.as_str())
    }) {
        if ad.poster_id == collector.actor_id {
            collector_ad_seen = true;
        }
        assert!(
            ad.price_per_unit_cents <= max_cap,
            "bot wanted ad above promo cap"
        );
    }
    assert!(
        collector_ad_seen,
        "collector must post targeted promo wanted demand within cap"
    );
    let whale_bid = whale_bid_observed.or_else(|| {
        world
            .market
            .orders
            .values()
            .find(|order| {
                order.owner_id == whale.actor_id
                    && order.status.is_open()
                    && order.side == OrderSide::Buy
                    && order.sku == unique
            })
            .cloned()
    });
    assert!(
        whale_bid.is_some(),
        "whale must place targeted promo market bid"
    );
    if let Some(order) = whale_bid {
        assert!(order.price_cents.unwrap_or(0) <= max_cap);
    }
    let promo_qty_after: u64 = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.sku == container_sku)
        .map(|promo| promo.qty_sold)
        .sum();
    assert_eq!(
        promo_qty_after, promo_qty_before,
        "unboxer must not buy negative-EV promo container"
    );
    let recorded_sale_proceeds: i64 = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.seller_id == unboxer.actor_id && entry.sku != container_sku)
        .map(|entry| entry.gross_cents.max(0))
        .fold(0i64, i64::saturating_add);
    assert!(
        world.venue_balance(&unboxer.actor_id, Wallet::Vault)
            <= unboxer_vault_before.saturating_add(recorded_sale_proceeds),
        "unboxer must not increase Vault beyond recorded non-container sale proceeds"
    );
    assert!(
        !world.tape.entries.iter().any(|entry| {
            entry.venue == domain::enums::Venue::VaultRetail
                && entry.buyer_id == unboxer.actor_id
                && entry.sku == container_sku
        }),
        "unboxer must not buy low-EV promo container from Vault"
    );
    // No bot self-trades/washes and new demand does not mint external inflow.
    for entry in &world.tape.entries {
        assert_ne!(entry.buyer_id, entry.seller_id, "self/wash trade printed");
        assert!(
            !(entry.buyer_id.starts_with("bot_") && entry.buyer_id == entry.seller_id),
            "wash"
        );
    }
    assert_eq!(
        world
            .bots
            .bots
            .get(&collector.id)
            .map_or(0, |bot| bot.external_inflow_cents),
        world
            .bots
            .bots
            .get(&collector.id)
            .map_or(0, |bot| bot.initial_capital_cents),
        "collector demand uses only finite capital"
    );
    // Collector Vault funds moved into wanted escrow (or spent on ads) but not negative.
    assert!(world.venue_balance(&collector.actor_id, Wallet::Vault) <= collector_vault_before);
    assert_bot_finance_invariants(&world);
}

#[test]
fn new_deep_paths_respect_promo_caps_for_sniper_and_specialist() {
    let mut world = clean_world();
    let seller = world
        .create_profile("PromoSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let sniper = find_bot(&world, "sniper");
    isolate_other_bots(&mut world, std::slice::from_ref(&sniper.id));
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &sniper.actor_id, Wallet::Market, 500_000_000);
    let unique = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 500)
        .map(|(sku, _)| sku.clone())
        .expect("unique");
    let meta = world.catalog.sku(&unique).cloned().expect("meta");
    let instance = world
        .mint_instance(
            &seller,
            &unique,
            meta.min_float_micro.unwrap_or(0),
            meta.wear.clone(),
            meta.edition.clone(),
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    let _promo = world
        .create_vault_promo(
            &unique,
            "scheduled",
            5_000,
            50,
            world.world_time_ms,
            world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    let fair = instance_value_cents(
        &world,
        world.inventory.instances.get(&instance).expect("instance"),
    );
    let cap = world.promo_aware_max_buy_price(&unique, fair);
    let over_cap_ask = (cap.saturating_add(fair) / 2).max(cap + 1);
    let order = seller_order(
        &mut world,
        &seller,
        &unique,
        over_cap_ask,
        Some(vec![instance.clone()]),
    );
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.focus_skus = vec![unique.clone()];
    }
    for _ in 0..12 {
        world.advance_ticks(1);
    }
    assert_eq!(
        world
            .inventory
            .instances
            .get(&instance)
            .map(|inst| inst.owner_id.clone()),
        Some(seller.clone()),
        "sniper must not buy above promo-aware cap"
    );
    world
        .cancel_order(&seller, &order, world.world_time_ms)
        .expect("cancel over-cap ask");

    // Specialist path: promo-capped sticker ask above cap is rejected.
    let mut spec_world = clean_world();
    let sticker_seller = spec_world
        .create_profile("SpecSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    spec_world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&spec_world, "unboxer_alchemist");
    isolate_other_bots(&mut spec_world, std::slice::from_ref(&unboxer.id));
    spec_world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = spec_world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(
        &mut spec_world,
        &unboxer.actor_id,
        Wallet::Market,
        500_000_000,
    );
    let sticker = spec_world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            spec_world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker");
    let sticker_meta = spec_world.catalog.sku(&sticker).cloned().expect("meta");
    let _promo = spec_world
        .create_vault_promo(
            &sticker,
            "scheduled",
            5_000,
            50,
            spec_world.world_time_ms,
            spec_world.world_time_ms + 2 * DAY,
        )
        .expect("promo");
    spec_world
        .mint_stack(
            &sticker_seller,
            &sticker,
            1,
            sticker_meta.seed_price_cents,
            "test",
            None,
            None,
        )
        .expect("seller stack");
    let spec_ask = (sticker_meta.seed_price_cents * 8 / 10).max(1);
    let _ = seller_order(&mut spec_world, &sticker_seller, &sticker, spec_ask, None);
    if let Some(bot) = spec_world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sticker.clone()];
    }
    for _ in 0..26 {
        spec_world.advance_ticks(1);
    }
    assert!(
        !spec_world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == unboxer.actor_id && stack.sku == sticker),
        "specialist must not buy sticker above promo-aware cap"
    );
    assert_bot_finance_invariants(&spec_world);
}

#[test]
fn bots_bounded_with_long_inventory_and_order_book() {
    let mut world = clean_world();
    let _profile = world
        .create_profile("LongBook", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.ensure_bots_initialized(T0);
    let collector = find_bot(&world, "collector_fund");
    let unboxer = find_bot(&world, "unboxer_alchemist");
    let keep = vec![collector.id.clone(), unboxer.id.clone()];
    isolate_other_bots(&mut world, &keep);
    world.bots.initialized_tick = Some(u64::MAX);
    for bot_id in [&collector.id, &unboxer.id] {
        if let Some(bot) = world.bots.bots.get_mut(bot_id) {
            bot.weekly_budget_cents = 500_000_000;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
    }
    fund_bot(&mut world, &collector.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &collector.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    let sticker_pool: Vec<String> = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .take(40)
        .cloned()
        .collect();
    assert!(!sticker_pool.is_empty());
    for index in 0..1_500usize {
        let sku = &sticker_pool[index % sticker_pool.len()];
        let meta = world.catalog.sku(sku).cloned().expect("meta");
        world
            .mint_stack(
                &collector.actor_id,
                sku,
                1,
                meta.seed_price_cents.max(1),
                "bot_initial",
                None,
                None,
            )
            .expect("inventory stack");
    }
    let dummy_sku = sticker_pool[0].clone();
    let base_seq = world.market.next_seq;
    for index in 0..2_000u64 {
        let id = format!("ord_long_{index:06}");
        world.market.orders.insert(
            id.clone(),
            Order {
                id,
                owner_id: format!("long_book_owner_{}", index % 8),
                sku: dummy_sku.clone(),
                side: OrderSide::Sell,
                kind: OrderKind::Limit,
                price_cents: Some(9_999_999),
                qty: 1,
                remaining_qty: 1,
                filled_qty: 0,
                filled_notional_cents: 0,
                status: OrderStatus::Open,
                created_at_ms: world.world_time_ms,
                updated_at_ms: world.world_time_ms,
                seq: base_seq.saturating_add(index),
                ladder_id: None,
                iceberg_id: None,
                escrow: OrderEscrow::default(),
                budget_charged_cents: 0,
                budget_week: 0,
            },
        );
    }
    world.market.next_seq = base_seq.saturating_add(2_000);
    world.market.rebuild_book_index();
    let start = Instant::now();
    world.advance_ticks(72);
    let elapsed = start.elapsed();
    println!("long inventory/order-book 72 ticks: {elapsed:?}");
    // Debug builds run this workload in parallel with the rest of bots_deep;
    // contention can push the same ~10-12s isolated run to ~23-28s. Keep a
    // meaningful parallel-aware debug budget while release stays strict.
    let limit_ms = if cfg!(debug_assertions) {
        60_000
    } else {
        3_000
    };
    assert!(
        elapsed.as_millis() < limit_ms,
        "long inventory/order-book bot ticks too slow: {elapsed:?}"
    );
    // Collector bounded duplicate listings and wanted ads remain capped.
    let collector_ads = world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.poster_id == collector.actor_id && ad.status == WantedStatus::Open)
        .count();
    assert!(collector_ads <= 5, "got {collector_ads} collector ads");
    let collector_sells = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id == collector.actor_id
                && order.side == OrderSide::Sell
                && order.status.is_open()
        })
        .count();
    assert!(
        collector_sells <= 24,
        "duplicate disposal must stay bounded, got {collector_sells}"
    );
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let open_orders = world
            .market
            .orders
            .values()
            .filter(|order| order.owner_id == bot.actor_id && order.status.is_open())
            .count();
        assert!(
            open_orders <= 40,
            "{} accumulated unbounded open orders: {open_orders}",
            bot.id
        );
    }
    assert_bot_finance_invariants(&world);
}
