//! Promo purchase → lock → market/buyback round-trip scenario.

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use engine::economy::{ExternalFundingKind, fund_external_contribution};
use engine::world::{World, initialize_new_world};

use super::metrics::{PromoLoopMetrics, T0};
use crate::harness::invariants::{
    HARNESS_INVARIANT_SAMPLE_LIMIT, assert_harness_invariants,
    check_deep_invariants_allowing_clock_gap,
};

fn bot_quotes_above_cap(world: &World, sku: &str) -> (usize, usize) {
    let tick = world.rules.tick_ms.max(1);
    let cap =
        world.promo_aware_max_buy_price(sku, world.sku_fvm_cents(sku).max(1).saturating_mul(2));
    let bot_actors: std::collections::BTreeSet<String> = world
        .bots
        .bots
        .values()
        .map(|bot| bot.actor_id.clone())
        .collect();
    let orders = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.status.is_open()
                && order.sku == sku
                && order.side == engine::market::OrderSide::Buy
                && bot_actors.contains(&order.owner_id)
                && order.price_cents.unwrap_or(0) > cap
        })
        .count();
    let wanted = world
        .wanted
        .ads
        .values()
        .filter(|ad| {
            ad.status == engine::wanted::WantedStatus::Open
                && ad.poster_kind == "bot"
                && ad.criteria.sku.as_deref() == Some(sku)
                && ad.price_per_unit_cents > cap
        })
        .count();
    let _ = tick;
    (orders, wanted)
}

fn market_sell_once(world: &mut World, profile: &str, sku: &str) -> i64 {
    let before = world
        .profile(profile)
        .map_or(0, |profile| profile.balances.market_cents);
    let request = engine::market::requests::OrderRequest {
        kind: "market".to_string(),
        side: "sell".to_string(),
        sku: sku.to_string(),
        qty: 1,
        ..Default::default()
    };
    if let Ok(preview) = world.preview_order(profile, &request)
        && preview.immediate_fill_qty > 0
        && let Some(confirm) = preview.confirm_price_cents
    {
        let request = engine::market::requests::OrderRequest {
            min_price_per_unit_cents: Some(confirm),
            ..request
        };
        let _ = world.place_order(profile, &request, world.world_time_ms);
    }
    world
        .profile(profile)
        .map_or(0, |profile| profile.balances.market_cents)
        .saturating_sub(before)
}

