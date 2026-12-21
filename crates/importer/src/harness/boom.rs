//! Harness boom-cycle scenario: measures a deterministic Sticker Boom from
//! start through promo tie-in, bot volume, meta/reference/FVM rise, supply
//! wave and end reversion. Pure engine only.

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use engine::world::{World, initialize_new_world};
use serde::Serialize;

const T0: i64 = 7 * 86_400_000 * 1000;

/// Measured metrics for one deterministic Sticker Boom lifecycle.
#[derive(Debug, Clone, Serialize)]
pub struct BoomMetrics {
    /// Difficulty label of the scenario profile.
    pub difficulty: String,
    /// Boom kind measured.
    pub kind: String,
    /// Target SKU count.
    pub targets: usize,
    /// Average reference price before the boom (cents).
    pub pre_reference_cents: i64,
    /// Average reference at mid-boom peak (cents).
    pub peak_reference_cents: i64,
    /// Average reference after the boom window (cents).
    pub end_reference_cents: i64,
    /// Reference rise from pre to peak in bps.
    pub peak_reference_rise_bps: i64,
    /// Reference move from pre to end in bps.
    pub end_reference_move_bps: i64,
    /// Average FVM before the boom (cents).
    pub pre_fvm_cents: i64,
    /// Average FVM at mid-boom peak (cents).
    pub peak_fvm_cents: i64,
    /// Average FVM after the boom window (cents).
    pub end_fvm_cents: i64,
    /// FVM rise from pre to peak in bps.
    pub peak_fvm_rise_bps: i64,
    /// Category popularity before / at peak / at end (bps).
    pub pre_category_popularity_bps: i64,
    /// Category popularity at peak.
    pub peak_category_popularity_bps: i64,
    /// Category popularity at end.
    pub end_category_popularity_bps: i64,
    /// Average target demand before / peak / end.
    pub pre_demand_bps: i64,
    /// Average target demand at peak.
    pub peak_demand_bps: i64,
    /// Average target demand at end.
    pub end_demand_bps: i64,
    /// Public tape prints during the boom.
    pub tape_prints_during_boom: u64,
    /// Bot actions during the boom.
    pub bot_actions_during_boom: u64,
    /// Supply wave units injected during the unwind.
    pub supply_injected_qty: u64,
    /// Whether the Sticker Boom promo campaign was live.
    pub promo_campaign_active: bool,
    /// Max discount in bps across the tied promo campaign.
    pub promo_discount_max_bps: u64,
    /// Reportable phase history.
    pub notes: String,
}

fn avg_reference(world: &World, targets: &[String]) -> i64 {
    if targets.is_empty() {
        return 0;
    }
    let sum: i64 = targets
        .iter()
        .filter_map(|sku| world.quote(sku, None).ok())
        .map(|q| q.reference_price_cents)
        .fold(0i64, i64::saturating_add);
    sum / i64::try_from(targets.len()).unwrap_or(1)
}

fn avg_fvm(world: &World, targets: &[String]) -> i64 {
    if targets.is_empty() {
        return 0;
    }
    let sum: i64 = targets
        .iter()
        .filter_map(|sku| world.quote(sku, None).ok())
        .map(|q| q.fvm_cents)
        .fold(0i64, i64::saturating_add);
    sum / i64::try_from(targets.len()).unwrap_or(1)
}

fn avg_demand(world: &World, targets: &[String]) -> i64 {
    if targets.is_empty() {
        return 0;
    }
    let sum: i64 = targets
        .iter()
        .filter_map(|sku| world.vault.skus.get(sku).map(|s| s.demand_bps))
        .sum();
    sum / i64::try_from(targets.len()).unwrap_or(1)
}

fn bps_change(before: i64, after: i64) -> i64 {
    if before <= 0 {
        0
    } else {
        engine::valuation::mul_div_sat(after.saturating_sub(before), 10_000, before)
    }
}

