//! Agent-simulation invariant and metric collection helpers.

use std::collections::BTreeMap;

use crate::harness::invariants::{
    HARNESS_INVARIANT_SAMPLE_LIMIT, HarnessDeepMetrics, HarnessInvariantMetrics,
    assert_harness_invariants,
};
use domain::enums::Difficulty;
use engine::world::World;

use super::AgentMetrics;
use super::actions::{ScriptProfile, theme_average_fvm};

pub(super) fn assert_invariants(
    world: &World,
    state: &ScriptProfile,
) -> Result<(HarnessInvariantMetrics, HarnessDeepMetrics), String> {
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
    let invariants =
        assert_harness_invariants(world, "agent simulation", HARNESS_INVARIANT_SAMPLE_LIMIT)?;
    let deep = crate::harness::invariants::check_deep_invariants(world, "agent simulation")?;
    Ok((invariants, deep))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn collect_metrics(
    world: &World,
    state: &ScriptProfile,
    difficulty: Difficulty,
    seed: u64,
    days: u32,
    total_ticks: u64,
    sim_ms: u128,
    catchup_7d_estimated_ms: u128,
    non_open_samples: u64,
    invariants: HarnessInvariantMetrics,
    deep: HarnessDeepMetrics,
    inflation_supply_growth_bps: i64,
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
    let population_bands = world.active_agent_band_counts();
    let mut venue_fills: BTreeMap<String, u64> = BTreeMap::new();
    let mut venue_volume_cents: BTreeMap<String, i64> = BTreeMap::new();
    for entry in &world.tape.entries {
        let key = entry.venue.as_str().to_string();
        let fills = venue_fills.entry(key.clone()).or_insert(0);
        *fills = fills.saturating_add(1);
        let volume = venue_volume_cents.entry(key).or_insert(0);
        *volume = volume.saturating_add(entry.gross_cents.max(0));
    }
    let mut tape_fills_total = u64::try_from(world.tape.entries.len()).unwrap_or(u64::MAX);
    for deal in world.quiet.deals.values() {
        if deal.status != engine::quiet::QuietDealStatus::Settled {
            continue;
        }
        let Some(settlement) = &deal.settlement else {
            continue;
        };
        let key = "quiet".to_string();
        let fills = venue_fills.entry(key.clone()).or_insert(0);
        *fills = fills.saturating_add(1);
        tape_fills_total = tape_fills_total.saturating_add(1);
        let volume = venue_volume_cents.entry(key).or_insert(0);
        *volume = volume.saturating_add(
            settlement
                .give_value_cents
                .max(settlement.receive_value_cents)
                .max(0),
        );
    }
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
        snapshot_compressed_bytes: deep.snapshot_compressed_bytes,
        snapshot_uncompressed_bytes: deep.snapshot_uncompressed_bytes,
        snapshot_roundtrip_equal: deep.snapshot_roundtrip_equal,
        population_bands,
        venue_fills,
        venue_volume_cents,
        tape_fills_total,
        inflation_supply_growth_bps,
        deep,
        invariants,
    })
}
