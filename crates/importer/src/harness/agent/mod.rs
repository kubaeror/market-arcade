/// Runs the scripted agent simulation for one difficulty and returns metrics.
///
/// # Errors
///
use std::collections::BTreeMap;
use std::time::Instant;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use engine::progression::armory;
use engine::world::World;

mod actions;

use super::AgentMetrics;
use actions::{
    CHUNK_TICKS, ScriptProfile, attempt_credit_and_bundle, market_sell_if_unlocked, market_trade,
    prediction_buy, quiet_buy_indication, reachable_armory_offer, record_vault_states, setup_world,
    theme_average_fvm,
};

/// Returns an error when world initialization or snapshot serialization fails.
pub fn run_agent_simulation(
    catalog: &Catalog,
    content: &ContentBundle,
    difficulty: Difficulty,
    seed: u64,
    days: u32,
) -> Result<AgentMetrics, String> {
    let (mut world, mut state) =
        setup_world(catalog, content, difficulty).map_err(|e| e.to_string())?;
    let total_ticks = u64::from(days) * 288;
    let chunks = total_ticks.div_ceil(CHUNK_TICKS);
    let started = Instant::now();
    let mut non_open_samples = 0u64;
    let mut processed_ticks = 0u64;
    for _ in 0..chunks {
        let due = processed_ticks;
        if due >= 12 {
            attempt_credit_and_bundle(&mut world, &mut state)?;
        }
        let action_now = world.world_time_ms;
        if due >= 12 && due.is_multiple_of(48) && state.prediction_buys < 12 {
            let idx = state.prediction_buys;
            prediction_buy(&mut world, &state.primary, idx, action_now);
            state.prediction_buys += 1;
        }
        if due >= 24 && due.is_multiple_of(96) && state.quiet_attempts < state.quiet_deals_target {
            state.quiet_attempts += 1;
            let _ = quiet_buy_indication(&mut world, &state.primary, action_now);
        }
        if due >= 48 && due.is_multiple_of(72) && state.market_trades < 12 {
            market_trade(&mut world, &state.primary, action_now);
            state.market_trades += 1;
        }
        if due >= 60
            && due.is_multiple_of(48)
            && state.market_trades > 0
            && state.market_trades.is_multiple_of(2)
        {
            market_sell_if_unlocked(&mut world, &state.primary, action_now);
        }
        if due >= 36 && due.is_multiple_of(72) && state.armory_redeem_attempts < 2 {
            if let Some(offer_id) = reachable_armory_offer(&world, &state.primary) {
                let _ =
                    armory::redeem_armory_offer(&mut world, &state.primary, &offer_id, action_now);
            }
            state.armory_redeem_attempts += 1;
        }
        world.advance_ticks(CHUNK_TICKS);
        processed_ticks = processed_ticks.saturating_add(CHUNK_TICKS);
        non_open_samples = non_open_samples.saturating_add(record_vault_states(&world, &mut state));
        state.peak_credit_util = state.peak_credit_util.max(world.credit_utilization_bps());
        state.peak_credit_outstanding = state
            .peak_credit_outstanding
            .max(world.credit.house_credit_outstanding_cents);
        state.peak_active_promos = state
            .peak_active_promos
            .max(u64::try_from(world.vault_active_promos().len()).unwrap_or(u64::MAX));
        if state.first_profit_tick.is_none()
            && world
                .player_progression(&state.primary)
                .is_some_and(|prog| prog.stats.realized_profit_cents > 0)
        {
            state.first_profit_tick = Some(processed_ticks);
        }
    }
    let sim_ms = started.elapsed().as_millis().max(1);
    let ticks_per_day =
        86_400_000u64 / u64::try_from(world.rules.tick_ms.max(1)).unwrap_or(300_000);
    let seven_day_ticks = ticks_per_day.saturating_mul(7);
    let catchup_7d_estimated_ms =
        u128::from(seven_day_ticks).saturating_mul(sim_ms) / u128::from(total_ticks.max(1));
    assert_invariants(&world, &state)?;
    let metrics = collect_metrics(
        &world,
        &state,
        difficulty,
        seed,
        days,
        total_ticks,
        sim_ms,
        catchup_7d_estimated_ms,
        non_open_samples,
    )
    .map_err(|err| format!("collect metrics: {err}"))?;
    Ok(metrics)
}