/// Measured promo purchase → lock → market/buyback round-trip metrics across
/// the active promo window and immediately after expiry/cooling starts.
#[derive(Debug, Clone, Serialize)]
pub struct PromoLoopMetrics {
    /// Chosen promo SKU.
    pub sku: String,
    /// Chosen promo id.
    pub promo_id: String,
    /// Promo discount in bps.
    pub discount_bps: u64,
    /// Promo sale price per unit/cost in cents.
    pub sale_cents: i64,
    /// Active-promo immediate Market proceeds after seller fee.
    pub active_market_proceeds_cents: i64,
    /// Immediate Market proceeds during post-promo cooling.
    pub expired_market_proceeds_cents: i64,
    /// Vault buyback preview payout in cents (0 when unavailable).
    pub buyback_proceeds_cents: i64,
    /// Best active-window net result (proceeds − promo cost) in cents.
    pub active_best_net_cents: i64,
    /// Best post-expiry cooling net result in cents.
    pub expired_best_net_cents: i64,
    /// Best net result over active/expired/buyback minus cost in cents.
    pub best_net_cents: i64,
    /// Promo-aware bot max buy cap during post-expiry cooling (cents).
    pub overhang_cap_cents: i64,
    /// Market maker best bid on the promo SKU while active (cents).
    pub active_bid_cents: i64,
    /// Market maker best ask on the promo SKU while active (cents).
    pub active_ask_cents: i64,
    /// Best bid/ask spread in bps while the promo is active.
    pub active_spread_bps: i64,
    /// Open bot buy orders priced above the promo-aware cap (active).
    pub bot_orders_above_promo: usize,
    /// Open bot wanted ads priced above the promo-aware cap (active).
    pub bot_wanted_above_promo: usize,
    /// Open bot quotes above the cooling cap after expiry.
    pub bot_quotes_above_cooling: usize,
    /// Whether the chosen promo was active after the purchase lock.
    pub promo_active_after_lock: bool,
    /// Whether the chosen promo was expired in the cooling probe.
    pub promo_expired_in_cooling_probe: bool,
}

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
    if let Some(profile) = world.profile_mut(&alice) {
        profile.balances.vault_cents = 50_000_000;
        profile.balances.market_cents = 5_000_000;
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
    })
}

