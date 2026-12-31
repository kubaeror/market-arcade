//! Specialist/unboxer container, sticker and supply-tier trading behavior.

use std::collections::BTreeSet;

use domain::content::config::FeeTier;
use domain::enums::{Difficulty, Wallet};
use engine::market::{OrderSide, SkuMarketState};
use engine::vault::SupplyTier;

use super::support::*;

#[test]
fn unboxer_specialist_opens_positive_ev_and_respects_budget() {
    let mut world = clean_world();
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);

    let container_sku = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| !container.requires_key && !container.drop_table.is_empty())
        .map(|container| container.sku.clone())
        .expect("container");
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
    // Owned/free containers open without paying Vault retail replacement;
    // mint one so the positive-EV opening path is exercised deterministically.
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
    }
    let before_outputs = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    for _ in 0..28 {
        world.advance_ticks(1);
        let after = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
            .count()
            + world
                .inventory
                .instances
                .values()
                .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
                .count();
        if after > before_outputs {
            break;
        }
    }
    let after_outputs = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == unboxer.actor_id && stack.source == "container")
        .count()
        + world
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == unboxer.actor_id && inst.source == "container")
            .count();
    assert!(
        after_outputs > before_outputs,
        "unboxer should buy/open positive-EV container"
    );
    assert_bot_finance_invariants(&world);

    // Tiny budget must block container purchases and opening.
    let mut guarded = clean_world();
    guarded.ensure_bots_initialized(T0);
    let guarded_unboxer = find_bot(&guarded, "unboxer_alchemist");
    isolate_other_bots(&mut guarded, std::slice::from_ref(&guarded_unboxer.id));
    // Clear seeded containers so a free owned open cannot bypass the budget
    // guard; only Vault-purchased containers could be opened here.
    let seeded_containers: Vec<String> = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == guarded_unboxer.actor_id
                && guarded.catalog.container_by_sku(&stack.sku).is_some()
        })
        .map(|stack| stack.id.clone())
        .collect();
    for id in seeded_containers {
        // No public fixture helper removes stacks without going through real
        // sell/burn paths. Direct removal can leave the transient owner index
        // holding stale stack IDs until a rebuild, which is fixture-safe here:
        // owned-stack/available-unit reads filter IDs through
        // `inventory.stacks`, and the bot candidate/preview path resolves actual
        // stack qty so a stale container SKU only surfaces as an unowned
        // purchase attempt that the tiny budget blocks.
        guarded.inventory.stacks.remove(&id);
    }
    let owned_before: BTreeSet<String> = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == guarded_unboxer.actor_id)
        .map(|stack| stack.sku.clone())
        .collect();
    let container_sku = guarded
        .catalog
        .containers_by_sku
        .values()
        .find(|container| {
            !container.requires_key
                && !owned_before.contains(&container.sku)
                && !container.drop_table.is_empty()
        })
        .map(|container| container.sku.clone())
        .expect("unowned container");
    let container = guarded
        .catalog
        .container_by_sku(&container_sku)
        .cloned()
        .expect("container meta");
    let target = container.drop_table[0].target_sku.clone();
    {
        let state = guarded
            .market
            .skus
            .entry(target.clone())
            .or_insert_with(|| SkuMarketState::seeded(100_000));
        state.seed_price_cents = 100_000;
        state.reference_price_cents = 100_000;
        state.reference_anchor_cents = 100_000;
        state.fvm_cents = 100_000;
    }
    if let Some(bot) = guarded.bots.bots.get_mut(&guarded_unboxer.id) {
        bot.focus_skus = vec![container_sku.clone()];
        bot.weekly_budget_cents = 1;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    let vault_before = guarded.venue_balance(&guarded_unboxer.actor_id, Wallet::Vault);
    let outputs_before = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == guarded_unboxer.actor_id && stack.source == "container")
        .count()
        + guarded
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == guarded_unboxer.actor_id && inst.source == "container")
            .count();
    guarded.advance_ticks(24);
    let outputs_after = guarded
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == guarded_unboxer.actor_id && stack.source == "container")
        .count()
        + guarded
            .inventory
            .instances
            .values()
            .filter(|inst| inst.owner_id == guarded_unboxer.actor_id && inst.source == "container")
            .count();
    assert_eq!(outputs_after, outputs_before, "budget must block open");
    assert_eq!(
        guarded.venue_balance(&guarded_unboxer.actor_id, Wallet::Vault),
        vault_before,
        "budget guard must prevent Vault purchase"
    );
    assert_bot_finance_invariants(&guarded);
}

