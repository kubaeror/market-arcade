//! Shared supply-chain and fundamental valuation contract (Task T42).
//!
//! [`FundamentalInputs`] captures the deterministic inputs used to value one
//! SKU from supply-chain economics and real ledger supply. It delegates every
//! expected-value/odds calculation to the existing single-source helpers:
//! `games/value.rs` (intrinsic expected unique value), container odds
//! (`items/containers/preview.rs`), trade-up eligibility/float/odds
//! (`items/tradeup/plan.rs`), sticker tier/slot uplift
//! (`items/stickers/valuation.rs`) and Armory pass/credit economics
//! (`progression/armory/*`). No EV or odds constants are duplicated here.
//!
//! [`compute_fundamental_anchor`] combines those inputs into a finite,
//! positive, deterministic anchor in cents, bounded to `[0.5x, 2x]` of the
//! non-recursive market reference basis. Inputs are derived on demand (never
//! persisted); only sparse per-SKU supply-chain flow counters
//! ([`FundamentalFlowState`]) are stored on [`crate::world::World`] and feed
//! the bounded dynamics pressure hook and scarcity adjustment.
//!
//! ## Anchor formula
//!
//! ```text
//! weights = {case_ev, trade_up, scarcity} from SimulationFundamentalsConfig,
//!           proportionally capped to sum <= 10 000 (market gets the remainder)
//! case_target       = max(1, container_drop_ev - key_cost)        (containers)
//! production_target = mean of available:
//!     trade_up_output_ev / required_inputs                    (trade-up skins)
//!     market_reference + single_slot_sticker_uplift           (stickers)
//!     armory_credit_cost * armory_credit_value                (armory offers)
//! scarcity_target   = intrinsic_expected_value *
//!                     (10 000 + clamp(scarcity_bps + pressure_bps)) / 10 000
//! fundamental_value = weighted_mean(market_fvm, case_target,
//!                                   production_target, scarcity_target)
//! anchor_cents      = clamp(fundamental_value, market_reference / 2,
//!                           market_reference * 2)
//! ```
//!
//! `supply_pressure_bps` comes from sparse flow counters (`burned - minted`
//! relative to live supply, bounded by `supply_pressure_weight_bps`) and is
//! zero when no supply-chain action has touched the SKU, so untouched worlds
//! keep T40's pure dynamics unchanged.
//!
//! When `simulation.fundamentals.enabled = false`, the contract is fully
//! gated off: [`FundamentalInputs`]/[`FundamentalAnchor`] are market-only
//! (`market_weight_bps = 10 000`, anchor/FVM = market FVM, all component and
//! supply fields neutral), sparse flow recording is skipped, fundamental
//! pressure is zero and agent fair-value/guard helpers return plain FVM, so
//! disabled behavior matches the pre-T42 market-only baseline and snapshots
//! stay free of sparse fundamental state.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::world::World;

/// Sparse per-SKU real supply-chain flow counters feeding fundamentals.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkuFundamentalFlow {
    /// Units minted by tracked supply-chain actions (containers, trade-ups,
    /// sticker/armory/game prize flows).
    #[serde(default)]
    pub minted_units: u64,
    /// Units burned by tracked supply-chain actions (container/key/input
    /// consumption, sticker craft consumption, game upgrade stakes).
    #[serde(default)]
    pub burned_units: u64,
    /// Number of tracked supply-chain flow events recorded for the SKU.
    #[serde(default)]
    pub demand_events: u64,
    /// Cumulative gross notional in cents accompanying the flow (cost basis or
    /// redemption economic value), bounded and informational.
    #[serde(default)]
    pub notional_cents: i64,
}

/// One active deterministic demand shock for a SKU (Task T44).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundamentalDemandShock {
    /// Signed demand shift in bps (clamped to configured sensitivity).
    #[serde(default)]
    pub delta_bps: i64,
    /// Game timestamp when the shock starts.
    #[serde(default)]
    pub started_at_ms: i64,
    /// Game timestamp when the shock expires.
    #[serde(default)]
    pub expires_at_ms: i64,
}

