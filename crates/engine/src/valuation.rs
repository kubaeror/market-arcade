//! Deterministic reference price (simulated Steam Price) and Fair Value Mark
//! (FVM) math using integer cents, bps and half-up rounding only.
//!
//! Every public Global Tape print moves the reference toward the print price
//! by a venue-weighted, size-scaled amount with a per-print cap; every print
//! has a non-zero effect unless already clamped at the minimum price. Daily
//! repricing drifts the anchor deterministically and reverts it toward the
//! catalog seed; ticks revert the reference toward the anchor. FVM blends the
//! reference with robust market quotes (own quotes excluded on query) and an
//! optional Vault quote hook, bounded per tick and by the attribute premium
//! cap.

use domain::content::config::ValuationConfig;
use domain::enums::Venue;
use domain::money::mul_div_half_up;
use domain::rng::splitmix64;

use crate::market::order_state::OrderSide;
use crate::market::state::SkuMarketState;

/// Parameters for one per-print reference update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrintImpact {
    /// Public venue of the print.
    pub venue: Venue,
    /// Aggressor side (used when the print price equals the reference).
    pub side: OrderSide,
    /// Unit trade price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
}

/// Result of a quote-derived FVM target computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FvmTarget {
    /// Blended target FVM in cents before bounded movement.
    pub target_cents: i64,
    /// Confidence score in bps.
    pub confidence_bps: i64,
    /// Effective market weight in bps.
    pub market_weight_bps: i64,
}

/// Integer `a * b / c` with half-up rounding, saturating on overflow.
#[must_use]
#[inline]
pub fn mul_div_sat(a: i64, b: i64, c: i64) -> i64 {
    if c <= 0 {
        return 0;
    }
    mul_div_half_up(a, b, c).unwrap_or_else(|| {
        let value = i128::from(a) * i128::from(b) / i128::from(c);
        i64::try_from(value).unwrap_or(if value.is_negative() {
            i64::MIN
        } else {
            i64::MAX
        })
    })
}

/// Applies `bps / 10 000` to a value with half-up rounding.
#[must_use]
pub fn scale_bps(value: i64, bps: i64) -> i64 {
    mul_div_sat(value, bps, 10_000)
}

