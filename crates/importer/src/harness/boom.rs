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
    let promo_discount_max_bps = promo_meta.map_or(0, |campaign| campaign.discount_bps.max_bps);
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
