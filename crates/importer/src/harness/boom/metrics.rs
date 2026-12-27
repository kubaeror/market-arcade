//! Boom and promo-loop metric types plus pure averaging helpers.

use engine::world::World;
use serde::Serialize;

use crate::harness::HarnessInvariantMetrics;

pub(super) const T0: i64 = 7 * 86_400_000 * 1000;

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
    /// Shared engine invariant registry metrics for the final boom world.
    pub invariants: HarnessInvariantMetrics,
}

pub(super) fn avg_reference(world: &World, targets: &[String]) -> i64 {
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

pub(super) fn avg_fvm(world: &World, targets: &[String]) -> i64 {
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

pub(super) fn avg_demand(world: &World, targets: &[String]) -> i64 {
    if targets.is_empty() {
        return 0;
    }
    let sum: i64 = targets
        .iter()
        .map(|sku| world.vault_effective_sku_state(sku).demand_bps)
        .sum();
    sum / i64::try_from(targets.len()).unwrap_or(1)
}

pub(super) fn bps_change(before: i64, after: i64) -> i64 {
    if before <= 0 {
        0
    } else {
        engine::valuation::mul_div_sat(after.saturating_sub(before), 10_000, before)
    }
}

/// Measured promo purchase → lock → market/buyback round-trip metrics across
/// the active promo window and immediately after expiry/cooling starts.
#[derive(Debug, Clone, Serialize)]
pub struct PromoLoopMetrics {
    /// Chosen promo SKU.
    pub sku: String,
    /// Chosen promo id.
    pub promo_id: String,
    /// Promo discount in bps.
    pub discount_bps: u64,
    /// Promo sale price per unit/cost in cents.
    pub sale_cents: i64,
    /// Active-promo immediate Market proceeds after seller fee.
    pub active_market_proceeds_cents: i64,
    /// Immediate Market proceeds during post-promo cooling.
    pub expired_market_proceeds_cents: i64,
    /// Vault buyback preview payout in cents (0 when unavailable).
    pub buyback_proceeds_cents: i64,
    /// Best active-window net result (proceeds − promo cost) in cents.
    pub active_best_net_cents: i64,
    /// Best post-expiry cooling net result in cents.
    pub expired_best_net_cents: i64,
    /// Best net result over active/expired/buyback minus cost in cents.
    pub best_net_cents: i64,
    /// Promo-aware bot max buy cap during post-expiry cooling (cents).
    pub overhang_cap_cents: i64,
    /// Market maker best bid on the promo SKU while active (cents).
    pub active_bid_cents: i64,
    /// Market maker best ask on the promo SKU while active (cents).
    pub active_ask_cents: i64,
    /// Best bid/ask spread in bps while the promo is active.
    pub active_spread_bps: i64,
    /// Open bot buy orders priced above the promo-aware cap (active).
    pub bot_orders_above_promo: usize,
    /// Open bot wanted ads priced above the promo-aware cap (active).
    pub bot_wanted_above_promo: usize,
    /// Open bot quotes above the cooling cap after expiry.
    pub bot_quotes_above_cooling: usize,
    /// Whether the chosen promo was active after the purchase lock.
    pub promo_active_after_lock: bool,
    /// Whether the chosen promo was expired in the cooling probe.
    pub promo_expired_in_cooling_probe: bool,
    /// Shared engine invariant registry metrics for the final promo-loop world.
    pub invariants: HarnessInvariantMetrics,
}

#[cfg(test)]
mod tests {
    use super::bps_change;

    #[test]
    fn bps_change_handles_zero_negative_and_direction_cases() {
        assert_eq!(bps_change(0, 100), 0);
        assert_eq!(bps_change(-5, 100), 0);
        assert_eq!(bps_change(1_000, 1_000), 0);
        assert_eq!(bps_change(1_000, 1_250), 2_500);
        assert_eq!(bps_change(1_000, 750), -2_500);
    }
}