/// Sparse world-level map of supply-chain flow counters and T44 demand/hedge
/// state (omitted when empty).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundamentalFlowState {
    /// Per-SKU flow counters in deterministic SKU order.
    #[serde(default)]
    pub skus: BTreeMap<String, SkuFundamentalFlow>,
    /// Active/recent demand shocks keyed by SKU (bounded).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub demand_shocks: BTreeMap<String, FundamentalDemandShock>,
    /// Last executed hedge tick per actor for rebalance cadence (bounded).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hedge_ticks: BTreeMap<String, u64>,
    /// Cumulative demand shocks accepted (bounded paired with map caps).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub demand_shocks_recorded: u64,
    /// Cumulative supply shock notifications accepted.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub supply_shocks_recorded: u64,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

impl FundamentalFlowState {
    /// Whether no fundamental flow/demand/hedge state has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.skus.is_empty()
            && self.demand_shocks.is_empty()
            && self.hedge_ticks.is_empty()
            && self.demand_shocks_recorded == 0
            && self.supply_shocks_recorded == 0
    }
}

/// Hard cap on sparse persisted demand-shock entries.
pub const MAX_DEMAND_SHOCKS: usize = 256;
/// Hard cap on persisted hedge cadence actor entries.
pub const MAX_HEDGE_ACTORS: usize = 256;
/// Hard cap on observable fundamental series points.
pub const MAX_FUNDAMENTAL_SERIES_POINTS: usize = 120;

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

fn clamp_cfg_weight(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(10_000).clamp(0, 10_000)
}