/// Runs the deterministic Sticker Boom lifecycle scenario and asserts the
/// core boom invariants.
///
/// # Errors
///
/// Returns an error when world setup, trigger or invariants fail.
#[allow(clippy::too_many_lines)]
pub fn run_boom_scenario(
    catalog: &Catalog,
    content: &ContentBundle,
    seed: u64,
) -> Result<BoomMetrics, String> {
    let config = content.config.clone();
    let mut world =
        initialize_new_world(catalog, content, &config, seed, T0).map_err(|e| e.to_string())?;
    let _profile = world
        .create_profile("Boom Harness", Difficulty::Standard, None, T0)
        .map_err(|e| e.to_string())?
        .id;
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.boom_history.clear();
    world.world_events.last_boom_started_ms = None;
    world.world_events.next_boom_due_ms = None;
    world.world_events.boom_cooldowns.clear();
    world.world_events.boom_bootstrapped = true;
    world.rules.booms.cadence_ms = 10_000_000_000;
    world.rules.booms.bust_chance_bps = 0;
    world.sync_active_event_kinds(world.world_time_ms);
    world.advance_ticks(12);
    let tape_before = world.tape.next_id;
    let actions_before = world.bots.total_actions;
    world
        .trigger_boom_template("boom_sticker_boom", "harness", world.world_time_ms)
        .map_err(|e| e.to_string())?;
    let runtime = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "sticker_boom")
        .cloned()
        .ok_or_else(|| "sticker boom runtime missing".to_string())?;
    let targets = runtime.targets.clone();
    if targets.is_empty() {
        return Err("sticker boom has no targets".to_string());
    }
    let pre_reference = avg_reference(&world, &targets);
    let pre_fvm = avg_fvm(&world, &targets);
    let pre_pop = world.vault_popularity_bps("category:stickers");
    let pre_demand = avg_demand(&world, &targets);
    let promo_meta = world
        .vault_active_campaign_views(None)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|campaign| campaign.kind == "sticker_boom");
    let promo_campaign_active = promo_meta.is_some();
    let promo_discount_max_bps = promo_meta.map_or(0, |campaign| campaign.discount_bps.actual_bps);
    if !promo_campaign_active {
        return Err("sticker boom promo campaign tie-in missing".to_string());
    }
    let duration = runtime.ends_at_ms - runtime.started_at_ms;
    let mid_ticks = u64::try_from(duration / 2 / world.rules.tick_ms.max(1))
        .unwrap_or(12)
        .max(2);
    world.advance_ticks(mid_ticks);
    let peak_reference = avg_reference(&world, &targets);
    let peak_fvm = avg_fvm(&world, &targets);
    let peak_pop = world.vault_popularity_bps("category:stickers");
    let peak_demand = avg_demand(&world, &targets);
    let tape_peak = world.tape.next_id;
    let actions_peak = world.bots.total_actions;
    let remaining =
        u64::try_from((runtime.ends_at_ms - world.world_time_ms) / world.rules.tick_ms.max(1))
            .unwrap_or(0)
            .max(1)
            + 2;
    world.advance_ticks(remaining);
    let end_reference = avg_reference(&world, &targets);
    let end_fvm = avg_fvm(&world, &targets);
    let end_pop = world.vault_popularity_bps("category:stickers");
    let end_demand = avg_demand(&world, &targets);
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.kind == "sticker_boom")
        .cloned();
    let supply_injected_qty = record.as_ref().map_or(0, |r| r.supply_injected_qty);
    let peak_reference_rise_bps = bps_change(pre_reference, peak_reference);
    let end_reference_move_bps = bps_change(pre_reference, end_reference);
    if !(800..=8_500).contains(&peak_reference_rise_bps) {
        return Err(format!(
            "sticker boom reference rise out of bounds: {peak_reference_rise_bps} bps"
        ));
    }
    if end_reference >= peak_reference {
        return Err(format!(
            "sticker boom reference failed to revert: peak {peak_reference} end {end_reference}"
        ));
    }
    if end_reference_move_bps.abs() > 1_000 {
        return Err(format!(
            "sticker boom reference did not return near baseline: move {end_reference_move_bps} bps"
        ));
    }
    let fvm_move = {
        let pre = pre_fvm;
        if pre <= 0 {
            0
        } else {
            engine::valuation::mul_div_sat(end_fvm.saturating_sub(pre), 10_000, pre)
        }
    };
    if fvm_move.abs() > 1_000 {
        return Err(format!(
            "sticker boom FVM did not return near baseline: move {fvm_move} bps"
        ));
    }
    if (end_pop - pre_pop).abs() > 1_500 {
        return Err(format!(
            "sticker boom category popularity did not fade near baseline: pre {pre_pop} end {end_pop}"
        ));
    }
    // The pre-boom target cap on the supply wave legitimately injects fewer
    // units (fewer SupplyChange cooling signals) than the uncapped wave; allow
    // a 2 000 bps settle tolerance while still requiring the peak rise to fade.
    if (end_demand - pre_demand).abs() > 2_000 {
        return Err(format!(
            "sticker boom demand did not fade near baseline: pre {pre_demand} end {end_demand}"
        ));
    }
    if supply_injected_qty == 0 {
        return Err("sticker boom supply wave missing".to_string());
    }
    Ok(BoomMetrics {
        difficulty: Difficulty::Standard.as_str().to_string(),
        kind: "sticker_boom".to_string(),
        targets: targets.len(),
        pre_reference_cents: pre_reference,
        peak_reference_cents: peak_reference,
        end_reference_cents: end_reference,
        peak_reference_rise_bps,
        end_reference_move_bps,
        pre_fvm_cents: pre_fvm,
        peak_fvm_cents: peak_fvm,
        end_fvm_cents: end_fvm,
        peak_fvm_rise_bps: bps_change(pre_fvm, peak_fvm),
        pre_category_popularity_bps: pre_pop,
        peak_category_popularity_bps: peak_pop,
        end_category_popularity_bps: end_pop,
        pre_demand_bps: pre_demand,
        peak_demand_bps: peak_demand,
        end_demand_bps: end_demand,
        tape_prints_during_boom: tape_peak.saturating_sub(tape_before),
        bot_actions_during_boom: actions_peak.saturating_sub(actions_before),
        supply_injected_qty,
        promo_campaign_active,
        promo_discount_max_bps,
        notes: format!(
            "tick_ms={} boom_duration_ms={} mid_ticks={} end_demand={}",
            world.rules.tick_ms, duration, mid_ticks, end_demand
        ),
    })
}
