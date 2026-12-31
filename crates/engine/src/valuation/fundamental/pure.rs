use serde::{Deserialize, Serialize};

use crate::world::World;

use super::inputs::{build_fundamental_inputs_at, build_fundamental_inputs_at_with_fvm};

/// Read-only aggregate fundamental counters for T50/T58 observability.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundamentalMetrics {
    /// SKUs with recorded supply-chain flow counters.
    pub tracked_flow_skus: usize,
    /// Currently active demand shocks at world time.
    pub active_demand_shocks: usize,
    /// Cumulative accepted demand shocks.
    pub demand_shocks_recorded: u64,
    /// Cumulative accepted supply shock notifications.
    pub supply_shocks_recorded: u64,
    /// Sum of tracked minted flow units.
    pub total_flow_minted_units: u64,
    /// Sum of tracked burned flow units.
    pub total_flow_burned_units: u64,
    /// Sum of tracked flow demand events.
    pub total_demand_events: u64,
    /// Whether T44 demand cycles/shocks are enabled.
    pub demand_cycles_enabled: bool,
}

/// One point in the bounded observable fundamental series for a SKU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundamentalSeriesPoint {
    /// Game timestamp of the sample.
    pub at_ms: i64,
    /// Anchor cents at that demand phase with current market state.
    pub anchor_cents: i64,
    /// Cyclic demand component in bps.
    pub demand_cycle_bps: i64,
    /// Active demand shock component in bps.
    pub demand_shock_bps: i64,
    /// Combined bounded demand adjustment in bps.
    pub demand_adjustment_bps: i64,
}

/// Captured deterministic inputs for one fundamental anchor computation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundamentalInputs {
    /// SKU id.
    pub sku: String,
    /// Non-recursive market reference basis (touched reference or catalog seed).
    pub market_reference_cents: i64,
    /// Current market FVM in cents (used as the market blend target).
    pub market_fvm_cents: i64,
    /// Container replacement cost (container + required key) in cents.
    pub container_cost_cents: i64,
    /// Required key cost included in the container cost, when applicable.
    pub key_cost_cents: i64,
    /// Expected container drop value per open in cents (shared odds helper).
    pub container_drop_ev_cents: Option<i64>,
    /// Container expected return `drop_ev / container_cost` in bps.
    pub container_rtp_bps: i64,
    /// Required trade-up input count for this SKU's rarity, when eligible.
    pub trade_up_required_inputs: Option<u64>,
    /// Expected trade-up output value per contract in cents, when eligible.
    pub trade_up_output_ev_cents: Option<i64>,
    /// Trade-up output share per single input relative to market reference.
    pub trade_up_parity_bps: i64,
    /// Deterministic single-slot sticker uplift in cents (zero for non-stickers).
    pub sticker_uplift_cents: i64,
    /// Sticker tier rate in bps (zero for non-stickers).
    pub sticker_tier_rate_bps: i64,
    /// Expected intrinsic value from `games/value.rs` (reference for stackables).
    pub intrinsic_expected_value_cents: i64,
    /// Armory pass price in cents.
    pub armory_pass_cost_cents: i64,
    /// Implied cents per Armory credit from pass economics.
    pub armory_credit_value_cents: i64,
    /// Armory redemption procurement cost in cents for this SKU, only when it
    /// is actually offered in the world's current Armory rotation.
    pub armory_redemption_cost_cents: Option<i64>,
    /// Armory credit cost for this SKU, only when currently offered.
    pub armory_offer_cost_credits: Option<u64>,
    /// Ledger live units.
    pub supply_live_units: u64,
    /// Ledger circulating float units (`live - house`).
    pub supply_float_units: u64,
    /// Ledger live concrete unique instances.
    pub supply_unique_units: u64,
    /// Ledger lazy baseline capacity plan units.
    pub supply_lazy_baseline_units: u64,
    /// Tracked supply-chain flow units minted for the SKU.
    pub flow_minted_units: u64,
    /// Tracked supply-chain flow units burned for the SKU.
    pub flow_burned_units: u64,
    /// Catalog rarity tier (`0` when unknown).
    pub rarity_tier: i64,
    /// Catalog wear code, when unique.
    pub wear: Option<String>,
    /// Final case-EV blend weight in bps.
    pub case_weight_bps: i64,
    /// Final production (trade-up/sticker/armory) blend weight in bps.
    pub trade_up_weight_bps: i64,
    /// Final supply/scarcity blend weight in bps.
    pub scarcity_weight_bps: i64,
    /// Final market FVM blend weight in bps (remainder of 10 000).
    pub market_weight_bps: i64,
    /// Structural supply/rarity/wear/baseline scarcity adjustment in bps.
    pub supply_scarcity_bps: i64,
    /// Sparse supply-chain flow pressure in bps (also fed to T40 dynamics).
    pub supply_pressure_bps: i64,
    /// T44 cyclic demand component in bps (zero unless enabled).
    #[serde(default)]
    pub demand_cycle_bps: i64,
    /// T44 active demand shock component in bps (zero unless enabled).
    #[serde(default)]
    pub demand_shock_bps: i64,
    /// Combined bounded demand adjustment in bps (zero unless enabled).
    #[serde(default)]
    pub demand_adjustment_bps: i64,
    /// Blended fundamental value/anchor in cents (bounded positive).
    pub fundamental_value_cents: i64,
}

