//! Typed config sections for Task 10 special systems: Credit/Lombard and
//! Predictions. Every field has a serde default matching the committed
//! `data/content/config.json`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::config::invalid_config;
use crate::error::DomainError;

/// `credit` section (design §22.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
    /// Agent-to-agent interbank deposit/lending market (Task T13;
    /// disabled by default for tiny fixtures).
    #[serde(default)]
    pub interbank: InterbankConfig,
    /// Credit insurance/guarantee pool and default-auction extension (Task
    /// T15; disabled by default and omitted from serialized defaults).
    #[serde(default, skip_serializing_if = "InsuranceConfig::is_default")]
    pub insurance: InsuranceConfig,
}

/// `credit.insurance` config: deterministic premium/claim pool and defaulted
/// collateral auction rules. Disabled by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InsuranceConfig {
    /// Enables insurance policies, guarantee claims and default auctions.
    pub enabled: bool,
    /// Minimum policy coverage in cents.
    pub min_coverage_cents: i64,
    /// Maximum policy coverage in cents.
    pub max_coverage_cents: i64,
    /// Premium rate in bps per 30-day term (rounded half-up via `mul_div_sat`).
    pub premium_rate_bps: u64,
    /// Minimum premium charged per policy term in cents.
    pub min_premium_cents: i64,
    /// Default policy term in game days.
    pub default_term_days: u32,
    /// Maximum policy term in game days.
    pub max_term_days: u32,
    /// Maximum simultaneous active policies per policyholder.
    pub max_active_policies_per_actor: u32,
    /// Maximum retained policy records globally.
    pub max_policies: u32,
    /// Maximum retained default-auction records globally.
    pub max_default_auctions: u32,
    /// Default auction duration in game milliseconds.
    pub default_auction_duration_ms: u64,
    /// Discount vs guarded FVM used for default-auction start prices in bps.
    pub default_auction_discount_bps: u64,
}

impl Default for InsuranceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            min_coverage_cents: 1_000,
            max_coverage_cents: 5_000_000,
            premium_rate_bps: 500,
            min_premium_cents: 100,
            default_term_days: 30,
            max_term_days: 90,
            max_active_policies_per_actor: 8,
            max_policies: 1_024,
            max_default_auctions: 1_024,
            default_auction_duration_ms: 21_600_000,
            default_auction_discount_bps: 1_500,
        }
    }
}

impl InsuranceConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates coverage, premium, term, retention and auction bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.min_coverage_cents <= 0
            || self.max_coverage_cents <= 0
            || self.min_coverage_cents > self.max_coverage_cents
        {
            return Err(invalid_config(
                "credit.insurance coverage bounds must be positive with min <= max",
            ));
        }
        if self.premium_rate_bps > 10_000 || self.min_premium_cents <= 0 {
            return Err(invalid_config(
                "credit.insurance premium rate must be <= 10000 bps and min premium positive",
            ));
        }
        if self.default_term_days == 0
            || self.max_term_days == 0
            || self.default_term_days > self.max_term_days
            || self.max_term_days > 3_650
        {
            return Err(invalid_config(
                "credit.insurance term days must satisfy 1 <= default <= max <= 3650",
            ));
        }
        for (label, value) in [
            (
                "max_active_policies_per_actor",
                self.max_active_policies_per_actor,
            ),
            ("max_policies", self.max_policies),
            ("max_default_auctions", self.max_default_auctions),
        ] {
            if value == 0 || value > 10_000 {
                return Err(invalid_config(format!(
                    "credit.insurance.{label} must be within 1..=10000"
                )));
            }
        }
        if self.default_auction_duration_ms == 0 || self.default_auction_discount_bps >= 10_000 {
            return Err(invalid_config(
                "credit.insurance default auction duration must be positive and discount < 10000 bps",
            ));
        }
        Ok(())
    }
}

