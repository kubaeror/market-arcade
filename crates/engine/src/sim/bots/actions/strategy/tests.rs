#![allow(clippy::wildcard_imports)]

use std::collections::BTreeMap;

use domain::catalog::parse_catalog;
use domain::content::{CONTENT_FILES, parse_content};
use domain::enums::Difficulty;

use super::*;
use crate::ledger::LedgerKind;
use crate::market::SkuMarketState;
use crate::market::requests::OrderRequest;
use crate::world::initialize_new_world;

const T0: i64 = 1_700_006_400_000;

fn load_world() -> World {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
    let catalog = parse_catalog(&catalog_text).expect("catalog parses");
    let documents = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = data_dir.join("content").join(format!("{stem}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            (stem.to_string(), text)
        })
        .collect::<BTreeMap<_, _>>();
    let content = parse_content(&documents).expect("content parses");
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    world.rules.booms.enabled = false;
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.world_events.content.promo_campaigns.clear();
    world
}

fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

fn unique_sku(world: &World) -> String {
    world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.min_float_micro.is_some())
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique sku")
}

fn mint_unique(world: &mut World, owner: &str, sku: &str) -> String {
    let meta = world.catalog.sku(sku).cloned().expect("meta");
    world
        .mint_instance(
            owner,
            sku,
            meta.min_float_micro.unwrap_or(0),
            meta.wear.clone(),
            meta.edition.clone(),
            100,
            "test",
            None,
            None,
        )
        .expect("mint instance")
}