/// Deterministic fundamental anchor and read model for one SKU.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundamentalAnchor {
    /// SKU id.
    pub sku: String,
    /// Bounded positive fundamental anchor in cents.
    pub anchor_cents: i64,
    /// Non-recursive market reference basis in cents.
    pub market_reference_cents: i64,
    /// Current market FVM in cents.
    pub market_fvm_cents: i64,
    /// Blended fundamental value in cents (before anchor bounds).
    pub fundamental_value_cents: i64,
    /// Container drop EV in cents when applicable.
    pub container_drop_ev_cents: Option<i64>,
    /// Trade-up output EV in cents when applicable.
    pub trade_up_output_ev_cents: Option<i64>,
    /// Single-slot sticker uplift in cents.
    pub sticker_uplift_cents: i64,
    /// Armory redemption procurement cost in cents when applicable.
    pub armory_redemption_cost_cents: Option<i64>,
    /// Structural supply scarcity adjustment in bps.
    pub supply_scarcity_bps: i64,
    /// Sparse supply-chain flow pressure in bps.
    pub supply_pressure_bps: i64,
    /// T44 cyclic demand component in bps.
    #[serde(default)]
    pub demand_cycle_bps: i64,
    /// T44 active demand shock component in bps.
    #[serde(default)]
    pub demand_shock_bps: i64,
    /// Combined bounded demand adjustment in bps.
    #[serde(default)]
    pub demand_adjustment_bps: i64,
    /// Anchor deviation from market FVM in bps (clamped to `[-10 000, 10 000]`).
    pub dev_from_market_bps: i64,
    /// Deterministic confidence in bps based on available components.
    pub confidence_bps: i64,
    /// Full captured inputs.
    pub inputs: FundamentalInputs,
}

pub(super) fn clamp_cfg_weight(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(10_000).clamp(0, 10_000)
}

pub(super) fn wear_scarcity_bps(wear: Option<&str>) -> i64 {
    match wear {
        Some("mw") => 50,
        Some("ft") => 100,
        Some("ww") => 150,
        Some("bs") => 250,
        Some("sv") => 300,
        _ => 0,
    }
}

/// Non-recursive market price basis for fundamental EV/parity calculations.
pub(super) fn market_basis_price_cents(world: &World, sku: &str) -> i64 {
    if let Some(state) = world.market.skus.get(sku)
        && state.reference_price_cents > 0
    {
        return state.reference_price_cents;
    }
    if let Some(seed) = world.market.seed(sku)
        && seed.seed_price_cents > 0
    {
        return seed.seed_price_cents;
    }
    world
        .catalog
        .sku(sku)
        .map(|meta| meta.seed_price_cents)
        .filter(|value| *value > 0)
        .unwrap_or(1)
}

