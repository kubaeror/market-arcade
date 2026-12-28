//! Deterministic Sticker Boom lifecycle scenario.

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use engine::world::{World, initialize_new_world};

use super::metrics::{BoomMetrics, T0, avg_demand, avg_fvm, avg_reference, bps_change};
use crate::harness::invariants::{
    HARNESS_INVARIANT_SAMPLE_LIMIT, assert_harness_invariants, check_deep_invariants,
};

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
    // Regression guard: the lifecycle scenario must keep the normal scheduled
    // event mix (flash/macro/world templates and active events) rather than
    // isolating itself by clearing events; report the live counts in notes.
    let event_mix = (
        world.world_events.content.flash_events.len(),
        world.world_events.content.macro_events.len(),
        world.world_events.content.world_events.len(),
        world.world_events.events.len(),
    );
    if event_mix.0 == 0 || event_mix.1 == 0 || event_mix.2 == 0 {
        return Err(format!(
            "sticker boom scenario must preserve normal scheduled event mix, got {}:{}:{}:{}",
            event_mix.0, event_mix.1, event_mix.2, event_mix.3
        ));
    }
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
    let baseline_avg = |world: &World| -> i64 {
        if targets.is_empty() {
            return 0;
        }
        let sum: i64 = targets
            .iter()
            .filter_map(|sku| world.derived_market_baseline(sku).ok())
            .map(|state| state.reference_cents)
            .fold(0i64, i64::saturating_add);
        sum / i64::try_from(targets.len()).unwrap_or(1)
    };
    let pre_reference = avg_reference(&world, &targets);
    let pre_baseline = baseline_avg(&world);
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
    let peak_baseline = baseline_avg(&world);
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
    let end_baseline = baseline_avg(&world);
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
    let end_fvm_move_bps = bps_change(pre_fvm, end_fvm);
    let mut failures = Vec::new();
    if !(800..=8_500).contains(&peak_reference_rise_bps) {
        failures.push(format!(
            "peak reference rise {peak_reference_rise_bps} bps outside 800..=8500"
        ));
    }
    if end_reference >= peak_reference {
        failures.push(format!(
            "reference failed to revert: peak {peak_reference} end {end_reference}"
        ));
    }
    if end_reference_move_bps.abs() > 1_000 {
        failures.push(format!(
            "reference end move {end_reference_move_bps} bps exceeds +/-1000"
        ));
    }
    if end_fvm_move_bps.abs() > 1_000 {
        failures.push(format!(
            "FVM end move {end_fvm_move_bps} bps exceeds +/-1000"
        ));
    }
    if (end_pop - pre_pop).abs() > 2_000 {
        failures.push(format!(
            "category popularity end move {} bps exceeds +/-2000",
            end_pop - pre_pop
        ));
    }
    if (end_demand - pre_demand).abs() > 2_000 {
        failures.push(format!(
            "demand end move {} bps exceeds +/-2000",
            end_demand - pre_demand
        ));
    }
    if supply_injected_qty == 0 {
        failures.push("supply wave missing".to_string());
    }
    if !failures.is_empty() {
        let record_applied = record
            .as_ref()
            .map_or(0, |record| record.reference_applied_bps);
        return Err(format!(
            "sticker boom lifecycle bounds failed: {} | pre_ref {pre_reference} peak_ref {peak_reference} end_ref {end_reference} pre_fvm {pre_fvm} peak_fvm {peak_fvm} end_fvm {end_fvm} rise_bps {peak_reference_rise_bps} fvm_rise_bps {} end_ref_move_bps {end_reference_move_bps} end_fvm_move_bps {end_fvm_move_bps} baselines pre {pre_baseline} peak {peak_baseline} end {end_baseline} pop {pre_pop}->{peak_pop}->{end_pop} demand {pre_demand}->{peak_demand}->{end_demand} posted {record_applied} supply_injected {supply_injected_qty} duration_ms {duration} mid_ticks {mid_ticks}",
            bps_change(pre_fvm, peak_fvm),
            failures.join("; ")
        ));
    }
    let invariants =
        assert_harness_invariants(&world, "sticker boom", HARNESS_INVARIANT_SAMPLE_LIMIT)?;
    let _ = check_deep_invariants(&world, "sticker boom")?;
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
            "tick_ms={} boom_duration_ms={} mid_ticks={} end_demand={} event_mix={}:{}:{}:{}",
            world.rules.tick_ms,
            duration,
            mid_ticks,
            end_demand,
            event_mix.0,
            event_mix.1,
            event_mix.2,
            event_mix.3
        ),
        invariants,
    })
}
