//! Task T44: deeper fundamentals, demand cycles, forecast accuracy and
//! cross-SKU hedging invariants.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::economy::{ExternalFundingKind, fund_external_contribution, money_supply};
use engine::ledger::LedgerKind;
use engine::market::requests::OrderRequest;
use engine::sim::forecast::{
    MAX_FORECAST_FIRM_ID_LEN, MAX_FORECAST_SKU_LEN, MAX_PENDING_FORECASTS,
};
use engine::valuation::{
    MAX_DEMAND_SHOCKS, MAX_FUNDAMENTAL_SERIES_POINTS, MAX_HEDGE_ACTORS, compute_fundamental_anchor,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund_external_contribution(
        &mut world,
        &profile,
        Wallet::Vault,
        500_000_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "fundamentals test funding",
        T0,
    )
    .expect("vault funding");
    fund_external_contribution(
        &mut world,
        &profile,
        Wallet::Market,
        50_000_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "fundamentals test funding",
        T0,
    )
    .expect("market funding");
    (world, profile)
}

fn setup_with_bots(name: &str) -> (World, String, String) {
    let (mut world, profile) = setup(name);
    world.ensure_bots_initialized(T0);
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "analyst")
        .or_else(|| world.bots.bots.values().find(|bot| bot.is_active()))
        .map(|bot| bot.id.clone())
        .expect("active bot firm");
    (world, profile, firm_id)
}

fn stackable_tradable_skus(world: &World, min: usize) -> Vec<String> {
    let mut out: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| (world.sku_fvm_cents(sku), sku.clone()))
        .collect();
    out.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    assert!(out.len() >= min, "not enough stackable tradable SKUs");
    out.into_iter().map(|(_, sku)| sku).collect()
}

