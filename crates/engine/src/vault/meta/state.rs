//! Constants and public types for live Vault meta popularity/demand.

use serde::{Deserialize, Serialize};

/// Neutral popularity/demand baseline in bps (1.0x).
pub const NEUTRAL_BPS: i64 = 10_000;
/// Minimum popularity value.
pub const MIN_POPULARITY_BPS: i64 = 2_000;
/// Maximum popularity value.
pub const MAX_POPULARITY_BPS: i64 = 30_000;

/// Clearance promo candidate derived from overstock or flood days-of-supply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearanceCandidate {
    /// SKU id.
    pub sku: String,
    /// Category id.
    pub category: String,
    /// `overstock` or `flood`.
    pub reason: String,
    /// Estimated days of supply.
    pub days_of_supply: u64,
    /// Current retail stock units.
    pub stock_units: u64,
    /// Soft cap in units.
    pub soft_cap_units: u64,
    /// Suggested discount in bps.
    pub suggested_discount_bps: u64,
}
