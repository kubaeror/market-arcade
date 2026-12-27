//! Dynamic intake capacity: per-SKU `S*` smoothing, soft/hard caps, intake
//! states with hysteresis/cooldown, category caps, tiered buyback step-downs,
//! rolling per-profile quotas and Mina's `Intake Priority` hook.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::vault::state::IntakeState;

/// One game day in milliseconds.
pub const DAY_MS: i64 = 86_400_000;
/// Sentinel days-of-supply when there were no recent sales.
pub const NO_SALES_DAYS_OF_SUPPLY: u64 = 9_999;
/// Maximum quota samples kept per profile.
pub const MAX_QUOTA_SAMPLES: usize = 500;

/// Category cap usage snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryCapStatus {
    /// Category id.
    pub category: String,
    /// Stock units in category.
    pub units: u64,
    /// Configured unit cap.
    pub max_units: u64,
    /// FVM value of stock held in the category.
    pub fvm_cents: i64,
    /// Configured FVM cap.
    pub max_fvm_cents: i64,
    /// Category FVM as share of house capital in bps.
    pub capital_share_bps: i64,
    /// Configured share cap in bps.
    pub max_share_house_bps: i64,
    /// True when any configured cap is reached.
    pub at_cap: bool,
    /// True when any cap is within 5% of its limit.
    pub near_cap: bool,
    /// Aggregated category intake state.
    pub state: IntakeState,
}

/// Per-profile intake quota summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaSummary {
    /// Total units used in the rolling window.
    pub used_units: u64,
    /// Total buyback value used in the window (cents).
    pub used_value_cents: i64,
    /// Per-SKU units used in the window.
    pub used_sku_units: BTreeMap<String, u64>,
    /// Total units allowed in the window.
    pub limit_units: u64,
    /// Total value allowed in the window (cents).
    pub limit_value_cents: i64,
    /// Per-SKU units allowed in the window.
    pub per_sku_limit_units: u64,
    /// Mina Park Intake Priority bonus in bps.
    pub mina_bonus_bps: i64,
    /// Rolling window length in game milliseconds.
    pub window_ms: i64,
    /// Game time when the oldest usage leaves the window (if any).
    pub reset_at_ms: Option<i64>,
}

/// One intake state transition emitted by the tick refresher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntakeTransition {
    /// SKU that changed.
    pub sku: String,
    /// Previous state.
    pub from: IntakeState,
    /// New state.
    pub to: IntakeState,
}

/// Buyback availability snapshot for a SKU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackAvailability {
    /// SKU checked.
    pub sku: String,
    /// Current SKU intake state.
    pub intake_state: IntakeState,
    /// Current category state.
    pub category_state: IntakeState,
    /// Remaining quota units for the profile.
    pub quota_units_remaining: u64,
    /// Remaining per-SKU quota units.
    pub quota_sku_units_remaining: u64,
    /// House reserve in cents.
    pub reserve_cents: i64,
    /// Whether buyback is currently accepted.
    pub available: bool,
    /// Reason code when unavailable.
    pub reason: Option<String>,
}

pub(crate) mod caps;
mod quota;
mod states;
