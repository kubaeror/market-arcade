//! Task 6 vault configuration: VAULT730 pricing, intake and house anchors,
//! plus re-exports of the promo and boom sections. Every field has a serde
//! default matching the committed `data/content/config.json` so legacy
//! snapshots and fixtures keep working.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::config::invalid_config;
use crate::error::DomainError;

#[path = "boom_config.rs"]
mod boom_config;
pub use boom_config::BoomsConfig;

#[path = "promo_config.rs"]
mod promo_config;
pub use promo_config::PromoConfig;

#[path = "vault_pricing_config.rs"]
mod vault_pricing_config;
pub use vault_pricing_config::VaultPricingConfig;

pub use super::crafting_config::{
    ContainerCraftConfig, CraftingConfig, StickerCraftConfig, TradeUpConfig, UniquePricingConfig,
};
pub use super::provenance_config::ProvenanceConfig;

/// `vault` section (design §7.1–7.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct VaultConfig {
    /// Hard guard: buyback ≤ sale × (1 − margin), in bps.
    #[serde(default = "default_min_buyback_margin")]
    pub min_buyback_margin_bps: u64,
    /// Pricing pressure caps and floors.
    #[serde(default)]
    pub pricing: VaultPricingConfig,
    /// Dynamic intake caps, quota, state hysteresis and initial stock.
    #[serde(default)]
    pub intake: VaultIntakeConfig,
    /// House treasury reserve and recapitalization anchors.
    #[serde(default)]
    pub house: HouseTreasuryConfig,
}

const fn default_min_buyback_margin() -> u64 {
    300
}

/// `vault.intake` anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct VaultIntakeConfig {
    /// `soft_cap = S* × k_soft`, in bps.
    #[serde(default = "default_13000")]
    pub k_soft_bps: u64,
    /// `hard_cap = S* × k_hard`, in bps.
    #[serde(default = "default_20000")]
    pub k_hard_bps: u64,
    /// Base target stock units by liquidity tier.
    #[serde(default = "default_target_units")]
    pub base_target_units: BTreeMap<String, u64>,
    /// Category stock caps keyed by catalog category id.
    #[serde(default = "default_category_caps")]
    pub category_caps: BTreeMap<String, CategoryCapConfig>,
    /// Rolling per-profile quota parameters.
    #[serde(default)]
    pub quota: IntakeQuotaConfig,
    /// Intake state hysteresis / cooldown parameters.
    #[serde(default)]
    pub states: IntakeStatesConfig,
    /// Buyback quote step-down when the house reserve depletes.
    #[serde(default)]
    pub step_down: BuybackStepDownConfig,
    /// Deterministic initial stock and flood/clearance anchors.
    #[serde(default)]
    pub initial: InitialStockConfig,
}

const fn default_13000() -> u64 {
    13_000
}
const fn default_20000() -> u64 {
    20_000
}

fn default_target_units() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("high".to_string(), 24),
        ("medium".to_string(), 14),
        ("low".to_string(), 6),
    ])
}

fn default_category_caps() -> BTreeMap<String, CategoryCapConfig> {
    let mut caps = BTreeMap::new();
    for (id, max_units, max_fvm, share) in [
        ("knives", 800, 50_000_000, 4_000),
        ("gloves", 400, 15_000_000, 3_000),
        ("rifles", 6_200, 30_000_000, 2_500),
        ("pistols", 5_100, 10_000_000, 1_500),
        ("smgs", 3_700, 8_000_000, 1_500),
        ("heavy", 2_600, 8_000_000, 1_500),
        ("stickers", 5_000, 800_000, 4_000),
        ("cases_capsules", 1_400, 4_000_000, 800),
        ("keys", 950, 5_000_000, 1_000),
        ("collectibles", 400, 6_000_000, 1_200),
        ("charms", 1_000, 4_000_000, 1_000),
        ("agents", 800, 4_000_000, 1_500),
        ("music_kits", 1_000, 3_000_000, 800),
        ("pins", 1_100, 4_000_000, 800),
        ("patches", 900, 2_500_000, 600),
        ("graffiti", 850, 1_500_000, 400),
    ] {
        caps.insert(
            id.to_string(),
            CategoryCapConfig {
                max_units,
                max_fvm_cents: max_fvm,
                max_share_house_bps: share,
            },
        );
    }
    caps
}

/// Per-category stock cap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryCapConfig {
    /// Maximum total units held in the category.
    #[serde(default = "default_120")]
    pub max_units: u64,
    /// Maximum FVM value held in the category (cents).
    #[serde(default = "default_8000000")]
    pub max_fvm_cents: i64,
    /// Maximum share of house capital in bps.
    #[serde(default = "default_1500")]
    pub max_share_house_bps: u64,
}

impl Default for CategoryCapConfig {
    fn default() -> Self {
        Self {
            max_units: default_120(),
            max_fvm_cents: default_8000000(),
            max_share_house_bps: default_1500(),
        }
    }
}

const fn default_120() -> u64 {
    120
}
const fn default_8000000() -> i64 {
    8_000_000
}
const fn default_1500() -> u64 {
    1_500
}