fn hash_fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Deterministic signed daily anchor drift in bps for `(world_seed, sku, day)`.
#[must_use]
pub fn daily_drift_bps(world_seed: u64, sku: &str, day: u64, max_bps: i64) -> i64 {
    if max_bps <= 0 {
        return 0;
    }
    let span = u64::try_from(max_bps.saturating_mul(2).saturating_add(1)).unwrap_or(201);
    let mixed = splitmix64(
        world_seed
            ^ hash_fnv1a(sku.as_bytes())
            ^ splitmix64(day.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    );
    let raw = i64::try_from(mixed % span).unwrap_or(0);
    raw - max_bps
}

/// Applies a single public tape print to the SKU reference price.
///
/// Returns the new reference price. The move is toward the trade price (or in
/// the aggressor direction when equal), scaled by venue weight and notional
/// relative to the liquidity proxy, capped per print, and at least
/// `min_impact_cents` whenever possible.
pub fn apply_tape_print(
    state: &mut SkuMarketState,
    liquidity_tier: &str,
    impact: &PrintImpact,
    config: &ValuationConfig,
) -> i64 {
    let reference = state
        .reference_price_cents
        .max(config.reference.min_price_cents);
    let weights = &config.tape_impact;
    let venue_weight = weights
        .venue_weights_bps
        .get(impact.venue.as_str())
        .copied()
        .unwrap_or(0);
    if venue_weight <= 0 || reference <= 0 {
        return reference;
    }
    let reference_units = if impact.venue == Venue::VaultBuyback {
        &weights.vault_buyback_size_reference_units
    } else {
        &weights.size_reference_units
    };
    let units = reference_units
        .get(liquidity_tier)
        .copied()
        .unwrap_or(80)
        .max(1);
    let liquidity_proxy = mul_div_sat(reference, units, 1).max(1);
    let gross = impact.gross_cents.max(1);
    let ratio_bps =
        mul_div_sat(gross, 10_000, liquidity_proxy).clamp(1, weights.max_size_ratio_bps.max(1));
    let fraction_bps = mul_div_sat(
        mul_div_sat(weights.base_impact_bps, venue_weight, 10_000),
        ratio_bps,
        10_000,
    );
    let direction = if impact.unit_price_cents > reference {
        1
    } else if impact.unit_price_cents < reference {
        -1
    } else if impact.side == OrderSide::Buy {
        1
    } else {
        -1
    };
    let distance = (impact.unit_price_cents - reference).abs();
    let mut move_cents = mul_div_sat(distance, fraction_bps, 10_000);
    if move_cents < weights.min_impact_cents {
        move_cents = weights.min_impact_cents;
    }
    if distance > 0 {
        move_cents = move_cents.min(distance);
    }
    let cap = scale_bps(reference, weights.max_print_impact_bps).max(weights.min_impact_cents);
    move_cents = move_cents.min(cap);
    let min_price = config.reference.min_price_cents.max(1);
    let moved = if direction > 0 {
        reference.saturating_add(move_cents)
    } else {
        reference.saturating_sub(move_cents)
    };
    let new_reference = moved.max(min_price);
    state.reference_price_cents = new_reference;
    new_reference
}

/// Pulls the reference price toward its anchor by the configured tick bps.
pub fn revert_reference_tick(state: &mut SkuMarketState, config: &ValuationConfig) {
    let min_price = config.reference.min_price_cents.max(1);
    let diff = state.reference_anchor_cents - state.reference_price_cents;
    if diff == 0 {
        state.reference_price_cents = state.reference_price_cents.max(min_price);
        return;
    }
    let move_cents = scale_bps(diff, config.reference.tick_mean_reversion_bps);
    state.reference_price_cents = state
        .reference_price_cents
        .saturating_add(move_cents)
        .max(min_price);
}

/// Runs deterministic daily repricing: anchor mean reversion toward the seed
/// plus a bounded deterministic drift. Returns the applied drift bps.
pub fn reprice_daily(
    state: &mut SkuMarketState,
    world_seed: u64,
    sku: &str,
    day: u64,
    config: &ValuationConfig,
) -> i64 {
    let min_price = config.reference.min_price_cents.max(1);
    if state.last_reference_day == day {
        return 0;
    }
    let first_observation = state.last_reference_day == 0;
    state.last_reference_day = day;
    if first_observation {
        return 0;
    }
    let seed = state.seed_price_cents.max(min_price);
    let mean_reversion = scale_bps(
        state.reference_anchor_cents - seed,
        config.reference.daily_mean_reversion_bps,
    );
    let mut anchor = state.reference_anchor_cents.saturating_sub(mean_reversion);
    let drift_bps = daily_drift_bps(world_seed, sku, day, config.reference.daily_drift_max_bps);
    anchor = anchor
        .saturating_add(scale_bps(anchor, drift_bps))
        .max(min_price);
    state.reference_anchor_cents = anchor;
    drift_bps
}

/// Applies an event reference shock in bps (clamped to `shock_max_bps`).
/// Moves both reference and anchor so the shock persists.
pub fn apply_shock(state: &mut SkuMarketState, delta_bps: i64, config: &ValuationConfig) -> i64 {
    let max_bps = config.reference.shock_max_bps.max(1);
    let clamped_bps = delta_bps.clamp(-max_bps, max_bps);
    let min_price = config.reference.min_price_cents.max(1);
    let min_step = |value: i64, delta: i64| {
        if clamped_bps != 0 && delta == 0 && value > min_price {
            if clamped_bps < 0 { -1 } else { 1 }
        } else {
            delta
        }
    };
    let reference_delta = min_step(
        state.reference_price_cents,
        scale_bps(state.reference_price_cents, clamped_bps),
    );
    state.reference_price_cents = state
        .reference_price_cents
        .saturating_add(reference_delta)
        .max(min_price);
    let anchor_delta = min_step(
        state.reference_anchor_cents,
        scale_bps(state.reference_anchor_cents, clamped_bps),
    );
    state.reference_anchor_cents = state
        .reference_anchor_cents
        .saturating_add(anchor_delta)
        .max(min_price);
    state.reference_price_cents
}

pub mod dynamics;
pub mod fundamental;
pub use crate::valuation_fvm::*;
pub use dynamics::{DerivedMarketInputs, DerivedMarketState, derived_market_state};
pub use fundamental::{
    FundamentalAnchor, FundamentalDemandShock, FundamentalFlowState, FundamentalInputs,
    FundamentalMetrics, FundamentalSeriesPoint, MAX_DEMAND_SHOCKS, MAX_FUNDAMENTAL_SERIES_POINTS,
    MAX_HEDGE_ACTORS, SkuFundamentalFlow, compute_fundamental_anchor,
    compute_fundamental_anchor_from_inputs, fundamental_inputs,
};