#[test]
fn demand_cycles_and_shocks_move_anchors_and_flow_without_collar_breaks() {
    let (mut world, _profile, firm_id) = setup_with_bots("DeepDemand");
    world.rules.simulation.fundamentals.demand_cycles_enabled = true;
    let sku = STICKER.to_string();
    let tick_ms = world.rules.tick_ms.max(1);
    let cycle_ticks = i64::try_from(world.rules.simulation.fundamentals.demand_cycle_ticks)
        .unwrap_or(288)
        .max(1);
    let mut best_pos = (0i64, T0);
    let mut best_neg = (0i64, T0);
    for step in 0..cycle_ticks {
        let at = T0.saturating_add(step.saturating_mul(tick_ms));
        let cycle = world.demand_cycle_bps_at(&sku, at);
        if cycle > best_pos.0 {
            best_pos = (cycle, at);
        }
        if cycle < best_neg.0 {
            best_neg = (cycle, at);
        }
    }
    assert!(best_pos.0 > 0 && best_neg.0 < 0, "cycle must oscillate");
    assert!(
        best_pos.0.abs()
            <= i64::try_from(world.rules.simulation.fundamentals.demand_amplitude_bps)
                .unwrap_or(1500)
    );

    world.world_time_ms = best_pos.1;
    let positive_anchor = compute_fundamental_anchor(&world, &sku);
    world.world_time_ms = best_neg.1;
    let negative_anchor = compute_fundamental_anchor(&world, &sku);
    assert_eq!(positive_anchor.demand_cycle_bps, best_pos.0);
    assert_eq!(negative_anchor.demand_cycle_bps, best_neg.0);
    assert!(
        positive_anchor.anchor_cents > negative_anchor.anchor_cents,
        "positive demand cycle must raise anchor: {} vs {}",
        positive_anchor.anchor_cents,
        negative_anchor.anchor_cents
    );
    for anchor in [&positive_anchor, &negative_anchor] {
        assert!(anchor.anchor_cents > 0);
        assert!(
            anchor.anchor_cents >= (anchor.market_reference_cents / 2).max(1),
            "anchor must respect lower collar"
        );
        assert!(
            anchor.anchor_cents <= anchor.market_reference_cents.saturating_mul(2),
            "anchor must respect upper collar"
        );
    }

    // Demand shock moves anchor and agent model fair value in the same direction.
    world.world_time_ms = T0;
    let baseline = world.clone();
    let before_anchor = compute_fundamental_anchor(&world, &sku);
    let before_quote = world
        .agent_reservation_price(&firm_id, &sku)
        .expect("baseline quote");
    assert!(world.record_fundamental_demand_shock(&sku, 2_500, 100, T0));
    assert!(world.demand_shock_bps(&sku) > 0);
    let after_anchor = compute_fundamental_anchor(&world, &sku);
    assert!(
        after_anchor.anchor_cents > before_anchor.anchor_cents,
        "positive demand shock must raise anchor"
    );
    let after_quote = world
        .agent_reservation_price(&firm_id, &sku)
        .expect("shock quote");
    assert!(
        after_quote.fair_cents >= before_quote.fair_cents,
        "demand shock must not lower agent fair value"
    );
    let baseline_quote = baseline
        .agent_reservation_price(&firm_id, &sku)
        .expect("control quote");
    assert!(
        after_quote.fair_cents > baseline_quote.fair_cents,
        "agent order flow/fair value must move with demand anchor"
    );
    // Demand shock expires deterministically.
    let expiry_ms = T0 + 100 * tick_ms + 1;
    assert_eq!(world.demand_shock_bps_at(&sku, expiry_ms), 0);
    assert!(world.demand_adjustment_bps_at(&sku, T0) > 0);

    // Supply shock: burn raises pressure/anchor, mint lowers it.
    let supply_sku = "skin-24736fc09703_fn_normal".to_string();
    let (mut burn_world, _) = setup("DeepSupply");
    let base = compute_fundamental_anchor(&burn_world, &supply_sku);
    assert!(burn_world.record_fundamental_supply_shock(&supply_sku, 0, 500, 0));
    let burned = compute_fundamental_anchor(&burn_world, &supply_sku);
    assert!(burn_world.fundamental_pressure_bps(&supply_sku) > 0);
    assert!(
        burned.anchor_cents > base.anchor_cents,
        "burn supply shock must raise anchor: base={} burned={} pressure={} scarcity={} ref={} fvm={}",
        base.anchor_cents,
        burned.anchor_cents,
        burn_world.fundamental_pressure_bps(&supply_sku),
        burned.supply_scarcity_bps,
        base.market_reference_cents,
        base.market_fvm_cents
    );
    let (mut mint_world, _) = setup("DeepSupplyMint");
    assert!(mint_world.record_fundamental_supply_shock(&supply_sku, 500, 0, 0));
    let minted = compute_fundamental_anchor(&mint_world, &supply_sku);
    assert!(mint_world.fundamental_pressure_bps(&supply_sku) < 0);
    assert!(
        minted.anchor_cents < base.anchor_cents,
        "mint supply shock must lower anchor"
    );
    for anchor in [&base, &burned, &minted] {
        assert!(anchor.anchor_cents >= (anchor.market_reference_cents / 2).max(1));
        assert!(anchor.anchor_cents <= anchor.market_reference_cents.saturating_mul(2));
    }
}