/// Runs a deterministic promo purchase → lock → market/buyback resale probe
/// (active window and post-expiry cooling) and verifies no guaranteed
/// promo→market/wanted arborage and no bot quote above the promo-aware cap.
///
/// # Errors
///
/// Returns an error when world setup, checkout or invariants fail.
#[allow(clippy::too_many_lines)]
pub fn run_promo_loop_scenario(
    catalog: &Catalog,
    content: &ContentBundle,
    seed: u64,
) -> Result<PromoLoopMetrics, String> {
    let config = content.config.clone();
    let mut world =
        initialize_new_world(catalog, content, &config, seed, T0).map_err(|e| e.to_string())?;
    // Isolate the focused promo probe from unrelated campaign/boom queues.
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world
        .rules
        .vault
        .intake
        .initial
        .clearance_candidate_days_of_supply = 1_000_000;
    world.mib.pending.clear();
    world.world_time_ms = T0;
    let sku = "sticker-103_stack".to_string();
    let meta_symbol = world
        .catalog
        .sku(&sku)
        .cloned()
        .ok_or_else(|| "missing sticker-103_stack".to_string())?;
    world
        .mint_stack(
            engine::vault::HOUSE_RETAIL_ACTOR,
            &sku,
            80,
            meta_symbol.seed_price_cents.max(1).saturating_mul(80),
            "harness_house_topup",
            None,
            None,
        )
        .map_err(|e| e.to_string())?;
    world.vault_adjust_stock(&sku, 80);
    let _ = world.refresh_vault_intake_sku(&sku, T0);
    world
        .vault
        .skus
        .entry(sku.clone())
        .or_default()
        .target_units_micro = 200_000_000;
    let alice = world
        .create_profile("Promo Loop Harness", Difficulty::Standard, None, T0)
        .map_err(|e| e.to_string())?
        .id;
    let (market_topup, vault_topup) = world.profile(&alice).map_or((0, 0), |profile| {
        (
            5_000_000_i64
                .saturating_sub(profile.balances.market_cents)
                .max(0),
            50_000_000_i64
                .saturating_sub(profile.balances.vault_cents)
                .max(0),
        )
    });
    if market_topup > 0 {
        fund_external_contribution(
            &mut world,
            &alice,
            Wallet::Market,
            market_topup,
            ExternalFundingKind::ExternalTopUp,
            Some("harness_promo_loop_market".to_string()),
            "promo loop market funding",
            T0,
        )
        .map_err(|e| e.to_string())?;
    }
    if vault_topup > 0 {
        fund_external_contribution(
            &mut world,
            &alice,
            Wallet::Vault,
            vault_topup,
            ExternalFundingKind::ExternalTopUp,
            Some("harness_promo_loop_vault".to_string()),
            "promo loop vault funding",
            T0,
        )
        .map_err(|e| e.to_string())?;
    }
    world.ensure_bots_initialized(T0);
    for bot in world.bots.bots.values_mut() {
        if bot.archetype == "market_maker" {
            bot.focus_skus = vec![sku.clone()];
        }
    }
    if let Some(mm_actor) = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.actor_id.clone())
    {
        world
            .mint_stack(
                &mm_actor,
                &sku,
                10,
                meta_symbol.seed_price_cents.max(1).saturating_mul(10),
                "harness_mm_inventory",
                None,
                None,
            )
            .map_err(|e| e.to_string())?;
    }
    let promo = world
        .create_vault_promo(&sku, "scheduled", 5_000, 80, T0, T0 + 2 * 86_400_000)
        .map_err(|e| e.to_string())?;
    let quote = engine::vault::sku_quote(&world, &sku, Some(&alice)).map_err(|e| e.to_string())?;
    let sale_cents = quote.sale_cents;
    let cost_cents = sale_cents;
    let request = engine::vault::CheckoutRequest {
        items: vec![engine::vault::CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(40),
            expected_unit_price_cents: Some(sale_cents),
        }],
        expected_total_cents: Some(sale_cents.saturating_mul(40)),
        accept_changed: true,
    };
    let purchased = world
        .execute_checkout(&alice, &request, world.world_time_ms)
        .map_err(|e| e.to_string())?;
    if purchased.total_cents != cost_cents.saturating_mul(40) {
        return Err("promo checkout total mismatch".to_string());
    }
    world.advance_ticks(16);
    let promo_active_after_lock = world
        .vault_active_promo_at(&sku, world.world_time_ms)
        .is_some_and(|active| active.id == promo.id);
    let (bot_orders_above_promo, bot_wanted_above_promo) = bot_quotes_above_cap(&world, &sku);
    if bot_orders_above_promo > 0 || bot_wanted_above_promo > 0 {
        return Err(format!(
            "bots priced above active promo cap: orders {bot_orders_above_promo}, wanted {bot_wanted_above_promo}"
        ));
    }
    let target_quote = world.quote(&sku, None).map_err(|e| e.to_string())?;
    let active_bid_cents = target_quote.best_bid_cents.unwrap_or(0);
    let active_ask_cents = target_quote.best_ask_cents.unwrap_or(0);
    let active_spread_bps = if active_bid_cents > 0 && active_ask_cents >= active_bid_cents {
        engine::valuation::mul_div_sat(
            active_ask_cents - active_bid_cents,
            10_000,
            active_bid_cents,
        )
    } else {
        0
    };
    let active_market_proceeds_cents = market_sell_once(&mut world, &alice, &sku);
    let active_best_net_cents = active_market_proceeds_cents
        .max(0)
        .saturating_sub(cost_cents);
    if promo_active_after_lock && active_best_net_cents > 0 {
        return Err(format!(
            "active promo resale guaranteed profit: cost {cost_cents}, market {active_market_proceeds_cents}"
        ));
    }
    // One tick refreshes any stale quote after the reference move.
    world.advance_ticks(1);
    let (orders_after_sell, wanted_after_sell) = bot_quotes_above_cap(&world, &sku);
    if orders_after_sell > 0 || wanted_after_sell > 0 {
        return Err(format!(
            "bots still above active promo cap after tick: orders {orders_after_sell}, wanted {wanted_after_sell}"
        ));
    }
    // Jump to post-expiry cooling and run one market-maker cycle.
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = promo.end_at_ms;
    let target_time = ((expiry.div_euclid(tick_ms) + 1) * tick_ms) + 9 * tick_ms;
    world.world_time_ms = target_time - 9 * tick_ms;
    world.advance_ticks(9);
    let promo_expired_in_cooling_probe = world
        .vault_active_promo_at(&sku, world.world_time_ms)
        .is_none_or(|active| active.id != promo.id);
    let overhang_cap_cents =
        world.promo_aware_max_buy_price(&sku, world.sku_fvm_cents(&sku).max(1));
    let (bot_quotes_orders, bot_quotes_wanted) = bot_quotes_above_cap(&world, &sku);
    let bot_quotes_above_cooling = bot_quotes_orders + bot_quotes_wanted;
    if bot_quotes_above_cooling > 0 {
        return Err(format!(
            "bots priced above cooling cap: orders {bot_quotes_orders}, wanted {bot_quotes_wanted}"
        ));
    }
    let expired_market_proceeds_cents = market_sell_once(&mut world, &alice, &sku);
    let expired_best_net_cents = expired_market_proceeds_cents
        .max(0)
        .saturating_sub(cost_cents);
    if promo_expired_in_cooling_probe && expired_best_net_cents > 0 {
        return Err(format!(
            "post-promo cooling resale guaranteed profit: cost {cost_cents}, market {expired_market_proceeds_cents}, cap {overhang_cap_cents}"
        ));
    }
    let buyback_request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let buyback_proceeds_cents = world
        .preview_buyback(&alice, &buyback_request)
        .map_or(0, |preview| preview.total_cents);
    let best_net_cents = active_market_proceeds_cents
        .max(expired_market_proceeds_cents)
        .max(buyback_proceeds_cents)
        .saturating_sub(cost_cents);
    if promo_active_after_lock && best_net_cents > 0 {
        return Err(format!(
            "promo round-trip guaranteed profit: cost {cost_cents}, active {active_market_proceeds_cents}, expired {expired_market_proceeds_cents}, buyback {buyback_proceeds_cents}"
        ));
    }
    let invariants =
        assert_harness_invariants(&world, "promo loop", HARNESS_INVARIANT_SAMPLE_LIMIT)?;
    let _ = check_deep_invariants_allowing_clock_gap(&world, "promo loop")?;
    Ok(PromoLoopMetrics {
        sku,
        promo_id: promo.id,
        discount_bps: promo.discount_bps,
        sale_cents,
        active_market_proceeds_cents,
        expired_market_proceeds_cents,
        buyback_proceeds_cents,
        active_best_net_cents,
        expired_best_net_cents,
        best_net_cents,
        overhang_cap_cents,
        active_bid_cents,
        active_ask_cents,
        active_spread_bps,
        bot_orders_above_promo,
        bot_wanted_above_promo,
        bot_quotes_above_cooling,
        promo_active_after_lock,
        promo_expired_in_cooling_probe,
        invariants,
    })
}
