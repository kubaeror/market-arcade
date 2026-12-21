//! Typed config sections for Task 10 special systems: Credit/Lombard and
//! Predictions. Every field has a serde default matching the committed
//! `data/content/config.json`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `credit` section (design §22.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditConfig {
    /// Maximum origination LTV in bps (5000 = 50%).
    #[serde(default = "default_max_ltv")]
    pub max_ltv_bps: u64,
    /// Margin-call threshold LTV in bps (6500 = 65%).
    #[serde(default = "default_margin_ltv")]
    pub margin_call_ltv_bps: u64,
    /// Immediate liquidation threshold LTV in bps (8000 = 80%).
    #[serde(default = "default_liquidation_ltv")]
    pub liquidation_ltv_bps: u64,
    /// Grace period after a margin call in game ms (6 h).
    #[serde(default = "default_grace")]
    pub grace_period_ms: u64,
    /// Origination fee in bps (100 = 1%).
    #[serde(default = "default_origination_fee")]
    pub origination_fee_bps: u64,
    /// Daily simple interest rate in bps per difficulty key.
    #[serde(default = "default_daily_interest")]
    pub daily_interest_bps: BTreeMap<String, u64>,
    /// Interest accrual interval anchor in game ms (1 day).
    #[serde(default = "default_accrual_interval")]
    pub interest_accrual_interval_ms: u64,
    /// Collateral haircut in bps per catalog category.
    #[serde(default = "default_haircuts")]
    pub haircut_bps: BTreeMap<String, u64>,
    /// Liquidation sale discount vs FVM in bps (1500 = 15%).
    #[serde(default = "default_liquidation_discount")]
    pub liquidation_discount_bps: u64,
    /// Global House credit budget in cents.
    #[serde(default = "default_house_budget")]
    pub house_credit_budget_cents: i64,
    /// Utilization threshold in bps above which LTV/rate tighten.
    #[serde(default = "default_utilization_threshold")]
    pub utilization_tighten_threshold_bps: u64,
}

fn default_max_ltv() -> u64 {
    5_000
}
fn default_margin_ltv() -> u64 {
    6_500
}
fn default_liquidation_ltv() -> u64 {
    8_000
}
fn default_grace() -> u64 {
    21_600_000
}
fn default_origination_fee() -> u64 {
    100
}
fn default_daily_interest() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("casual".to_string(), 50),
        ("standard".to_string(), 80),
        ("hardcore".to_string(), 120),
    ])
}
fn default_accrual_interval() -> u64 {
    86_400_000
}
fn default_haircuts() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("cases_capsules".to_string(), 1_500),
        ("collectibles".to_string(), 2_500),
        ("gloves".to_string(), 3_000),
        ("heavy".to_string(), 1_500),
        ("keys".to_string(), 800),
        ("knives".to_string(), 3_000),
        ("pistols".to_string(), 1_500),
        ("rifles".to_string(), 1_500),
        ("smgs".to_string(), 1_500),
        ("stickers".to_string(), 2_500),
        ("charms".to_string(), 2_500),
        ("agents".to_string(), 2_000),
        ("music_kits".to_string(), 2_000),
        ("pins".to_string(), 2_500),
        ("patches".to_string(), 3_000),
        ("graffiti".to_string(), 3_000),
    ])
}
fn default_liquidation_discount() -> u64 {
    1_500
}
fn default_house_budget() -> i64 {
    100_000_000
}
fn default_utilization_threshold() -> u64 {
    7_000
}

impl Default for CreditConfig {
    fn default() -> Self {
        Self {
            max_ltv_bps: default_max_ltv(),
            margin_call_ltv_bps: default_margin_ltv(),
            liquidation_ltv_bps: default_liquidation_ltv(),
            grace_period_ms: default_grace(),
            origination_fee_bps: default_origination_fee(),
            daily_interest_bps: default_daily_interest(),
            interest_accrual_interval_ms: default_accrual_interval(),
            haircut_bps: default_haircuts(),
            liquidation_discount_bps: default_liquidation_discount(),
            house_credit_budget_cents: default_house_budget(),
            utilization_tighten_threshold_bps: default_utilization_threshold(),
        }
    }
}