#[test]
fn unboxer_specialist_buys_underpriced_sticker_and_lists_outputs() {
    let mut world = clean_world();
    let seller = world
        .create_profile("StickerSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Vault, 500_000_000);

    let sku = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 100)
        })
        .cloned()
        .expect("sticker sku");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    let ask = (meta.seed_price_cents * 7 / 10).max(1);
    let _ = world
        .mint_stack(&seller, &sku, 1, meta.seed_price_cents, "test", None, None)
        .expect("seller stack");
    let _order = seller_order(&mut world, &seller, &sku, ask, None);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    let mut bought = false;
    for _ in 0..28 {
        world.advance_ticks(1);
        if bot_specialist_units(&world, &unboxer.actor_id, &sku) > 0 {
            bought = true;
            break;
        }
    }
    assert!(bought, "unboxer should take underpriced specialist ask");
    // Same-platform Market relist is immediate; wait for the fee-aware listing.
    for _ in 0..20 {
        world.advance_ticks(1);
        if world.market.orders.values().any(|order| {
            order.owner_id == unboxer.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
        }) {
            break;
        }
    }
    let listed = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == unboxer.actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
        })
        .cloned()
        .expect("listed sticker duplicate/output");
    let price = listed.price_cents.expect("price");
    assert!(
        price >= ask,
        "listed target {price} should not be below acquisition {ask}"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn unboxer_finite_supply_tier_requires_deeper_specialist_discount() {
    let mut world = clean_world();
    let seller = world
        .create_profile("FiniteSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    let sku = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker sku");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    world
        .market
        .supply_tiers
        .insert(sku.clone(), SupplyTier::Finite);
    world
        .mint_stack(&seller, &sku, 1, meta.seed_price_cents, "test", None, None)
        .expect("seller stack");
    let shallow_ask = (meta.seed_price_cents * 9 / 10).max(1);
    let order = seller_order(&mut world, &seller, &sku, shallow_ask, None);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    for _ in 0..26 {
        world.advance_ticks(1);
    }
    assert_eq!(
        bot_specialist_units(&world, &unboxer.actor_id, &sku),
        0,
        "tier-0 finite supply demands deeper discount than ordinary sticker ask"
    );
    world
        .cancel_order(&seller, &order, world.world_time_ms)
        .expect("cancel shallow ask");
    let deep_ask = (meta.seed_price_cents * 7 / 10).max(1);
    let _ = seller_order(&mut world, &seller, &sku, deep_ask, None);
    let mut bought = false;
    for _ in 0..26 {
        world.advance_ticks(1);
        if bot_specialist_units(&world, &unboxer.actor_id, &sku) > 0 {
            bought = true;
            break;
        }
    }
    assert!(
        bought,
        "tier-0 finite specialist deal still buys deeply underpriced ask"
    );
    assert_bot_finance_invariants(&world);
}

#[test]
fn specialist_buy_respects_seller_fee_and_scarce_guards() {
    let mut world = clean_world();
    let seller = world
        .create_profile("FeeSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    world.ensure_bots_initialized(T0);
    let unboxer = find_bot(&world, "unboxer_alchemist");
    isolate_other_bots(&mut world, std::slice::from_ref(&unboxer.id));
    world.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut world, &unboxer.actor_id, Wallet::Market, 500_000_000);
    let sku = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker");
    let meta = world.catalog.sku(&sku).cloned().expect("meta");
    world.rules.seller_fee_tiers.insert(
        "standard".to_string(),
        vec![FeeTier {
            below_gross_cents: None,
            rate_bps: 2_000,
        }],
    );
    world
        .mint_stack(&seller, &sku, 1, meta.seed_price_cents, "test", None, None)
        .expect("seller stack");
    // 88% of FVM passes the edge cap (92.5%) but is above fee-adjusted net
    // proceeds at a 20% seller fee, so it must be rejected.
    let fee_blocked = (meta.seed_price_cents * 88 / 100).max(1);
    let order = seller_order(&mut world, &seller, &sku, fee_blocked, None);
    if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
        bot.focus_skus = vec![sku.clone()];
    }
    for _ in 0..26 {
        world.advance_ticks(1);
    }
    assert_eq!(
        bot_specialist_units(&world, &unboxer.actor_id, &sku),
        0,
        "high seller fee must make the ask unprofitable"
    );
    world
        .cancel_order(&seller, &order, world.world_time_ms)
        .expect("cancel fee-blocked ask");
    let accepted = (meta.seed_price_cents * 75 / 100).max(1);
    let _ = seller_order(&mut world, &seller, &sku, accepted, None);
    let mut bought = false;
    for _ in 0..26 {
        world.advance_ticks(1);
        if bot_specialist_units(&world, &unboxer.actor_id, &sku) > 0 {
            bought = true;
            break;
        }
    }
    assert!(bought, "deep-discount ask clears fee-aware net proceeds");

    // Scarce supply tier requires an extra tier guard.
    let mut tiered = clean_world();
    let seller2 = tiered
        .create_profile("ScarceSeller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    tiered.ensure_bots_initialized(T0);
    let unboxer2 = find_bot(&tiered, "unboxer_alchemist");
    isolate_other_bots(&mut tiered, std::slice::from_ref(&unboxer2.id));
    tiered.bots.initialized_tick = Some(u64::MAX);
    if let Some(bot) = tiered.bots.bots.get_mut(&unboxer2.id) {
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.focus_skus = vec![];
    }
    fund_bot(&mut tiered, &unboxer2.actor_id, Wallet::Market, 500_000_000);
    let sku2 = tiered
        .catalog
        .skus_in_category("stickers")
        .iter()
        .find(|sku| {
            tiered
                .catalog
                .sku(sku)
                .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 200)
        })
        .cloned()
        .expect("sticker");
    let meta2 = tiered.catalog.sku(&sku2).cloned().expect("meta");
    tiered
        .market
        .supply_tiers
        .insert(sku2.clone(), SupplyTier::Scarce);
    tiered
        .mint_stack(
            &seller2,
            &sku2,
            1,
            meta2.seed_price_cents,
            "test",
            None,
            None,
        )
        .expect("seller stack");
    let scarce_ask = (meta2.seed_price_cents * 91 / 100).max(1);
    let _ = seller_order(&mut tiered, &seller2, &sku2, scarce_ask, None);
    if let Some(bot) = tiered.bots.bots.get_mut(&unboxer2.id) {
        bot.focus_skus = vec![sku2.clone()];
    }
    for _ in 0..26 {
        tiered.advance_ticks(1);
    }
    assert_eq!(
        bot_specialist_units(&tiered, &unboxer2.actor_id, &sku2),
        0,
        "Scarce tier must require a deeper specialist discount"
    );
    assert_bot_finance_invariants(&tiered);
}
