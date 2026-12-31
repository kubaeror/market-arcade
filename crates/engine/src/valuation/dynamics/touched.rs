use domain::content::config::SimulationVolatilityConfig;

use crate::market::state::SkuMarketState;
use crate::valuation::scale_bps;

use super::pure::DerivedMarketState;

#[derive(Clone, Copy)]
pub(super) struct DerivedTierConstants {
    pub(super) base_total_amp: i64,
    pub(super) wave_bound_micro: i128,
}

/// Updates a touched SKU's dynamic anchor/reference and per-tick bounds.
pub(crate) fn update_touched_dynamics(
    state: &mut SkuMarketState,
    baseline: &DerivedMarketState,
    config: &SimulationVolatilityConfig,
    min_price_cents: i64,
    tick: u64,
) {
    let min_price = min_price_cents.max(1);
    state.reference_anchor_cents = baseline.reference_cents.max(min_price);
    let tick_bps = i64::try_from(config.tick_mean_reversion_bps)
        .unwrap_or(25)
        .clamp(0, 10_000);
    let current = state.reference_price_cents.max(min_price);
    let diff = state.reference_anchor_cents.saturating_sub(current);
    // Exact integer bps reversion with deterministic fractional-cent
    // distribution: when the per-tick bps move is below one cent (common for
    // low-priced items with 25 bps), carry the remainder into a tick-phased
    // extra cent instead of forcing a full cent every tick (which would
    // over-revert small prices by an order of magnitude) or truncating to zero
    // forever (which would freeze touched prices).
    let move_cents = if diff == 0 || tick_bps == 0 {
        0
    } else {
        let magnitude = u128::from(diff.unsigned_abs());
        let bps = u128::try_from(tick_bps).unwrap_or(10_000);
        let numerator = magnitude.saturating_mul(bps);
        let base = numerator / 10_000;
        let remainder = numerator % 10_000;
        let extra =
            remainder != 0 && (u128::from(tick).saturating_mul(remainder) % 10_000) < remainder;
        let total = base.saturating_add(u128::from(extra));
        let limit = u128::try_from(i64::MAX).unwrap_or(u128::MAX);
        let signed = i64::try_from(total.min(limit)).unwrap_or(i64::MAX);
        if diff > 0 { signed } else { -signed }
    };
    let max_move_bps = i64::try_from(config.max_tick_move_bps)
        .unwrap_or(500)
        .clamp(0, 5_000);
    let max_move = scale_bps(current, max_move_bps).max(1);
    let bounded_move = move_cents.clamp(-max_move, max_move);
    state.reference_price_cents = current
        .saturating_add(bounded_move)
        .clamp(baseline.collar_min_cents, baseline.collar_max_cents)
        .max(min_price);
    // Mark recency only when dynamics actually moved the reference; refreshing
    // every touched entry to the same tick collapses sparse-map eviction to
    // arbitrary SKU order and can drop a just-shocked reference state.
    if state.reference_price_cents != current {
        state.last_dynamics_tick = tick;
    }
}