pub(super) fn production_target_from_inputs(inputs: &FundamentalInputs) -> Option<i64> {
    let mut sum: i128 = 0;
    let mut count: i128 = 0;
    if let (Some(ev), Some(required)) = (
        inputs.trade_up_output_ev_cents,
        inputs.trade_up_required_inputs,
    ) {
        let required = i128::from(required.max(1));
        sum = sum.saturating_add((i128::from(ev.max(1)) / required).max(1));
        count += 1;
    }
    if inputs.sticker_uplift_cents > 0 {
        sum = sum.saturating_add(
            (i128::from(inputs.market_reference_cents.max(1))
                + i128::from(inputs.sticker_uplift_cents))
            .max(1),
        );
        count += 1;
    }
    if let Some(cost) = inputs.armory_redemption_cost_cents {
        sum = sum.saturating_add(i128::from(cost.max(1)));
        count += 1;
    }
    if count == 0 {
        return None;
    }
    let value = sum / count;
    i64::try_from(value.clamp(1, i128::from(i64::MAX)))
        .ok()
        .map(|value| value.max(1))
}

fn normalize_weights(inputs: &FundamentalInputs) -> (i64, i64, i64, i64) {
    let raw = [
        inputs.case_weight_bps.clamp(0, 10_000),
        inputs.trade_up_weight_bps.clamp(0, 10_000),
        inputs.scarcity_weight_bps.clamp(0, 10_000),
    ];
    let mut weights = raw;
    let total = raw[0].saturating_add(raw[1]).saturating_add(raw[2]);
    if total > 10_000 {
        for (weight, raw_weight) in weights.iter_mut().zip(raw) {
            *weight = crate::valuation::mul_div_sat(raw_weight, 10_000, total);
        }
        let used = weights[0]
            .saturating_add(weights[1])
            .saturating_add(weights[2]);
        let mut remainder = 10_000i64.saturating_sub(used).max(0);
        // Deterministic rounding remainder goes to the earliest non-zero
        // component in (case, trade_up, scarcity) order.
        while remainder > 0 {
            let before = remainder;
            for (index, weight) in weights.iter_mut().enumerate() {
                if remainder == 0 {
                    break;
                }
                if raw[index] > 0 {
                    *weight += 1;
                    remainder -= 1;
                }
            }
            if remainder == before {
                break;
            }
        }
    }
    let market_w = 10_000i64
        .saturating_sub(weights[0])
        .saturating_sub(weights[1])
        .saturating_sub(weights[2])
        .max(0);
    (weights[0], weights[1], weights[2], market_w)
}

pub(super) fn assert_weight_partition(inputs: &mut FundamentalInputs) {
    let (case_w, trade_w, scarcity_w, market_w) = normalize_weights(inputs);
    inputs.case_weight_bps = case_w;
    inputs.trade_up_weight_bps = trade_w;
    inputs.scarcity_weight_bps = scarcity_w;
    inputs.market_weight_bps = market_w;
}