fn wear_scarcity_bps(wear: Option<&str>) -> i64 {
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
fn market_basis_price_cents(world: &World, sku: &str) -> i64 {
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

fn production_target_from_inputs(inputs: &FundamentalInputs) -> Option<i64> {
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

fn assert_weight_partition(inputs: &mut FundamentalInputs) {
    let (case_w, trade_w, scarcity_w, market_w) = normalize_weights(inputs);
    inputs.case_weight_bps = case_w;
    inputs.trade_up_weight_bps = trade_w;
    inputs.scarcity_weight_bps = scarcity_w;
    inputs.market_weight_bps = market_w;
}

fn anchor_from_final_inputs(mut normalized: FundamentalInputs) -> FundamentalAnchor {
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

fn market_only_inputs(world: &World, sku: &str) -> FundamentalInputs {
    let market_reference = market_basis_price_cents(world, sku);
    let market_fvm = world.sku_fvm_cents(sku).max(1);
    FundamentalInputs {
        sku: sku.to_string(),
        market_reference_cents: market_reference,
        market_fvm_cents: market_fvm,
        market_weight_bps: 10_000,
        fundamental_value_cents: market_fvm,
        ..FundamentalInputs::default()
    }
}

#[allow(clippy::too_many_lines)]
fn build_fundamental_inputs_at(world: &World, sku: &str, demand_at_ms: i64) -> FundamentalInputs {
    build_fundamental_inputs_at_with_fvm(world, sku, demand_at_ms, None)
}

#[allow(clippy::too_many_lines)]
fn build_fundamental_inputs_at_with_fvm(
    world: &World,
    sku: &str,
    demand_at_ms: i64,
    precomputed_fvm: Option<i64>,
) -> FundamentalInputs {
    let cfg = &world.rules.simulation.fundamentals;
    if !cfg.enabled {
        return market_only_inputs(world, sku);
    }
    let meta = world.catalog.sku(sku);
    let base = meta.and_then(|meta| world.catalog.base(&meta.base_id));
    let market_reference = market_basis_price_cents(world, sku);
    let market_fvm = precomputed_fvm
        .unwrap_or_else(|| world.sku_fvm_cents(sku))
        .max(1);

    // Container/key economics.
    let container = world
        .catalog
        .container_by_sku(sku)
        .or_else(|| world.catalog.container_by_id(sku));
    let mut container_cost = 0i64;
    let mut key_cost = 0i64;
    let mut container_drop_ev = None;
    let mut container_rtp_bps = 0i64;
    if let Some(container) = container.as_ref() {
        key_cost = container
            .key_sku
            .as_deref()
            .map_or(0, |key| market_basis_price_cents(world, key));
        container_cost = market_reference.saturating_add(key_cost).max(1);
        let drop_ev =
            crate::items::containers::container_ev_per_open_with_price(world, container, |other| {
                market_basis_price_cents(world, other)
            });
        container_drop_ev = Some(drop_ev);
        container_rtp_bps = crate::valuation::mul_div_sat(drop_ev, 10_000, container_cost);
    }

    // Trade-up input/output parity using shared plan helpers.
    let mut trade_up_required = None;
    let mut trade_up_output_ev = None;
    let mut trade_up_parity_bps = 0i64;
    if let (Some(meta), Some(base)) = (meta, base)
        && !meta.stackable
        && base.item_type == "skin"
        && !matches!(meta.category.as_str(), "knives" | "gloves" | "agents")
        && !base.rarity.contains("contraband")
    {
        let stat_trak = meta.edition.as_deref() == Some("stattrak");
        if let Some((output_ev, required_inputs)) =
            crate::items::tradeup::expected_trade_up_output_value_with_price(
                world,
                &meta.rarity,
                meta.collection.as_deref(),
                stat_trak,
                &|other| market_basis_price_cents(world, other),
            )
        {
            trade_up_required = Some(required_inputs);
            trade_up_output_ev = Some(output_ev);
            let per_input = crate::valuation::mul_div_sat(
                output_ev,
                1,
                i64::try_from(required_inputs.max(1))
                    .unwrap_or(i64::MAX)
                    .max(1),
            )
            .max(1);
            trade_up_parity_bps =
                crate::valuation::mul_div_sat(per_input, 10_000, market_reference.max(1));
        }
    }
    // Sticker craft/apply valuation uplift.
    let is_sticker = meta.is_some_and(|meta| {
        meta.category == "stickers" || base.is_some_and(|base| base.item_type == "sticker")
    });
    let (sticker_uplift_cents, sticker_tier_rate_bps) = if is_sticker {
        (
            crate::items::stickers::sticker_single_slot_uplift_cents(world, sku, market_reference),
            crate::items::stickers::sticker_tier_rate_bps(world, sku),
        )
    } else {
        (0, 0)
    };

    // Intrinsic expected value (games/value single source of truth).
    let intrinsic_expected_value = if meta.is_some_and(|meta| meta.stackable) {
        market_reference
    } else {
        let cached = world
            .games_catalog
            .cached_expected_premiums_bps_exact(&world.rules.crafting, sku)
            .ok()
            .and_then(|(float_num, float_den, pattern_num, pattern_den)| {
                crate::games::value::expected_intrinsic_value_cents_from_premiums(
                    &world.rules.crafting,
                    market_reference,
                    (float_num, float_den),
                    (pattern_num, pattern_den),
                )
                .ok()
            });
        cached.filter(|value| *value > 0).unwrap_or_else(|| {
            crate::games::expected_intrinsic_sku_value_cents(
                &world.catalog,
                &world.rules.crafting,
                sku,
                market_reference,
            )
            .ok()
            .filter(|value| *value > 0)
            .unwrap_or(market_reference)
        })
    }
    .max(1);

    // Armory pass/redemption economics (shared credit cost + credit value).
    let armory_pass_cost_cents = world.rules.armory.pass_price_cents.max(1);
    let armory_credit_value_cents = crate::progression::armory::armory_credit_value_cents(world);
    let armory_offer_cost_credits =
        crate::progression::armory::armory_credit_cost_for_sku(world, sku);
    let armory_redemption_cost_cents = armory_offer_cost_credits.map(|credits| {
        i64::try_from(credits)
            .unwrap_or(i64::MAX)
            .saturating_mul(armory_credit_value_cents)
    });

    // Real ledger supply/floats and sparse flows.
    let supply = world.supply_ledger.sku_supply(sku);
    let live_units = supply.map_or(0, crate::inventory::SkuSupply::live_units);
    let float_units = live_units.saturating_sub(supply.map_or(0, |supply| supply.house_units));
    let flow = world.fundamentals.skus.get(sku);
    let supply_pressure_bps = world.fundamental_pressure_bps(sku);
    let demand_cycle_bps = world.demand_cycle_bps_at(sku, demand_at_ms);
    let demand_shock_bps = world.demand_shock_bps_at(sku, demand_at_ms);
    let demand_adjustment_bps = demand_cycle_bps
        .saturating_add(demand_shock_bps)
        .clamp(-10_000, 10_000);
    let scarcity_cap = clamp_cfg_weight(cfg.scarcity_weight_bps);
    let rarity_tier = meta
        .and_then(|meta| world.catalog.rarity_tier(&meta.rarity))
        .unwrap_or(0)
        .max(0);
    let rarity_bps = rarity_tier.saturating_mul(100).min(1_000);
    let wear = meta.and_then(|meta| meta.wear.clone());
    let wear_bps = wear_scarcity_bps(wear.as_deref());
    let lazy_house_issued_units = supply.map_or(0, |supply| supply.lazy_house_issued_units);
    let house_units = supply.map_or(0, |supply| supply.house_units);
    let unique_units = supply.map_or(0, |supply| supply.unique_units);
    // Lazy baseline issuance is unmaterialized future house capacity (potential
    // supply), so a deficit of live units vs the plan lowers scarcity rather
    // than acting as artificial scarcity. Live supply above plan is positive.
    let baseline_bps = if lazy_house_issued_units > 0 {
        let baseline = i64::try_from(lazy_house_issued_units)
            .unwrap_or(i64::MAX)
            .max(1);
        let live = i64::try_from(live_units).unwrap_or(i64::MAX);
        crate::valuation::mul_div_sat(live.saturating_sub(baseline), 10_000, baseline)
            .clamp(-scarcity_cap, scarcity_cap)
    } else {
        0
    };
    let house_share_bps = if live_units > 0 {
        let house = i64::try_from(house_units).unwrap_or(i64::MAX);
        let live = i64::try_from(live_units).unwrap_or(i64::MAX).max(1);
        crate::valuation::mul_div_sat(house, 10_000, live)
    } else {
        0
    };
    // House-held inventory is non-circulating; convert its share into a
    // bounded structural scarcity premium (10% of the house share, capped at
    // 1 000 bps and by the configured scarcity weight).
    let house_scarcity_bps = (house_share_bps / 10).clamp(0, scarcity_cap.min(1_000));
    let supply_scarcity_bps = rarity_bps
        .saturating_add(wear_bps)
        .saturating_add(baseline_bps)
        .saturating_add(house_scarcity_bps)
        .clamp(-scarcity_cap, scarcity_cap);

    let mut inputs = FundamentalInputs {
        sku: sku.to_string(),
        market_reference_cents: market_reference,
        market_fvm_cents: market_fvm,
        container_cost_cents: container_cost,
        key_cost_cents: key_cost,
        container_drop_ev_cents: container_drop_ev,
        container_rtp_bps,
        trade_up_required_inputs: trade_up_required,
        trade_up_output_ev_cents: trade_up_output_ev,
        trade_up_parity_bps,
        sticker_uplift_cents,
        sticker_tier_rate_bps,
        intrinsic_expected_value_cents: intrinsic_expected_value,
        armory_pass_cost_cents,
        armory_credit_value_cents,
        armory_redemption_cost_cents,
        armory_offer_cost_credits,
        supply_live_units: live_units,
        supply_float_units: float_units,
        supply_unique_units: unique_units,
        supply_lazy_baseline_units: lazy_house_issued_units,
        flow_minted_units: flow.map_or(0, |flow| flow.minted_units),
        flow_burned_units: flow.map_or(0, |flow| flow.burned_units),
        rarity_tier,
        wear,
        case_weight_bps: 0,
        trade_up_weight_bps: 0,
        scarcity_weight_bps: 0,
        market_weight_bps: 10_000,
        supply_scarcity_bps,
        supply_pressure_bps,
        demand_cycle_bps,
        demand_shock_bps,
        demand_adjustment_bps,
        fundamental_value_cents: 0,
    };
    let production_target = production_target_from_inputs(&inputs);
    inputs.case_weight_bps = if inputs.container_drop_ev_cents.is_some() {
        clamp_cfg_weight(cfg.case_ev_weight_bps)
    } else {
        0
    };
    inputs.trade_up_weight_bps = if production_target.is_some() {
        clamp_cfg_weight(cfg.trade_up_weight_bps)
    } else {
        0
    };
    inputs.scarcity_weight_bps = if scarcity_cap > 0 {
        clamp_cfg_weight(cfg.scarcity_weight_bps)
    } else {
        0
    };
    // Single weight-finalization path (proportional normalization + market
    // remainder); anchor computation is shared by inputs/anchor reads.
    assert_weight_partition(&mut inputs);
    inputs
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

impl World {
    /// Fundamental anchor read model for `sku` (see [`compute_fundamental_anchor`]).
    #[must_use]
    pub fn fundamental_anchor(&self, sku: &str) -> FundamentalAnchor {
        compute_fundamental_anchor(self, sku)
    }

    /// Fundamental inputs read model for `sku`.
    #[must_use]
    pub fn fundamental_inputs(&self, sku: &str) -> FundamentalInputs {
        fundamental_inputs(self, sku)
    }

    /// Sparse supply-chain flow counters for `sku`, when recorded.
    #[must_use]
    pub fn fundamental_flow(&self, sku: &str) -> Option<&SkuFundamentalFlow> {
        self.fundamentals.skus.get(sku)
    }

    /// Bounded fundamental pressure in bps from sparse supply-chain flow
    /// counters (`burned - minted` relative to live supply). Zero when the
    /// fundamentals contract is disabled or no action has touched the SKU.
    #[must_use]
    pub fn fundamental_pressure_bps(&self, sku: &str) -> i64 {
        let cfg = &self.rules.simulation.fundamentals;
        if !cfg.enabled {
            return 0;
        }
        let Some(flow) = self.fundamentals.skus.get(sku) else {
            return 0;
        };
        let cap = clamp_cfg_weight(cfg.supply_pressure_weight_bps);
        if cap <= 0 {
            return 0;
        }
        let live = self
            .supply_ledger
            .sku_supply(sku)
            .map_or(0u64, crate::inventory::SkuSupply::live_units);
        let net = i128::from(flow.burned_units) - i128::from(flow.minted_units);
        if net == 0 {
            return 0;
        }
        let denom = i128::from(live).saturating_add(net.abs()).max(1);
        let ratio_bps = net.saturating_mul(10_000) / denom;
        let clamped = ratio_bps.clamp(-i128::from(cap), i128::from(cap));
        i64::try_from(clamped).unwrap_or(0)
    }

    /// Deterministic T44 demand cycle in bps at `at_ms` (zero unless
    /// `simulation.fundamentals.enabled && demand_cycles_enabled`).
    #[must_use]
    pub fn demand_cycle_bps_at(&self, sku: &str, at_ms: i64) -> i64 {
        let cfg = &self.rules.simulation.fundamentals;
        if !cfg.enabled || !cfg.demand_cycles_enabled || sku.trim().is_empty() {
            return 0;
        }
        let amplitude = clamp_cfg_weight(cfg.demand_amplitude_bps);
        if amplitude == 0 {
            return 0;
        }
        let cycle_ticks = cfg.demand_cycle_ticks.max(1);
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(at_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        let offset = fnv1a_local(self.seed, sku.as_bytes()) % cycle_ticks;
        let position = tick.wrapping_add(offset) % cycle_ticks;
        let wave = demand_triangle_wave_bps(position, cycle_ticks);
        crate::valuation::mul_div_sat(wave, amplitude, 10_000)
    }

    /// Deterministic T44 demand cycle in bps at the current world time.
    #[must_use]
    pub fn demand_cycle_bps(&self, sku: &str) -> i64 {
        self.demand_cycle_bps_at(sku, self.world_time_ms)
    }

    /// Active T44 demand shock in bps for `sku` at `at_ms` (zero unless
    /// `simulation.fundamentals.enabled && demand_cycles_enabled`).
    #[must_use]
    pub fn demand_shock_bps_at(&self, sku: &str, at_ms: i64) -> i64 {
        let cfg = &self.rules.simulation.fundamentals;
        if !cfg.enabled || !cfg.demand_cycles_enabled {
            return 0;
        }
        let Some(shock) = self.fundamentals.demand_shocks.get(sku) else {
            return 0;
        };
        if at_ms < shock.started_at_ms || at_ms >= shock.expires_at_ms {
            return 0;
        }
        let cap = clamp_cfg_weight(cfg.demand_sensitivity_bps);
        shock.delta_bps.clamp(-cap, cap)
    }

    /// Active T44 demand shock in bps at the current world time.
    #[must_use]
    pub fn demand_shock_bps(&self, sku: &str) -> i64 {
        self.demand_shock_bps_at(sku, self.world_time_ms)
    }

    /// Combined T44 demand cycle + shock adjustment in bps at `at_ms`.
    #[must_use]
    pub fn demand_adjustment_bps_at(&self, sku: &str, at_ms: i64) -> i64 {
        self.demand_cycle_bps_at(sku, at_ms)
            .saturating_add(self.demand_shock_bps_at(sku, at_ms))
            .clamp(-10_000, 10_000)
    }

    /// Combined T44 demand adjustment in bps at the current world time.
    #[must_use]
    pub fn demand_adjustment_bps(&self, sku: &str) -> i64 {
        self.demand_adjustment_bps_at(sku, self.world_time_ms)
    }

    /// Records a bounded deterministic demand shock for `sku` lasting
    /// `duration_ticks` game ticks from `now_ms`. Shocks accumulate per SKU by
    /// replacing the active shock with the latest bounded value. Returns
    /// `false` when disabled or invalid.
    #[must_use]
    pub fn record_fundamental_demand_shock(
        &mut self,
        sku: &str,
        delta_bps: i64,
        duration_ticks: u64,
        now_ms: i64,
    ) -> bool {
        let cfg = self.rules.simulation.fundamentals.clone();
        if !cfg.enabled
            || !cfg.demand_cycles_enabled
            || sku.trim().is_empty()
            || duration_ticks == 0
        {
            return false;
        }
        if self.catalog.sku(sku).is_none() {
            return false;
        }
        let cap = clamp_cfg_weight(cfg.demand_sensitivity_bps);
        if cap <= 0 {
            return false;
        }
        let delta = delta_bps.clamp(-cap, cap);
        if delta == 0 {
            return false;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let duration_ms = i64::try_from(duration_ticks)
            .unwrap_or(i64::MAX / tick_ms.max(1))
            .saturating_mul(tick_ms);
        let expires_at_ms = now_ms.saturating_add(duration_ms.max(1));
        // Drop expired entries first, then deterministically evict the oldest
        // (earliest expiry, lexical SKU) entry when at the hard cap.
        let now = now_ms;
        self.fundamentals
            .demand_shocks
            .retain(|_, shock| shock.expires_at_ms > now);
        if !self.fundamentals.demand_shocks.contains_key(sku)
            && self.fundamentals.demand_shocks.len() >= MAX_DEMAND_SHOCKS
            && let Some(victim) = self
                .fundamentals
                .demand_shocks
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    left.expires_at_ms
                        .cmp(&right.expires_at_ms)
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone())
        {
            self.fundamentals.demand_shocks.remove(&victim);
        }
        self.fundamentals.demand_shocks.insert(
            sku.to_string(),
            FundamentalDemandShock {
                delta_bps: delta,
                started_at_ms: now_ms,
                expires_at_ms,
            },
        );
        self.fundamentals.demand_shocks_recorded =
            self.fundamentals.demand_shocks_recorded.saturating_add(1);
        true
    }

    /// Records a tracked supply shock (minted/burned units and notional) into
    /// the sparse fundamental state. Returns `false` when fundamentals are
    /// disabled or the shock is empty.
    #[must_use]
    pub fn record_fundamental_supply_shock(
        &mut self,
        sku: &str,
        minted_units: u64,
        burned_units: u64,
        notional_cents: i64,
    ) -> bool {
        if !self.rules.simulation.fundamentals.enabled
            || sku.trim().is_empty()
            || (minted_units == 0 && burned_units == 0 && notional_cents <= 0)
            || self.catalog.sku(sku).is_none()
        {
            return false;
        }
        self.record_fundamental_flow(sku, minted_units, burned_units, notional_cents);
        self.fundamentals.supply_shocks_recorded =
            self.fundamentals.supply_shocks_recorded.saturating_add(1);
        true
    }

    /// Current aggregate fundamental counters for T50/T58 observability.
    #[must_use]
    pub fn fundamental_metrics(&self) -> FundamentalMetrics {
        let mut metrics = FundamentalMetrics {
            tracked_flow_skus: self.fundamentals.skus.len(),
            demand_shocks_recorded: self.fundamentals.demand_shocks_recorded,
            supply_shocks_recorded: self.fundamentals.supply_shocks_recorded,
            demand_cycles_enabled: self.rules.simulation.fundamentals.enabled
                && self.rules.simulation.fundamentals.demand_cycles_enabled,
            ..FundamentalMetrics::default()
        };
        for flow in self.fundamentals.skus.values() {
            metrics.total_flow_minted_units = metrics
                .total_flow_minted_units
                .saturating_add(flow.minted_units);
            metrics.total_flow_burned_units = metrics
                .total_flow_burned_units
                .saturating_add(flow.burned_units);
            metrics.total_demand_events = metrics
                .total_demand_events
                .saturating_add(flow.demand_events);
        }
        metrics.active_demand_shocks = self
            .fundamentals
            .demand_shocks
            .values()
            .filter(|shock| {
                shock.started_at_ms <= self.world_time_ms
                    && self.world_time_ms < shock.expires_at_ms
            })
            .count();
        metrics
    }

    /// Bounded deterministic fundamental series for `sku` ending at the
    /// current world time (at most [`MAX_FUNDAMENTAL_SERIES_POINTS`] points).
    #[must_use]
    pub fn fundamental_series(&self, sku: &str, count: usize) -> Vec<FundamentalSeriesPoint> {
        let count = count.clamp(1, MAX_FUNDAMENTAL_SERIES_POINTS);
        let tick_ms = self.rules.tick_ms.max(1);
        let cycle_ticks = i64::try_from(self.rules.simulation.fundamentals.demand_cycle_ticks)
            .unwrap_or(1)
            .max(1);
        let step_ms = tick_ms
            .saturating_mul(cycle_ticks)
            .checked_div(12)
            .unwrap_or(tick_ms)
            .max(tick_ms);
        let tail = i64::try_from(count.saturating_sub(1))
            .unwrap_or(i64::MAX)
            .saturating_mul(step_ms);
        let start_ms = self.world_time_ms.saturating_sub(tail);
        let mut points = Vec::with_capacity(count);
        for index in 0..count {
            let at_ms = start_ms.saturating_add(
                i64::try_from(index)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(step_ms),
            );
            let anchor = anchor_from_final_inputs(build_fundamental_inputs_at(self, sku, at_ms));
            points.push(FundamentalSeriesPoint {
                at_ms,
                anchor_cents: anchor.anchor_cents,
                demand_cycle_bps: anchor.demand_cycle_bps,
                demand_shock_bps: anchor.demand_shock_bps,
                demand_adjustment_bps: anchor.demand_adjustment_bps,
            });
        }
        points
    }

    /// Hydrates/clamps persisted T44 fundamental state on snapshot load.
    /// Demand-shock and hedge-cadence maps are bounded deterministically;
    /// disabled configs preserve existing state (only clamped) instead of
    /// discarding history.
    pub(crate) fn hydrate_fundamentals(&mut self) {
        let state = &mut *self.fundamentals;
        for shock in state.demand_shocks.values_mut() {
            shock.delta_bps = shock.delta_bps.clamp(-10_000, 10_000);
            if shock.expires_at_ms < shock.started_at_ms {
                shock.expires_at_ms = shock.started_at_ms;
            }
        }
        while state.demand_shocks.len() > MAX_DEMAND_SHOCKS {
            let victim = state
                .demand_shocks
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    left.expires_at_ms
                        .cmp(&right.expires_at_ms)
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                break;
            };
            state.demand_shocks.remove(&victim);
        }
        while state.hedge_ticks.len() > MAX_HEDGE_ACTORS {
            let victim = state
                .hedge_ticks
                .iter()
                .min_by(|(left_id, left_tick), (right_id, right_tick)| {
                    left_tick
                        .cmp(right_tick)
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                break;
            };
            state.hedge_ticks.remove(&victim);
        }
    }

    /// Records a tracked supply-chain flow for `sku` into the sparse
    /// fundamental state. Zero/empty updates are ignored.
    pub(crate) fn record_fundamental_flow(
        &mut self,
        sku: &str,
        minted_units: u64,
        burned_units: u64,
        notional_cents: i64,
    ) {
        if !self.rules.simulation.fundamentals.enabled {
            return;
        }
        if sku.trim().is_empty() || (minted_units == 0 && burned_units == 0 && notional_cents == 0)
        {
            return;
        }
        let entry = self.fundamentals.skus.entry(sku.to_string()).or_default();
        entry.minted_units = entry.minted_units.saturating_add(minted_units);
        entry.burned_units = entry.burned_units.saturating_add(burned_units);
        entry.demand_events = entry.demand_events.saturating_add(1);
        entry.notional_cents = entry.notional_cents.saturating_add(notional_cents.max(0));
    }
}

fn fnv1a_local(seed: u64, bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64 ^ seed;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Deterministic integer triangle wave in `[-10 000, 10 000]`: starts at 0,
/// peaks at +10 000 at 1/4 cycle, crosses 0 at 1/2, troughs at 3/4 and returns
/// to 0 at the cycle end.
fn demand_triangle_wave_bps(position: u64, cycle: u64) -> i64 {
    let period = cycle.max(4);
    let pos = position % period;
    let quarter = period / 4;
    let half = period / 2;
    let three_quarter = (period * 3) / 4;
    let segment_span = quarter.max(1);
    let value = if pos < quarter {
        i64::try_from(pos.saturating_mul(10_000) / segment_span).unwrap_or(0)
    } else if pos < half {
        let frac = pos - quarter;
        let offset = i64::try_from(frac.saturating_mul(10_000) / segment_span).unwrap_or(10_000);
        10_000_i64.saturating_sub(offset)
    } else if pos < three_quarter {
        let frac = pos - half;
        -i64::try_from(frac.saturating_mul(10_000) / segment_span).unwrap_or(10_000)
    } else {
        let frac = pos - three_quarter;
        let span = period.saturating_sub(three_quarter).max(1);
        let offset = i64::try_from(frac.saturating_mul(10_000) / span).unwrap_or(10_000);
        -10_000_i64.saturating_add(offset)
    };
    value.clamp(-10_000, 10_000)
}