fn assert_invariants(world: &World, state: &ScriptProfile) -> Result<(), String> {
    for profile in &world.profiles {
        if profile.balances.market_cents < 0 || profile.balances.vault_cents < 0 {
            return Err(format!("profile {} has negative balance", profile.id));
        }
    }
    for (id, account) in &world.venue_accounts.accounts {
        if account.market_cents < 0 || account.vault_cents < 0 {
            return Err(format!("venue account {id} has negative balance"));
        }
    }
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        if bot.weekly_spent_cents > bot.weekly_budget_cents {
            return Err(format!("bot {} exceeded weekly budget", bot.id));
        }
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        if market < 0 || vault < 0 {
            return Err(format!("bot {} has negative balance", bot.id));
        }
    }
    // Vault hard guard: buyback <= sale * (1 - min_margin) on sampled SKUs.
    let min_margin = i64::try_from(world.rules.vault.min_buyback_margin_bps)
        .unwrap_or(0)
        .max(0);
    for sku in world.catalog.skus.keys().take(60) {
        if let Ok(quote) = engine::vault::sku_quote(world, sku, Some(&state.primary))
            && let Some(buyback) = quote.buyback_cents
        {
            let cap = engine::valuation::mul_div_sat(
                quote.sale_cents,
                10_000i64.saturating_sub(min_margin).max(0),
                10_000,
            );
            if buyback > cap {
                return Err(format!(
                    "sku {sku} buyback {buyback} exceeds guard cap {cap}"
                ));
            }
        }
    }
    if let Some(profile) = world.profile(&state.primary)
        && profile.balances.vault_cents < 0
    {
        return Err("primary profile negative vault balance".to_string());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn collect_metrics(
    world: &World,
    state: &ScriptProfile,
    difficulty: Difficulty,
    seed: u64,
    days: u32,
    total_ticks: u64,
    sim_ms: u128,
    catchup_7d_estimated_ms: u128,
    non_open_samples: u64,
) -> Result<AgentMetrics, String> {
    let profile = world
        .profile(&state.primary)
        .ok_or_else(|| "primary profile missing".to_string())?;
    let progress = world.player_progression(&state.primary);
    let realized = progress.map_or(0, |prog| prog.stats.realized_profit_cents);
    let quiet_entries: Vec<_> = world
        .quiet
        .ledger
        .iter()
        .filter(|entry| entry.profile_id == state.primary)
        .collect();
    let quiet_deals = quiet_entries.len();
    let quiet_leaks = quiet_entries.iter().filter(|entry| entry.leaked).count();
    let quiet_volume: i64 = quiet_entries
        .iter()
        .map(|entry| entry.receive_value_cents)
        .sum();
    let public_volume: i64 = world
        .tape
        .entries
        .iter()
        .map(|entry| entry.gross_cents)
        .sum();
    let denom = public_volume.saturating_add(quiet_volume);
    let quiet_share_bps = if denom <= 0 {
        0
    } else {
        engine::valuation::mul_div_sat(quiet_volume, 10_000, denom)
    };
    let final_theme_fvm = theme_average_fvm(world, &state.theme_skus);
    let theme_change_bps = if state.initial_theme_fvm <= 0 {
        0
    } else {
        engine::valuation::mul_div_sat(
            final_theme_fvm.saturating_sub(state.initial_theme_fvm),
            10_000,
            state.initial_theme_fvm,
        )
    };
    let lots_created = world.lots.lots.len();
    let lots_settled = world
        .lots
        .lots
        .values()
        .filter(|lot| lot.status == engine::lots::LotStatus::Settled)
        .count();
    let lot_clearing_bps = if lots_created == 0 {
        0
    } else {
        i64::try_from(lots_settled)
            .unwrap_or(0)
            .saturating_mul(10_000)
            / i64::try_from(lots_created).unwrap_or(1).max(1)
    };
    let credit_open_loans = world
        .credit
        .accounts
        .values()
        .filter(|account| account.loan.is_some())
        .count();
    let mut open_sides: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    for order in world
        .market
        .orders
        .values()
        .filter(|order| order.status.is_open())
    {
        let entry = open_sides
            .entry(order.sku.clone())
            .or_insert((false, false));
        match order.side {
            engine::market::OrderSide::Buy => entry.0 = true,
            engine::market::OrderSide::Sell => entry.1 = true,
        }
    }
    let quoted = open_sides.len();
    let two_sided = open_sides
        .values()
        .filter(|(bid, ask)| *bid && *ask)
        .count();
    let bot_coverage_bps = if quoted == 0 {
        0
    } else {
        i64::try_from(two_sided).unwrap_or(0).saturating_mul(10_000)
            / i64::try_from(quoted).unwrap_or(1).max(1)
    };
    let league = world.league_view(Some(&state.primary), world.world_time_ms);
    let division_id = league
        .membership
        .as_ref()
        .map(|membership| membership.division_id.clone());
    let rows = league
        .current_tables
        .iter()
        .find(|table| {
            division_id
                .as_deref()
                .is_none_or(|id| table.division_id == id)
        })
        .map(|table| table.rows.clone())
        .unwrap_or_default();
    let league_score_range_cents = if rows.is_empty() {
        0
    } else {
        let min = rows.iter().map(|row| row.score_cents).min().unwrap_or(0);
        let max = rows.iter().map(|row| row.score_cents).max().unwrap_or(0);
        max.saturating_sub(min)
    };
    let league_profile_score_cents = rows
        .iter()
        .find(|row| row.participant_id == state.primary)
        .map_or(0, |row| row.score_cents);
    let snapshot = world.to_snapshot_value().map_err(|err| err.to_string())?;
    let snapshot_bytes = serde_json::to_vec(&snapshot)
        .map_err(|err| err.to_string())?
        .len();
    let active_events = world.active_event_instances(world.world_time_ms).len();
    let campaigns_active = world
        .vault_active_campaign_views(None)
        .map_or(0, |views| views.len());
    let campaigns_total = world.vault.promo_campaigns.len();
    let promos_active_end = world.vault_active_promos().len();
    let booms_seen = world.world_events.next_boom_serial.saturating_sub(1);
    let active_boom_kinds = world.active_boom_kinds();
    Ok(AgentMetrics {
        difficulty: difficulty.as_str().to_string(),
        seed,
        days,
        ticks: total_ticks,
        sim_ms,
        catchup_7d_estimated_ms,
        time_to_first_profit_ticks: state.first_profit_tick,
        realized_profit_cents: realized,
        net_worth_cents: profile
            .net_worth_cents()
            .saturating_sub(state.injected_external_inflow_cents),
        quiet_deals,
        quiet_leaks,
        quiet_volume_cents: quiet_volume,
        quiet_share_bps,
        armory_passes_bought: world.progression.armory.total_passes_bought,
        armory_redemptions: world.progression.armory.total_redemptions,
        armory_theme_fvm_change_bps: theme_change_bps,
        lots_created,
        lots_settled,
        lot_clearing_bps,
        prediction_volume_cents: world.predictions.total_volume_cents,
        prediction_resolved: world.predictions.resolved_markets,
        prediction_trades: world.predictions.tape.len(),
        credit_utilization_peak_bps: state.peak_credit_util,
        credit_utilization_end_bps: world.credit_utilization_bps(),
        credit_outstanding_peak_cents: state.peak_credit_outstanding,
        credit_liquidations: world.credit.total_liquidations,
        credit_open_loans,
        credit_repaid: state.credit_repaid,
        injected_external_inflow_cents: state.injected_external_inflow_cents,
        bot_active: world.bots.active_count(),
        bot_bankruptcies: world.bots.total_bankruptcies,
        bot_actions: world.bots.total_actions,
        bot_coverage_bps,
        vault_full_episodes: state.full_episodes,
        vault_non_open_samples: non_open_samples,
        league_rows: rows.len(),
        league_score_range_cents,
        league_profile_score_cents,
        regime: world.sim_regime_label(),
        active_events,
        news_articles: world.world_events.articles.len(),
        gazette_issues: world.world_events.gazette_issues.len(),
        campaigns_active,
        campaigns_total,
        promos_active_peak: state.peak_active_promos,
        promos_active_end,
        booms_seen,
        active_boom_kinds,
        snapshot_bytes,
    })
}