/// `credit.interbank` config: deterministic agent deposits/lending offers,
/// risk-based secured/unsecured credit lines, interest routing and bounded
/// default/liquidation rules. Disabled by default.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InterbankConfig {
    /// Enables agent-to-agent credit and accrual/liquidation hooks.
    pub enabled: bool,
    /// Enables deterministic agent lending/borrowing strategy hooks.
    pub agent_hooks_enabled: bool,
    /// Require pledged inventory collateral on draws.
    pub require_collateral: bool,
    /// Minimum daily rate in bps.
    pub min_daily_rate_bps: u64,
    /// Maximum daily rate in bps.
    pub max_daily_rate_bps: u64,
    /// Maximum risk premium added on top of the offer rate in bps.
    pub max_risk_premium_bps: u64,
    /// Maximum origination/draw LTV in bps.
    pub max_ltv_bps: u64,
    /// LTV threshold for forced interbank liquidation in bps.
    pub liquidation_ltv_bps: u64,
    /// Maximum loan tenor in days.
    pub max_tenor_days: u32,
    /// Minimum single loan/offer principal in cents.
    pub min_principal_cents: i64,
    /// Maximum single loan/offer principal in cents.
    pub max_principal_cents: i64,
    /// Optional house fee share of paid interest in bps (0 = none).
    pub house_fee_bps: u64,
    /// Maximum open offers per lender.
    pub max_offers_per_lender: u32,
    /// Maximum open active loans per lender.
    pub max_open_loans_per_lender: u32,
    /// Maximum open active loans per borrower.
    pub max_open_loans_per_borrower: u32,
}

impl Default for InterbankConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            agent_hooks_enabled: true,
            require_collateral: true,
            min_daily_rate_bps: 10,
            max_daily_rate_bps: 1_000,
            max_risk_premium_bps: 300,
            max_ltv_bps: 6_000,
            liquidation_ltv_bps: 8_000,
            max_tenor_days: 30,
            min_principal_cents: 1_000,
            max_principal_cents: 5_000_000,
            house_fee_bps: 0,
            max_offers_per_lender: 8,
            max_open_loans_per_lender: 8,
            max_open_loans_per_borrower: 4,
        }
    }
}

impl InterbankConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates rate, LTV, tenor, principal and open-loan caps.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.min_daily_rate_bps > self.max_daily_rate_bps || self.max_daily_rate_bps > 10_000 {
            return Err(invalid_config(
                "credit.interbank daily rate bounds must satisfy min <= max <= 10000 bps",
            ));
        }
        if self.max_risk_premium_bps > 10_000 || self.house_fee_bps > 10_000 {
            return Err(invalid_config(
                "credit.interbank risk premium and house fee must be <= 10000 bps",
            ));
        }
        if self.max_ltv_bps == 0
            || self.max_ltv_bps > 10_000
            || self.liquidation_ltv_bps < self.max_ltv_bps
            || self.liquidation_ltv_bps > 10_000
        {
            return Err(invalid_config(
                "credit.interbank max_ltv_bps must be within 1..=10000 and <= liquidation_ltv_bps <= 10000",
            ));
        }
        if self.max_tenor_days == 0 || self.max_tenor_days > 3_650 {
            return Err(invalid_config(
                "credit.interbank max_tenor_days must be within 1..=3650",
            ));
        }
        if self.min_principal_cents <= 0
            || self.max_principal_cents <= 0
            || self.min_principal_cents > self.max_principal_cents
        {
            return Err(invalid_config(
                "credit.interbank principal bounds must be positive with min <= max",
            ));
        }
        for (label, value) in [
            ("max_offers_per_lender", self.max_offers_per_lender),
            ("max_open_loans_per_lender", self.max_open_loans_per_lender),
            (
                "max_open_loans_per_borrower",
                self.max_open_loans_per_borrower,
            ),
        ] {
            if value == 0 || value > 1_024 {
                return Err(invalid_config(format!(
                    "credit.interbank.{label} must be within 1..=1024"
                )));
            }
        }
        Ok(())
    }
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
            interbank: InterbankConfig::default(),
            insurance: InsuranceConfig::default(),
        }
    }
}

impl CreditConfig {
    /// Validates nested credit extensions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] for invalid interbank/insurance
    /// bounds.
    pub fn validate(&self) -> Result<(), DomainError> {
        self.interbank.validate()?;
        self.insurance.validate()
    }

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
#[serde(deny_unknown_fields)]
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