/// Per-profile rolling intake quota.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeQuotaConfig {
    /// Rolling window length in game milliseconds (24 game hours).
    #[serde(default = "default_day_ms_u64")]
    pub window_ms: u64,
    /// Base total units per window.
    #[serde(default = "default_100")]
    pub base_units_per_window: u64,
    /// Base total FVM value per window (cents).
    #[serde(default = "default_500000")]
    pub base_value_cents_per_window: i64,
    /// Per-SKU units per window.
    #[serde(default = "default_40")]
    pub per_sku_units_per_window: u64,
    /// Mina Park `Intake Priority` bonus bps: [trust 2, trust 4].
    #[serde(default = "default_mina_priority")]
    pub mina_priority_bps: Vec<u64>,
}

const fn default_day_ms_u64() -> u64 {
    86_400_000
}
const fn default_100() -> u64 {
    100
}
const fn default_500000() -> i64 {
    500_000
}
const fn default_40() -> u64 {
    40
}
fn default_mina_priority() -> Vec<u64> {
    vec![2_500, 5_000]
}

impl Default for IntakeQuotaConfig {
    fn default() -> Self {
        Self {
            window_ms: default_day_ms_u64(),
            base_units_per_window: default_100(),
            base_value_cents_per_window: default_500000(),
            per_sku_units_per_window: default_40(),
            mina_priority_bps: default_mina_priority(),
        }
    }
}

/// Intake state thresholds and durations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeStatesConfig {
    /// Buyback multipliers tiered while `LIMITED`, in bps.
    #[serde(default = "default_limited_multipliers")]
    pub limited_tier_multipliers_bps: Vec<u64>,
    /// `REOPENING` resumes when stock ≤ this share of soft cap (bps).
    #[serde(default = "default_8000")]
    pub resume_threshold_bps: u64,
    /// Minimum state duration before relaxing back to `OPEN` (game ms).
    #[serde(default = "default_hour_ms")]
    pub state_min_duration_ms: u64,
    /// Quota share available while `REOPENING` (bps).
    #[serde(default = "default_3500")]
    pub reopen_quota_bps: u64,
}

fn default_limited_multipliers() -> Vec<u64> {
    vec![9_500, 8_800, 8_000]
}
const fn default_8000() -> u64 {
    8_000
}
const fn default_hour_ms() -> u64 {
    3_600_000
}
const fn default_3500() -> u64 {
    3_500
}

impl Default for IntakeStatesConfig {
    fn default() -> Self {
        Self {
            limited_tier_multipliers_bps: default_limited_multipliers(),
            resume_threshold_bps: default_8000(),
            state_min_duration_ms: default_hour_ms(),
            reopen_quota_bps: default_3500(),
        }
    }
}

/// Reserve-dependent buyback step-down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuybackStepDownConfig {
    /// Quote multipliers applied as the reserve depletes, in bps.
    #[serde(default = "default_reserve_multipliers")]
    pub reserve_low_multipliers_bps: Vec<u64>,
    /// Reserve share of target below which step-down begins (bps).
    #[serde(default = "default_5000")]
    pub warning_threshold_bps: u64,
    /// Reserve share of target below which buyback halts (bps).
    #[serde(default = "default_2000")]
    pub halt_threshold_bps: u64,
}

fn default_reserve_multipliers() -> Vec<u64> {
    vec![10_000, 9_700, 9_400, 9_000]
}
const fn default_5000() -> u64 {
    5_000
}
const fn default_2000() -> u64 {
    2_000
}

impl Default for BuybackStepDownConfig {
    fn default() -> Self {
        Self {
            reserve_low_multipliers_bps: default_reserve_multipliers(),
            warning_threshold_bps: default_5000(),
            halt_threshold_bps: default_2000(),
        }
    }
}

/// Deterministic stock seeding and flood thresholds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialStockConfig {
    /// Initial wholesale supply stamps.
    #[serde(default = "default_3")]
    pub wholesale_stamps: u64,
    /// Cadence of wholesale supply (game ms).
    #[serde(default = "default_day_ms_u64")]
    pub wholesale_interval_ms: u64,
    /// Inclusive unique stock range per skin variant.
    #[serde(default = "default_unique_range")]
    pub unique_skin_stock_range: Vec<u64>,
    /// Inclusive stack stock range per stackable SKU.
    #[serde(default = "default_stack_range")]
    pub stackable_stock_range: Vec<u64>,
    /// Days of supply considered a flood.
    #[serde(default = "default_30")]
    pub flood_days_of_supply_threshold: u64,
    /// Days of supply that make a SKU a clearance candidate.
    #[serde(default = "default_14")]
    pub clearance_candidate_days_of_supply: u64,
}

const fn default_3() -> u64 {
    3
}
fn default_unique_range() -> Vec<u64> {
    vec![1, 6]
}
fn default_stack_range() -> Vec<u64> {
    vec![10, 60]
}
const fn default_30() -> u64 {
    30
}
const fn default_14() -> u64 {
    14
}