#[test]
fn demand_cycles_default_off_keeps_legacy_anchor_and_series_bounded() {
    let (mut world, _profile) = setup("DeepOff");
    let sku = STICKER.to_string();
    assert!(!world.rules.simulation.fundamentals.demand_cycles_enabled);
    let before = compute_fundamental_anchor(&world, &sku);
    assert_eq!(world.demand_cycle_bps(&sku), 0);
    assert_eq!(world.demand_shock_bps(&sku), 0);
    assert!(!world.record_fundamental_demand_shock(&sku, 1_000, 10, T0));
    world.world_time_ms = T0 + 50 * world.rules.tick_ms.max(1);
    let after = compute_fundamental_anchor(&world, &sku);
    assert_eq!(before.anchor_cents, after.anchor_cents);
    assert_eq!(after.demand_adjustment_bps, 0);
    assert_eq!(world.demand_cycle_bps_at(&sku, world.world_time_ms), 0);
    assert!(world.fundamentals.demand_shocks.is_empty());

    // Config disabled entirely: market-only anchor, no series demand.
    world.rules.simulation.fundamentals.enabled = false;
    let disabled = compute_fundamental_anchor(&world, &sku);
    assert_eq!(disabled.anchor_cents, world.sku_fvm_cents(&sku).max(1));
    assert_eq!(disabled.inputs.market_weight_bps, 10_000);
    assert_eq!(disabled.demand_adjustment_bps, 0);

    // Enabled series is bounded, deterministic and contains both cycle phases.
    let (mut cyclic, _profile) = setup("DeepSeries");
    cyclic.rules.simulation.fundamentals.demand_cycles_enabled = true;
    assert!(cyclic.record_fundamental_demand_shock(&sku, 1_000, 500, T0));
    let first = cyclic.fundamental_series(&sku, 500);
    let second = cyclic.fundamental_series(&sku, 500);
    assert_eq!(first, second);
    assert!(first.len() <= MAX_FUNDAMENTAL_SERIES_POINTS);
    assert!(first.windows(2).all(|pair| pair[0].at_ms < pair[1].at_ms));
    assert!(first.iter().all(|point| {
        point.anchor_cents > 0
            && point.demand_cycle_bps.abs() <= 2_500
            && point.demand_shock_bps.abs() <= 2_500
            && point.demand_adjustment_bps.abs() <= 10_000
    }));
    assert!(
        first.iter().any(|point| point.demand_cycle_bps > 0)
            && first.iter().any(|point| point.demand_cycle_bps < 0)
    );
    // Sparse demand state caps and metrics remain bounded. Use real catalog
    // SKUs so the shock/write/cap/eviction path is exercised (not rejected).
    let real_skus: Vec<String> = cyclic
        .catalog
        .skus
        .keys()
        .take(MAX_DEMAND_SHOCKS + 10)
        .cloned()
        .collect();
    assert!(
        real_skus.len() > MAX_DEMAND_SHOCKS,
        "curated catalog must contain enough real SKUs for cap test"
    );
    for sku_name in &real_skus {
        assert!(
            cyclic.record_fundamental_demand_shock(sku_name, 500, 1_000, T0),
            "real SKU shock must be accepted: {sku_name}"
        );
    }
    assert_eq!(cyclic.fundamentals.demand_shocks.len(), MAX_DEMAND_SHOCKS);
    assert!(
        !cyclic
            .fundamentals
            .demand_shocks
            .contains_key(&real_skus[0]),
        "oldest deterministic shock must be evicted at cap"
    );
    assert!(
        cyclic
            .fundamentals
            .demand_shocks
            .contains_key(real_skus.last().expect("last real sku"))
    );
    let metrics = cyclic.fundamental_metrics();
    assert!(metrics.demand_shocks_recorded > MAX_DEMAND_SHOCKS as u64);
    assert!(metrics.demand_cycles_enabled);
    assert!(metrics.active_demand_shocks <= cyclic.fundamentals.demand_shocks.len());
}

