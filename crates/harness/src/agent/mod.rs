//! Runs the scripted agent simulation for one difficulty and returns metrics.

use std::time::Instant;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use engine::progression::armory;

mod actions;
mod metrics;

use super::AgentMetrics;
use actions::{
    CHUNK_TICKS, attempt_credit_and_bundle, market_sell_if_unlocked, market_trade, prediction_buy,
    quiet_buy_indication, reachable_armory_offer, record_vault_states, setup_world,
};
use metrics::{assert_invariants, collect_metrics};

/// Returns an error when world initialization or snapshot serialization fails.
#[allow(clippy::too_many_lines)]
pub fn run_agent_simulation(
    catalog: &Catalog,
    content: &ContentBundle,
    difficulty: Difficulty,
    seed: u64,
    days: u32,
) -> Result<AgentMetrics, String> {
    let (mut world, mut state) =
        setup_world(catalog, content, difficulty).map_err(|e| e.to_string())?;
    let mut start_supply = engine::economy::money_supply(&world);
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
        if processed_ticks == 0 {
            // Capture the baseline after the first chunk seeds the lazy legacy
            // bot population and its external initial capital; inflation bounds
            // measure ongoing supply growth, not one-time world capitalization.
            start_supply = engine::economy::money_supply(&world);
        }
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
    let (invariants, deep) = assert_invariants(&world, &state)?;
    let end_supply = engine::economy::money_supply(&world);
    let inflation_supply_growth_bps = if start_supply.total_cents > 0 {
        engine::valuation::mul_div_sat(
            end_supply
                .total_cents
                .saturating_sub(start_supply.total_cents),
            10_000,
            start_supply.total_cents,
        )
    } else {
        0
    };
    let max_inflation_bps =
        super::invariants::HARNESS_MAX_INFLATION_BPS.saturating_mul(i64::from(days.max(1)));
    if inflation_supply_growth_bps.abs() > max_inflation_bps {
        return Err(format!(
            "agent simulation supply growth {} bps exceeds +/-{} bps bound ({} bps/day)",
            inflation_supply_growth_bps,
            max_inflation_bps,
            super::invariants::HARNESS_MAX_INFLATION_BPS
        ));
    }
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
        invariants,
        deep,
        inflation_supply_growth_bps,
    )
    .map_err(|err| format!("collect metrics: {err}"))?;
    Ok(metrics)
}