fn place_ask(world: &mut World, seller: &str, sku: &str, price: i64, instance_id: &str) -> String {
    let outcome = world
        .place_order(
            seller,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.to_string(),
                price_cents: Some(price),
                qty: 1,
                instance_ids: Some(vec![instance_id.to_string()]),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("ask");
    outcome.order.id
}

#[test]
fn bot_target_price_responds_to_fundamental_pressure_deterministically() {
    let mut world = load_world();
    let firm = BotFirm::default();
    let sku = unique_sku(&world);
    let before = world.bot_target_price_cents(&firm, &sku, 10_500);
    assert!(before > 0);
    assert_eq!(before, world.bot_target_price_cents(&firm, &sku, 10_500));
    world.record_fundamental_flow(&sku, 0, 2, 0);
    let pressure = world.fundamental_pressure_bps(&sku);
    assert!(pressure > 0);
    let after = world.bot_target_price_cents(&firm, &sku, 10_500);
    assert!(
        after >= before,
        "scarcity pressure must not lower bot targets"
    );
    assert!(world.bot_fundamental_pressure_guard_bps(&sku) > 0);

    // Disabled fundamentals are fully neutral: fair value is plain FVM,
    // guards are zero and flow recording is skipped.
    let mut disabled = load_world();
    disabled.rules.simulation.fundamentals.enabled = false;
    let disabled_sku = unique_sku(&disabled);
    let fvm = disabled.sku_fvm_cents(&disabled_sku).max(1);
    assert_eq!(disabled.bot_fundamental_fair_cents(&disabled_sku), fvm);
    let target_before = disabled.bot_target_price_cents(&firm, &disabled_sku, 10_500);
    disabled.record_fundamental_flow(&disabled_sku, 0, 2, 0);
    assert!(disabled.fundamental_flow(&disabled_sku).is_none());
    assert_eq!(disabled.fundamental_pressure_bps(&disabled_sku), 0);
    assert_eq!(
        disabled.bot_fundamental_pressure_guard_bps(&disabled_sku),
        0
    );
    assert_eq!(
        disabled.bot_target_price_cents(&firm, &disabled_sku, 10_500),
        target_before
    );
    let anchor = disabled.fundamental_anchor(&disabled_sku);
    assert_eq!(anchor.anchor_cents, anchor.market_fvm_cents);
    assert_eq!(anchor.inputs.market_weight_bps, 10_000);
}

#[test]
fn bot_book_cache_tracks_all_asks_cancellations_fills_and_own_asks() {
    let mut world = load_world();
    let seller_a = profile(&mut world, "SellerA");
    let seller_b = profile(&mut world, "SellerB");
    let seller_c = profile(&mut world, "SellerC");
    let buyer = profile(&mut world, "Buyer");
    if let Some(profile) = world.profile_mut(&buyer) {
        profile.balances.market_cents = 1_000_000;
    }
    let sku = unique_sku(&world);
    let inst_a = mint_unique(&mut world, &seller_a, &sku);
    let inst_b = mint_unique(&mut world, &seller_b, &sku);
    let ask_a = place_ask(&mut world, &seller_a, &sku, 1_000, &inst_a);
    let ask_b = place_ask(&mut world, &seller_b, &sku, 1_100, &inst_b);
    world.bot_book_cache_init();
    let (price, instance) = world
        .bot_best_ask_instance(&sku, "taker")
        .expect("best ask");
    assert_eq!(price, 1_000);
    assert_eq!(instance.id, inst_a);
    // The owner's own best ask must be skipped for the next eligible ask.
    let (price_own, instance_own) = world
        .bot_best_ask_instance(&sku, &seller_a)
        .expect("next eligible");
    assert_eq!(price_own, 1_100);
    assert_eq!(instance_own.id, inst_b);
    // Cancelling the best ask reveals the next ask through the owner clear.
    world
        .cancel_order(&seller_a, &ask_a, world.world_time_ms)
        .expect("cancel best");
    world.bot_book_cache_clear_owner(&seller_a);
    let (price_next, instance_next) = world
        .bot_best_ask_instance(&sku, "taker")
        .expect("next ask after cancel");
    assert_eq!(price_next, 1_100);
    assert_eq!(instance_next.id, inst_b);
    // While the SKU is dirty/invalidated, another owner placing a worse ask
    // must not replace the still-cheaper existing ask.
    let ask_a2 = place_ask(&mut world, &seller_a, &sku, 1_200, &inst_a);
    world.bot_book_cache_note_placed(&ask_a2);
    let (price_dirty, instance_dirty) = world
        .bot_best_ask_instance(&sku, "taker")
        .expect("dirty fallback best");
    assert_eq!(price_dirty, 1_100);
    assert_eq!(instance_dirty.id, inst_b);
    // A clean cache merges a newly placed better ask into the full sorted list.
    world.bot_book_cache_init();
    let inst_c = mint_unique(&mut world, &seller_c, &sku);
    let ask_c = place_ask(&mut world, &seller_c, &sku, 900, &inst_c);
    world.bot_book_cache_note_placed(&ask_c);
    let (price_c, instance_c) = world
        .bot_best_ask_instance(&sku, "taker")
        .expect("new best");
    assert_eq!(price_c, 900);
    assert_eq!(instance_c.id, inst_c);
    // Filling the best ask invalidates it and leaves the next ask visible.
    let outcome = world
        .place_order(
            &buyer,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(900),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("market buy");
    assert_eq!(outcome.trades.len(), 1);
    world.bot_book_cache_note_trades(&outcome.trades);
    let (price_after_fill, instance_after_fill) = world
        .bot_best_ask_instance(&sku, "taker")
        .expect("next ask after fill");
    assert_eq!(price_after_fill, 1_100);
    assert_eq!(instance_after_fill.id, inst_b);
    let _ = (ask_b, ask_a2, ask_c);
}

#[test]
fn bot_book_cache_aggregates_duplicate_owner_sku_and_sorts_all_asks() {
    let mut world = load_world();
    let seller_a = profile(&mut world, "DupSellerA");
    let seller_b = profile(&mut world, "DupSellerB");
    let buyer = profile(&mut world, "DupBuyer");
    if let Some(profile) = world.profile_mut(&buyer) {
        profile.balances.market_cents = 1_000_000;
    }
    let sku = unique_sku(&world);
    let inst_a1 = mint_unique(&mut world, &seller_a, &sku);
    let inst_a2 = mint_unique(&mut world, &seller_a, &sku);
    let inst_b = mint_unique(&mut world, &seller_b, &sku);
    let _ask_a1 = place_ask(&mut world, &seller_a, &sku, 1_000, &inst_a1);
    let _ask_b = place_ask(&mut world, &seller_b, &sku, 1_100, &inst_b);
    let _ask_a2 = place_ask(&mut world, &seller_a, &sku, 1_200, &inst_a2);
    for price in [400_i64, 300_i64] {
        world
            .place_order(
                &buyer,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: sku.clone(),
                    price_cents: Some(price),
                    qty: 1,
                    ..OrderRequest::default()
                },
                world.world_time_ms,
            )
            .expect("buy");
    }
    world.bot_book_cache_init();
    let cache = world.bots.book_cache.as_ref().expect("cache");
    assert_eq!(cache.open_sell_counts.get(&seller_a), Some(&2));
    assert_eq!(cache.open_sell_counts.get(&seller_b), Some(&1));
    assert_eq!(
        cache.open_sell_skus.get(&seller_a),
        Some(&BTreeSet::from([sku.clone()]))
    );
    assert_eq!(
        cache.open_buy_counts.get(&buyer),
        Some(&2),
        "duplicate owner SKU buys still count separately"
    );
    assert_eq!(
        cache.open_buy_skus.get(&buyer),
        Some(&BTreeSet::from([sku.clone()]))
    );
    let asks = cache.asks.get(&sku).expect("asks");
    assert_eq!(
        asks.iter()
            .map(|ask| (ask.price_cents, ask.owner_id.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (1_000, seller_a.as_str()),
            (1_100, seller_b.as_str()),
            (1_200, seller_a.as_str()),
        ],
        "all asks retained in price order even for duplicate owner/SKU"
    );
    assert_eq!(cache.recent_sell_skus, vec![sku]);
}

#[test]
fn sniper_variant_buy_values_and_matches_actual_best_eligible_ask() {
    let mut world = load_world();
    let seller_a = profile(&mut world, "SnSellA");
    let seller_b = profile(&mut world, "SnSellB");
    world.ensure_bots_initialized(T0);
    let sniper = world
        .bots
        .bots
        .values()
        .find(|bot| bot.archetype == "sniper" && bot.is_active())
        .cloned()
        .expect("sniper");
    let mut firm = sniper.clone();
    firm.focus_skus = vec![];
    firm.weekly_budget_cents = 500_000_000;
    firm.weekly_budget_overridden = true;
    firm.weekly_spent_cents = 0;
    if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
        bot.weekly_budget_cents = firm.weekly_budget_cents;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    let _ = world.credit_venue_wallet(
        &sniper.actor_id,
        Wallet::Market,
        100_000_000,
        LedgerKind::ExternalFlow,
        None,
        "test",
        T0,
    );
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| {
            !meta.stackable
                && meta.min_float_micro.is_some()
                && world
                    .bots
                    .bots
                    .values()
                    .all(|bot| !bot.focus_skus.contains(sku))
        })
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("non-focus unique");
    firm.focus_skus = vec![sku.clone()];
    let inst_a = mint_unique(&mut world, &seller_a, &sku);
    let inst_b = mint_unique(&mut world, &seller_b, &sku);
    let fair = crate::vault::pricing::instance_value_cents(
        &world,
        world.inventory.instances.get(&inst_a).expect("instance"),
    )
    .max(1);
    let ask_low = (fair * 8 / 10).max(1);
    let ask_high = (fair * 9 / 10).max(1);
    let _ = place_ask(&mut world, &seller_a, &sku, ask_low, &inst_a);
    let _ = place_ask(&mut world, &seller_b, &sku, ask_high, &inst_b);
    world.bot_book_cache_init();
    let bought = world.bot_sniper_variant_buy(&firm, &[], 1, world.world_time_ms, 1);
    assert_eq!(bought, 1, "sniper buys best eligible ask");
    assert_eq!(
        world
            .inventory
            .instances
            .get(&inst_a)
            .map(|instance| instance.owner_id.clone()),
        Some(sniper.actor_id.clone()),
        "sniper must buy the valued best-ask instance A"
    );
    assert_eq!(
        world
            .inventory
            .instances
            .get(&inst_b)
            .map(|instance| instance.owner_id.clone()),
        Some(seller_b.clone()),
        "higher-priced instance B remains unsold"
    );
}

#[test]
fn unboxer_owned_container_open_requires_positive_remaining_budget() {
    let open_owned = |budget_cents: i64| {
        let mut world = load_world();
        world.ensure_bots_initialized(T0);
        let unboxer = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active() && bot.archetype == "unboxer_alchemist")
            .cloned()
            .expect("unboxer");
        let container_sku = world
            .catalog
            .containers_by_sku
            .values()
            .find(|container| !container.requires_key && !container.drop_table.is_empty())
            .map(|container| container.sku.clone())
            .expect("keyless container with drops");
        let container = world
            .catalog
            .container_by_sku(&container_sku)
            .cloned()
            .expect("container meta");
        let target = container.drop_table[0].target_sku.clone();
        {
            let state = world
                .market
                .skus
                .entry(target.clone())
                .or_insert_with(|| SkuMarketState::seeded(100_000));
            state.seed_price_cents = 100_000;
            state.reference_price_cents = 100_000;
            state.reference_anchor_cents = 100_000;
            state.fvm_cents = 100_000;
        }
        // Mint one owned container so the path takes the zero purchase-cost
        // ("free open") branch guarded by the remaining-budget check.
        world
            .mint_stack(
                &unboxer.actor_id,
                &container_sku,
                1,
                100,
                "test",
                None,
                None,
            )
            .expect("owned container");
        if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
            bot.focus_skus = vec![container_sku.clone()];
            bot.weekly_budget_cents = budget_cents;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
        let firm = world
            .bots
            .bots
            .get(&unboxer.id)
            .cloned()
            .expect("firm snapshot");
        let owned_units = |world: &World| -> u64 {
            world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == unboxer.actor_id && stack.sku == container_sku)
                .map(|stack| stack.qty)
                .sum()
        };
        let before_units = owned_units(&world);
        assert!(before_units >= 1);
        let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
        let outcome = world.bot_unboxer_containers_deep(&firm, &[], tick, world.world_time_ms);
        (outcome.opened_qty, before_units, owned_units(&world))
    };

    let (opened_zero, before_zero, after_zero) = open_owned(0);
    assert_eq!(
        opened_zero, 0,
        "zero remaining budget must block owned/free container open"
    );
    assert_eq!(
        after_zero, before_zero,
        "owned container must remain unopened while remaining budget is zero"
    );

    let (opened_positive, before_positive, after_positive) = open_owned(1);
    assert!(
        opened_positive > 0,
        "remaining budget > 0 must still allow owned/free open"
    );
    assert!(
        after_positive < before_positive,
        "owned container stock must be consumed when budget guard passes"
    );
}