#[test]
fn analyst_forecasts_update_and_track_accuracy_and_bias_deterministically() {
    let (mut world, _profile, firm_id) = setup_with_bots("DeepForecast");
    let sku = STICKER.to_string();

    // Default config keeps forecast state empty until explicitly enabled/tracked.
    assert!(world.forecasts.is_empty());
    let first = world
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("forecast");
    assert_eq!(first.firm_id, firm_id);
    assert_eq!(first.sku, sku);
    assert_eq!(first.base_fvm_cents, world.sku_fvm_cents(&sku).max(1));
    assert!(
        first.predicted_change_bps.abs() <= 10_000,
        "forecast must stay bounded"
    );
    assert_eq!(world.forecasts.pending.len(), 1);
    assert_eq!(world.analyst_forecast_metrics().total_issued, 1);

    // Deterministic replica world produces identical forecast state.
    let (mut replica, _profile, _firm) = setup_with_bots("DeepForecast");
    let replica_forecast = replica
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("replica forecast");
    assert_eq!(first, replica_forecast);
    assert_eq!(world.forecasts.pending, replica.forecasts.pending);

    // Pre-maturity update replaces the pending forecast and counts an update.
    let tick_ms = world.rules.tick_ms.max(1);
    let update_at = T0 + tick_ms;
    let updated = world
        .record_analyst_forecast(&firm_id, &sku, update_at)
        .expect("updated forecast");
    assert_eq!(world.forecasts.pending.len(), 1);
    assert_eq!(world.forecasts.total_issued, 1);
    assert_eq!(world.forecasts.total_updates, 1);
    assert_eq!(updated.issued_at_ms, update_at);
    assert_eq!(world.analyst_forecast_stats(&firm_id).unwrap().updates, 1);
    assert_eq!(
        world.latest_analyst_forecast(&firm_id, &sku),
        Some(&updated)
    );
    // Replica update matches deterministically.
    let _ = replica
        .record_analyst_forecast(&firm_id, &sku, update_at)
        .expect("replica update");
    assert_eq!(world.forecasts.pending, replica.forecasts.pending);

    // Before maturity nothing evaluates.
    let before_horizon = update_at + tick_ms;
    assert_eq!(world.update_analyst_forecasts(before_horizon), 0);
    assert_eq!(world.forecasts.total_evaluated, 0);

    let horizon_ms = update_at.saturating_add(
        i64::from(world.rules.simulation.fundamentals.forecast_horizon_ticks)
            .saturating_mul(tick_ms),
    );
    world.world_time_ms = horizon_ms;
    let evaluated = world.update_analyst_forecasts(horizon_ms);
    assert_eq!(evaluated, 1);
    assert_eq!(world.forecasts.pending.len(), 0);
    assert_eq!(world.forecasts.total_evaluated, 1);
    let stats = world.analyst_forecast_stats(&firm_id).expect("stats");
    assert_eq!(stats.evaluated, 1);
    assert_eq!(stats.issued, 1);
    assert_eq!(stats.updates, 1);
    assert!(stats.score_bps >= 0 && stats.score_bps <= 10_000);
    assert!(stats.bias_bps.abs() <= 100_000);
    assert!(stats.last_evaluated_tick.is_some());
    let metrics = world.analyst_forecast_metrics();
    assert_eq!(metrics.total_evaluated, 1);
    assert_eq!(metrics.tracked_firms, 1);
    assert!(metrics.aggregate_score_bps >= 0 && metrics.aggregate_score_bps <= 10_000);
    // Replica evaluation matches.
    replica.world_time_ms = horizon_ms;
    assert_eq!(replica.update_analyst_forecasts(horizon_ms), 1);
    assert_eq!(world.forecasts.stats, replica.forecasts.stats);
    assert_eq!(
        world.analyst_forecast_metrics(),
        replica.analyst_forecast_metrics()
    );

    // Auto tracking creates bounded forecasts only when enabled.
    let (mut manual, _, _) = setup_with_bots("DeepForecastManual");
    manual.on_forecasts_tick(T0 + tick_ms);
    assert_eq!(manual.forecasts.pending.len(), 0);
    assert_eq!(manual.forecasts.stats.len(), 0);
    world
        .rules
        .simulation
        .fundamentals
        .forecast_tracking_enabled = true;
    world.on_forecasts_tick(horizon_ms + tick_ms);
    let pending_after_track = world.forecasts.pending.len();
    assert!(pending_after_track <= MAX_PENDING_FORECASTS);
    assert!(world.forecasts.last_tick.is_some());
    world.on_forecasts_tick(horizon_ms + tick_ms);
    assert_eq!(
        world.forecasts.pending.len(),
        pending_after_track,
        "forecast tick hook must be idempotent per tick"
    );

    // Disabled fundamentals/agent models reject forecast creation cleanly.
    let (mut disabled, _, _) = setup_with_bots("DeepForecastOff");
    disabled.rules.simulation.fundamentals.enabled = false;
    assert!(
        disabled
            .record_analyst_forecast(&firm_id, &sku, T0)
            .is_none()
    );
    disabled.on_forecasts_tick(T0);
    assert!(disabled.forecasts.is_empty());
}