impl Default for InitialStockConfig {
    fn default() -> Self {
        Self {
            wholesale_stamps: default_3(),
            wholesale_interval_ms: default_day_ms_u64(),
            unique_skin_stock_range: default_unique_range(),
            stackable_stock_range: default_stack_range(),
            flood_days_of_supply_threshold: default_30(),
            clearance_candidate_days_of_supply: default_14(),
        }
    }
}

/// `vault.house` anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HouseTreasuryConfig {
    /// Target house liquidity reserve in cents.
    #[serde(default = "default_reserve_target")]
    pub reserve_target_cents: i64,
    /// Minimum operating reserve in cents.
    #[serde(default = "default_reserve_min")]
    pub reserve_min_operating_cents: i64,
    /// Recapitalization cadence per difficulty key (game ms).
    #[serde(default = "default_recap_interval")]
    pub recap_interval_ms: BTreeMap<String, u64>,
    /// Share of the target restored by one recap (bps).
    #[serde(default = "default_10000")]
    pub recap_target_share_bps: u64,
}

const fn default_reserve_target() -> i64 {
    20_000_000
}
const fn default_reserve_min() -> i64 {
    4_000_000
}
fn default_recap_interval() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("casual".to_string(), 21_600_000),
        ("standard".to_string(), 43_200_000),
        ("hardcore".to_string(), 86_400_000),
    ])
}
const fn default_10000() -> u64 {
    10_000
}

impl Default for HouseTreasuryConfig {
    fn default() -> Self {
        Self {
            reserve_target_cents: default_reserve_target(),
            reserve_min_operating_cents: default_reserve_min(),
            recap_interval_ms: default_recap_interval(),
            recap_target_share_bps: default_10000(),
        }
    }
}

impl VaultConfig {
    /// Validates vault intake, buyback margin and resume thresholds.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.intake.k_soft_bps >= self.intake.k_hard_bps {
            return Err(invalid_config(
                "vault intake k_soft_bps must be below k_hard_bps",
            ));
        }
        if self.min_buyback_margin_bps >= 10_000 {
            return Err(invalid_config(
                "vault min_buyback_margin_bps must be below 10000",
            ));
        }
        if self.intake.states.resume_threshold_bps >= 10_000 {
            return Err(invalid_config(
                "vault resume_threshold_bps must be below 10000",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{IntakeQuotaConfig, VaultConfig, VaultPricingConfig};
    use crate::error::DomainError;

    fn valid_vault() -> VaultConfig {
        serde_json::from_value(json!({
            "min_buyback_margin_bps": 300,
            "pricing": {},
            "intake": {
                "k_soft_bps": 13_000,
                "k_hard_bps": 20_000,
                "states": {"resume_threshold_bps": 8_000}
            },
            "house": {}
        }))
        .expect("valid vault")
    }

    #[test]
    fn vault_defaults_when_sections_omitted() {
        let partial: VaultConfig = serde_json::from_value(json!({
            "intake": {"k_soft_bps": 13_000, "k_hard_bps": 20_000}
        }))
        .expect("partial vault");
        assert_eq!(partial.min_buyback_margin_bps, 300);
        assert_eq!(partial.pricing, VaultPricingConfig::default());
        assert_eq!(partial.intake.states.resume_threshold_bps, 8_000);
        assert_eq!(partial.intake.quota, IntakeQuotaConfig::default());
        assert!(partial.validate().is_ok());
    }

    #[test]
    fn sticker_category_default_caps_are_recalibrated() {
        let config: VaultConfig = serde_json::from_value(json!({
            "intake": {}
        }))
        .expect("vault intake defaults");
        let stickers = config
            .intake
            .category_caps
            .get("stickers")
            .cloned()
            .expect("stickers cap");
        assert_eq!(stickers.max_units, 5_000);
        assert_eq!(stickers.max_fvm_cents, 800_000);
        assert_eq!(stickers.max_share_house_bps, 4_000);
    }

    #[test]
    fn vault_validation_preserves_rules_order_and_messages() {
        let mut invalid = valid_vault();
        invalid.intake.k_soft_bps = 20_000;
        invalid.min_buyback_margin_bps = 10_000;
        invalid.intake.states.resume_threshold_bps = 10_000;
        assert_eq!(
            invalid.validate().expect_err("vault should be invalid"),
            DomainError::InvalidConfig(
                "vault intake k_soft_bps must be below k_hard_bps".to_string()
            )
        );
        invalid.intake.k_soft_bps = 13_000;
        assert_eq!(
            invalid.validate().expect_err("vault should be invalid"),
            DomainError::InvalidConfig(
                "vault min_buyback_margin_bps must be below 10000".to_string()
            )
        );
        invalid.min_buyback_margin_bps = 300;
        assert_eq!(
            invalid.validate().expect_err("vault should be invalid"),
            DomainError::InvalidConfig(
                "vault resume_threshold_bps must be below 10000".to_string()
            )
        );

        let mut boundaries = valid_vault();
        boundaries.intake.k_soft_bps = 19_999;
        boundaries.min_buyback_margin_bps = 9_999;
        boundaries.intake.states.resume_threshold_bps = 9_999;
        assert!(boundaries.validate().is_ok());
    }
}