impl CreditConfig {
    /// Daily interest rate in bps for a difficulty key.
    #[must_use]
    pub fn daily_rate_bps(&self, difficulty: &str) -> i64 {
        self.daily_interest_bps
            .get(difficulty)
            .or_else(|| self.daily_interest_bps.get("standard"))
            .or_else(|| self.daily_interest_bps.values().next())
            .copied()
            .map_or(80, |value| i64::try_from(value).unwrap_or(80))
    }

    /// Collateral haircut in bps for a catalog category (default 1500).
    #[must_use]
    pub fn haircut_bps_for(&self, category: &str) -> i64 {
        self.haircut_bps
            .get(category)
            .copied()
            .map_or(1_500, |value| i64::try_from(value).unwrap_or(1_500))
    }
}

/// `predictions` section (design §22.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionsConfig {
    /// Trading fee in bps (100 = 1%).
    #[serde(default = "default_prediction_fee")]
    pub fee_bps: u64,
    /// Inclusive active-market count range `[min, max]`.
    #[serde(default = "default_active_range")]
    pub active_markets_range: Vec<u8>,
    /// Inclusive duration range in game days `[min, max]`.
    #[serde(default = "default_duration_range")]
    pub duration_days_range: Vec<u8>,
    /// Minimum displayed YES/NO price in cents.
    #[serde(default = "default_price_min")]
    pub price_min_cents: i64,
    /// Maximum displayed YES/NO price in cents.
    #[serde(default = "default_price_max")]
    pub price_max_cents: i64,
    /// Void fallback payout per share in cents.
    #[serde(default = "default_void_payout")]
    pub void_payout_cents: i64,
    /// Maximum payout protected by the House bankroll per market in cents.
    #[serde(default = "default_market_payout")]
    pub max_market_payout_cents: i64,
    /// Maximum cost basis per profile per market in cents.
    #[serde(default = "default_profile_position")]
    pub max_profile_position_cents: i64,
    /// Reduced cap for self-referential profile markets in bps of the cap.
    #[serde(default = "default_self_cap")]
    pub profile_self_market_cap_bps: u64,
}

fn default_prediction_fee() -> u64 {
    100
}
fn default_active_range() -> Vec<u8> {
    vec![3, 6]
}
fn default_duration_range() -> Vec<u8> {
    vec![1, 7]
}
fn default_price_min() -> i64 {
    1
}
fn default_price_max() -> i64 {
    99
}
fn default_void_payout() -> i64 {
    50
}
fn default_market_payout() -> i64 {
    5_000_000
}
fn default_profile_position() -> i64 {
    500_000
}
fn default_self_cap() -> u64 {
    5_000
}

impl Default for PredictionsConfig {
    fn default() -> Self {
        Self {
            fee_bps: default_prediction_fee(),
            active_markets_range: default_active_range(),
            duration_days_range: default_duration_range(),
            price_min_cents: default_price_min(),
            price_max_cents: default_price_max(),
            void_payout_cents: default_void_payout(),
            max_market_payout_cents: default_market_payout(),
            max_profile_position_cents: default_profile_position(),
            profile_self_market_cap_bps: default_self_cap(),
        }
    }
}

impl PredictionsConfig {
    /// Active market target count (midpoint of configured range).
    #[must_use]
    pub fn target_active_markets(&self) -> usize {
        let min = self
            .active_markets_range
            .first()
            .copied()
            .unwrap_or(3)
            .max(1);
        let max = self
            .active_markets_range
            .get(1)
            .copied()
            .unwrap_or(6)
            .max(min);
        usize::from(min) + usize::from(max.saturating_sub(min)) / 2
    }
}