#[test]
fn hedging_trims_exposure_within_caps_and_conserves_ledger_and_supply() {
    let (mut world, alice) = setup("DeepHedge");
    world.rules.simulation.fundamentals.max_hedge_ratio_bps = 2_500;
    let skus = stackable_tradable_skus(&world, 2);
    let high = skus
        .iter()
        .max_by(|left, right| {
            world
                .sku_fvm_cents(left)
                .cmp(&world.sku_fvm_cents(right))
                .then_with(|| left.cmp(right))
        })
        .expect("high sku")
        .clone();
    let low = skus
        .iter()
        .find(|sku| **sku != high)
        .expect("low sku")
        .clone();
    world
        .mint_stack(&alice, &high, 1_000, 100_000, "test", None, None)
        .expect("mint high");
    world
        .mint_stack(&alice, &low, 10, 1_000, "test", None, None)
        .expect("mint low");

    let buyer = world
        .create_profile("DeepHedgeBuyer", Difficulty::Standard, None, T0)
        .expect("buyer")
        .id;
    let high_fvm = world.sku_fvm_cents(&high).max(1);
    let bid_price = (high_fvm / 4).max(1);
    let bid_qty = 500i64;
    fund_external_contribution(
        &mut world,
        &buyer,
        Wallet::Market,
        bid_price.saturating_mul(bid_qty).saturating_mul(2),
        ExternalFundingKind::ExternalTopUp,
        None,
        "hedge buyer funding",
        T0,
    )
    .expect("buyer funding");
    world
        .place_order(
            &buyer,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: high.clone(),
                price_cents: Some(bid_price),
                qty: bid_qty,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting bid");

    let before_supply = money_supply(&world);
    assert_eq!(before_supply.conservation_residual_cents, 0);
    let before_house_fees = before_supply.house_fees_cents;
    let before_alice_market = world.venue_balance(&alice, Wallet::Market);
    let before_alice_high =
        world.available_units_for(domain::enums::TradePlatform::Market, &alice, &high, true);

    let plan = world
        .plan_portfolio_hedge(&alice, T0)
        .expect("enabled hedge plan");
    assert!(
        !plan.legs.is_empty(),
        "overweight exposure must produce legs"
    );
    assert!(plan.total_exposure_cents > 0);
    assert_eq!(plan.max_weight_bps, 7_500);
    assert!(plan.projected_risk_cents < plan.before_risk_cents);
    assert!(plan.legs.iter().all(|leg| leg.side == "sell"
        && leg.qty <= 1_000
        && leg.exposure_after_cents < leg.exposure_before_cents));

    let execution = world
        .execute_portfolio_hedge(&alice, T0)
        .expect("execute hedge")
        .expect("enabled execution");
    assert!(execution.filled_units > 0, "hedge should fill against bid");
    assert!(execution.gross_cents > 0);
    assert!(execution.fee_cents >= 0);
    let after_supply = money_supply(&world);
    assert_eq!(
        after_supply.total_cents, before_supply.total_cents,
        "hedge settlement must conserve total money supply"
    );
    assert_eq!(
        after_supply.conservation_residual_cents,
        before_supply.conservation_residual_cents
    );
    assert_eq!(after_supply.conservation_residual_cents, 0);
    assert_eq!(
        after_supply.house_fees_cents,
        before_house_fees.saturating_add(execution.fee_cents)
    );
    assert_eq!(
        world.venue_balance(&alice, Wallet::Market),
        before_alice_market
            .saturating_add(execution.gross_cents)
            .saturating_sub(execution.fee_cents)
    );
    let after_alice_high =
        world.available_units_for(domain::enums::TradePlatform::Market, &alice, &high, true);
    assert!(after_alice_high < before_alice_high);
    assert!(
        world
            .ledger
            .iter()
            .any(|entry| entry.profile_id == alice && entry.kind == LedgerKind::MarketSettlement)
    );
    assert!(
        world
            .ledger
            .iter()
            .any(|entry| entry.profile_id == alice && entry.kind == LedgerKind::Fee)
    );
    assert!(
        world
            .profile(&alice)
            .is_some_and(|profile| profile.balances.market_cents >= 0)
    );

    // Rebalance cadence blocks an immediate second hedge at the same tick.
    assert!(world.plan_portfolio_hedge(&alice, T0).is_none());
    assert!(world.execute_portfolio_hedge(&alice, T0).unwrap().is_none());

    // Disabled hedging produces no plan and no mutation.
    let (mut disabled, disabled_profile) = setup("DeepHedgeOff");
    disabled
        .mint_stack(&disabled_profile, STICKER, 100, 1_000, "test", None, None)
        .expect("mint");
    disabled.rules.simulation.fundamentals.hedging_enabled = false;
    assert!(
        disabled
            .plan_portfolio_hedge(&disabled_profile, T0)
            .is_none()
    );
    assert!(
        disabled
            .execute_portfolio_hedge(&disabled_profile, T0)
            .unwrap()
            .is_none()
    );
    assert!(disabled.fundamentals.hedge_ticks.is_empty());
}

#[test]
fn demand_forecast_and_hedge_state_snapshot_roundtrips_bounded() {
    let (mut world, profile, firm_id) = setup_with_bots("DeepSnapshot");
    world.rules.simulation.fundamentals.demand_cycles_enabled = true;
    world.rules.simulation.fundamentals.max_hedge_ratio_bps = 2_500;
    let sku = STICKER.to_string();
    assert!(world.record_fundamental_demand_shock(&sku, 1_000, 50, T0));
    let _ = world
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("forecast");
    world
        .mint_stack(&profile, &sku, 100, 1_000, "test", None, None)
        .expect("mint");
    let value = world.to_snapshot_value().expect("snapshot");
    assert!(value.get("forecasts").is_some());
    assert!(value.get("fundamentals").is_some());
    let loaded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    assert_eq!(loaded.forecasts, world.forecasts);
    assert_eq!(loaded.fundamentals, world.fundamentals);
    let reencoded = loaded.to_snapshot_value().expect("reencode snapshot");
    assert_eq!(reencoded, value);

    // Default disabled world has no forecast/fundamental keys.
    let (fresh, _) = setup("DeepSnapshotOff");
    let fresh_value = fresh.to_snapshot_value().expect("fresh snapshot");
    assert!(fresh_value.get("forecasts").is_none());
    assert!(fresh_value.get("fundamentals").is_none());
}

#[test]
fn forecast_late_evaluation_uses_horizon_fvm_and_length_caps_apply_on_write() {
    let (mut early, _profile, firm_id) = setup_with_bots("DeepForecastHorizon");
    let (mut late, _profile2, _firm2) = setup_with_bots("DeepForecastHorizon");
    let sku = STICKER.to_string();
    let early_forecast = early
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("early forecast");
    let _ = late
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("late forecast");
    let tick_ms = early.rules.tick_ms.max(1);
    let horizon_ms = i64::try_from(early_forecast.horizon_tick)
        .unwrap_or(i64::MAX)
        .saturating_mul(tick_ms);
    early.world_time_ms = horizon_ms;
    assert_eq!(early.update_analyst_forecasts(horizon_ms), 1);
    // Evaluate the same forecast much later; it must use the horizon FVM, not
    // the call-time FVM, so stats match the on-time evaluation exactly.
    let late_call_ms = horizon_ms.saturating_add(20 * tick_ms);
    late.world_time_ms = late_call_ms;
    assert_eq!(late.update_analyst_forecasts(late_call_ms), 1);
    let early_stats = early.analyst_forecast_stats(&firm_id).expect("early stats");
    let late_stats = late.analyst_forecast_stats(&firm_id).expect("late stats");
    assert_eq!(
        (
            early_stats.score_bps,
            early_stats.bias_bps,
            early_stats.correct,
            early_stats.sum_abs_error_bps,
            early_stats.sum_signed_error_bps,
        ),
        (
            late_stats.score_bps,
            late_stats.bias_bps,
            late_stats.correct,
            late_stats.sum_abs_error_bps,
            late_stats.sum_signed_error_bps,
        ),
        "late forecast evaluation must use maturity-time FVM"
    );

    // Overlong firm/SKU identifiers are rejected before state mutation.
    let before_pending = early.forecasts.pending.len();
    let before_issued = early.forecasts.total_issued;
    let long_firm = "f".repeat(MAX_FORECAST_FIRM_ID_LEN + 1);
    let long_sku = "s".repeat(MAX_FORECAST_SKU_LEN + 1);
    assert!(
        early
            .record_analyst_forecast(&long_firm, &sku, T0)
            .is_none()
    );
    assert!(
        early
            .record_analyst_forecast(&firm_id, &long_sku, T0)
            .is_none()
    );
    assert_eq!(early.forecasts.pending.len(), before_pending);
    assert_eq!(early.forecasts.total_issued, before_issued);
}

#[test]
fn forecast_evaluation_uses_touched_market_fvm_for_materialized_sku() {
    let (mut early, _profile, firm_id) = setup_with_bots("DeepForecastTouched");
    let (mut late, _profile2, _firm2) = setup_with_bots("DeepForecastTouched");
    let sku = STICKER.to_string();
    // Materialize the SKU through a real public reference shock so touched
    // state FVM differs from the pure baseline series.
    early
        .apply_reference_shock(&sku, 1_500)
        .expect("touched shock");
    late.apply_reference_shock(&sku, 1_500)
        .expect("touched shock");
    assert!(early.market.skus.contains_key(&sku));
    let touched_fvm = early.sku_fvm_cents(&sku).max(1);
    let baseline_fvm = early
        .derived_market_baseline(&sku)
        .expect("baseline")
        .fvm_cents
        .max(1);
    assert_ne!(
        touched_fvm, baseline_fvm,
        "touched and baseline FVM must differ for this regression"
    );
    let forecast = early
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("forecast");
    assert_eq!(
        forecast.base_fvm_cents, touched_fvm,
        "issue-time base uses touched actual market FVM"
    );
    let _ = late
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("late forecast");
    let tick_ms = early.rules.tick_ms.max(1);
    let horizon_ms = i64::try_from(forecast.horizon_tick)
        .unwrap_or(i64::MAX)
        .saturating_mul(tick_ms);
    early.world_time_ms = horizon_ms;
    assert_eq!(early.update_analyst_forecasts(horizon_ms), 1);
    let on_time = early.analyst_forecast_stats(&firm_id).expect("stats");
    // Touched state stayed materialized at the same FVM, so realized change
    // is zero and the recorded signed error equals the prediction.
    assert_eq!(
        on_time.bias_bps,
        forecast.predicted_change_bps.clamp(-100_000, 100_000),
        "realized change must be measured against touched market FVM"
    );
    // Delayed evaluation must match on-time evaluation for the same state.
    let late_ms = horizon_ms.saturating_add(20 * tick_ms);
    late.world_time_ms = late_ms;
    assert_eq!(late.update_analyst_forecasts(late_ms), 1);
    let delayed = late.analyst_forecast_stats(&firm_id).expect("stats");
    assert_eq!(on_time.bias_bps, delayed.bias_bps);
    assert_eq!(on_time.score_bps, delayed.score_bps);
    assert_eq!(on_time.sum_abs_error_bps, delayed.sum_abs_error_bps);
}

#[test]
fn fundamentals_hydration_clamps_maps_and_preserves_disabled_forecasts() {
    let (mut world, _profile, firm_id) = setup_with_bots("DeepHydrate");
    let sku = STICKER.to_string();
    world
        .record_analyst_forecast(&firm_id, &sku, T0)
        .expect("forecast");
    {
        let state = &mut *world.fundamentals;
        for index in 0..(MAX_DEMAND_SHOCKS + 5) {
            state.demand_shocks.insert(
                format!("hydrate_shock_{index:04}"),
                engine::valuation::FundamentalDemandShock {
                    delta_bps: 99_999,
                    started_at_ms: T0,
                    expires_at_ms: T0 + 100,
                },
            );
        }
        for index in 0..(MAX_HEDGE_ACTORS + 5) {
            state.hedge_ticks.insert(
                format!("hydrate_actor_{index:04}"),
                u64::try_from(index).unwrap_or(0),
            );
        }
    }
    // Simulate a snapshot loaded under disabled fundamentals: state must be
    // preserved/clamped, not cleared.
    world.rules.simulation.fundamentals.enabled = false;
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut loaded = World::from_snapshot_value(snapshot).expect("decode");
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(loaded.fundamentals.demand_shocks.len(), MAX_DEMAND_SHOCKS);
    assert_eq!(loaded.fundamentals.hedge_ticks.len(), MAX_HEDGE_ACTORS);
    assert!(
        loaded
            .fundamentals
            .demand_shocks
            .values()
            .all(|shock| shock.delta_bps.abs() <= 10_000)
    );
    assert_eq!(loaded.forecasts, world.forecasts);
    assert!(loaded.record_analyst_forecast(&firm_id, &sku, T0).is_none());
    assert_eq!(money_supply(&loaded).conservation_residual_cents, 0);
}