pub(super) fn anchor_from_final_inputs(mut normalized: FundamentalInputs) -> FundamentalAnchor {
    assert_weight_partition(&mut normalized);
    let market_reference = normalized.market_reference_cents.max(1);
    let market_fvm = normalized.market_fvm_cents.max(1);
    let case_target = normalized
        .container_drop_ev_cents
        .map(|ev| ev.saturating_sub(normalized.key_cost_cents).max(1));
    let production_target = production_target_from_inputs(&normalized);
    let scarcity_adjust = normalized
        .supply_scarcity_bps
        .saturating_add(normalized.supply_pressure_bps)
        .saturating_add(normalized.demand_adjustment_bps)
        .clamp(-10_000, 10_000);
    let scarcity_target = crate::valuation::mul_div_sat(
        normalized.intrinsic_expected_value_cents.max(1),
        10_000i64.saturating_add(scarcity_adjust).max(1),
        10_000,
    )
    .max(1);

    let mut weighted: i128 = i128::from(market_fvm) * i128::from(normalized.market_weight_bps);
    if normalized.case_weight_bps > 0
        && let Some(target) = case_target
    {
        weighted =
            weighted.saturating_add(i128::from(target) * i128::from(normalized.case_weight_bps));
    }
    if normalized.trade_up_weight_bps > 0
        && let Some(target) = production_target
    {
        weighted = weighted
            .saturating_add(i128::from(target) * i128::from(normalized.trade_up_weight_bps));
    }
    if normalized.scarcity_weight_bps > 0 {
        weighted = weighted.saturating_add(
            i128::from(scarcity_target) * i128::from(normalized.scarcity_weight_bps),
        );
    }
    let blended = if weighted <= 0 {
        1
    } else {
        i64::try_from((weighted + 5_000) / 10_000)
            .unwrap_or(i64::MAX)
            .max(1)
    };
    let market_only = normalized.case_weight_bps == 0
        && normalized.trade_up_weight_bps == 0
        && normalized.scarcity_weight_bps == 0;
    let min_bound = (market_reference / 2).max(1);
    let max_bound = market_reference.saturating_mul(2).max(min_bound);
    let anchor = if market_only {
        market_fvm
    } else {
        blended.clamp(min_bound, max_bound)
    };
    let dev = if market_only {
        0
    } else {
        crate::valuation::mul_div_sat(anchor.saturating_sub(market_fvm), 10_000, market_fvm)
            .clamp(-10_000, 10_000)
    };

    let mut confidence = 2_000i64;
    if normalized.container_drop_ev_cents.is_some() {
        confidence = confidence.saturating_add(1_500);
    }
    if production_target.is_some() {
        confidence = confidence.saturating_add(1_500);
    }
    if normalized.sticker_uplift_cents > 0 {
        confidence = confidence.saturating_add(1_000);
    }
    if normalized.armory_redemption_cost_cents.is_some() {
        confidence = confidence.saturating_add(1_000);
    }
    if normalized.supply_live_units > 0 {
        confidence = confidence.saturating_add(1_000);
    }
    if normalized.flow_minted_units > 0 || normalized.flow_burned_units > 0 {
        confidence = confidence.saturating_add(500);
    }

    let mut final_inputs = normalized;
    final_inputs.fundamental_value_cents = anchor;
    FundamentalAnchor {
        sku: final_inputs.sku.clone(),
        anchor_cents: anchor,
        market_reference_cents: final_inputs.market_reference_cents.max(1),
        market_fvm_cents: final_inputs.market_fvm_cents.max(1),
        fundamental_value_cents: blended,
        container_drop_ev_cents: final_inputs.container_drop_ev_cents,
        trade_up_output_ev_cents: final_inputs.trade_up_output_ev_cents,
        sticker_uplift_cents: final_inputs.sticker_uplift_cents,
        armory_redemption_cost_cents: final_inputs.armory_redemption_cost_cents,
        supply_scarcity_bps: final_inputs.supply_scarcity_bps,
        supply_pressure_bps: final_inputs.supply_pressure_bps,
        demand_cycle_bps: final_inputs.demand_cycle_bps,
        demand_shock_bps: final_inputs.demand_shock_bps,
        demand_adjustment_bps: final_inputs.demand_adjustment_bps,
        dev_from_market_bps: dev,
        confidence_bps: confidence.clamp(0, 10_000),
        inputs: final_inputs,
    }
}

/// Builds the deterministic [`FundamentalInputs`] read model for `sku`.
#[must_use]
pub fn fundamental_inputs(world: &World, sku: &str) -> FundamentalInputs {
    let inputs = build_fundamental_inputs_at(world, sku, world.world_time_ms);
    anchor_from_final_inputs(inputs).inputs
}

/// Computes a fundamental anchor from explicit inputs without world access.
///
/// Weights are normalized to partition 10 000 bps; missing/invalid values fall
/// back to the market reference/FVM and stay finite, positive and bounded.
#[must_use]
pub fn compute_fundamental_anchor_from_inputs(inputs: &FundamentalInputs) -> FundamentalAnchor {
    anchor_from_final_inputs(inputs.clone())
}

/// Computes the deterministic, finite, positive and bounded fundamental anchor
/// for `sku` from its supply-chain EV, ledger supply/floats, sparse flow state
/// and current market reference/FVM.
#[must_use]
pub fn compute_fundamental_anchor(world: &World, sku: &str) -> FundamentalAnchor {
    let inputs = build_fundamental_inputs_at(world, sku, world.world_time_ms);
    anchor_from_final_inputs(inputs)
}

/// Computes the fundamental anchor when the caller already resolved the
/// current FVM (avoids a duplicate derived-market lookup).
#[must_use]
pub(crate) fn compute_fundamental_anchor_with_fvm(
    world: &World,
    sku: &str,
    market_fvm_cents: i64,
) -> FundamentalAnchor {
    let inputs = build_fundamental_inputs_at_with_fvm(
        world,
        sku,
        world.world_time_ms,
        Some(market_fvm_cents),
    );
    anchor_from_final_inputs(inputs)
}

pub(super) fn fnv1a_local(seed: u64, bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64 ^ seed;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}
