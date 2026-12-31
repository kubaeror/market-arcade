//! Task 6 `crafting` config section: containers, trade-up, sticker craft and
//! unique instance pricing premiums.

use serde::{Deserialize, Serialize};

use super::config::invalid_config;
use crate::error::DomainError;

/// `crafting` section: containers, trade-up, sticker craft and unique pricing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct CraftingConfig {
    /// Container opening bounds.
    #[serde(default)]
    pub containers: ContainerCraftConfig,
    /// Trade-up contract input counts.
    #[serde(default)]
    pub trade_up: TradeUpConfig,
    /// Sticker craft slots and valuation uplift.
    #[serde(default)]
    pub stickers: StickerCraftConfig,
    /// Unique instance attribute premiums.
    #[serde(default)]
    pub unique_pricing: UniquePricingConfig,
}

/// Container opening configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContainerCraftConfig {
    /// Maximum containers per single open request.
    #[serde(default = "default_500_u64")]
    pub max_bulk_open: u64,
    /// Estimated output value in cents that flags a `BIG PULL`.
    #[serde(default = "default_50000")]
    pub big_pull_threshold_cents: i64,
    /// Minimum house edge on container opening in bps: expected value per
    /// open must not exceed acquisition reference cost ×
    /// `(10_000 - ev_house_edge_bps) / 10_000`. Default `1_000` (10% edge,
    /// maximum EV/cost ratio `0.90`).
    #[serde(default = "default_ev_house_edge_bps")]
    pub ev_house_edge_bps: u64,
}

const fn default_500_u64() -> u64 {
    500
}
const fn default_50000() -> i64 {
    50_000
}
const fn default_ev_house_edge_bps() -> u64 {
    1_000
}

impl Default for ContainerCraftConfig {
    fn default() -> Self {
        Self {
            max_bulk_open: default_500_u64(),
            big_pull_threshold_cents: default_50000(),
            ev_house_edge_bps: default_ev_house_edge_bps(),
        }
    }
}

/// Trade-up contract input counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeUpConfig {
    /// Standard contract inputs for Consumer..Classified.
    #[serde(default = "default_10_u64")]
    pub standard_inputs: u64,
    /// Covert contract inputs for knife/glove outcomes.
    #[serde(default = "default_5_u64")]
    pub covert_inputs: u64,
}

const fn default_10_u64() -> u64 {
    10
}
const fn default_5_u64() -> u64 {
    5
}

impl Default for TradeUpConfig {
    fn default() -> Self {
        Self {
            standard_inputs: default_10_u64(),
            covert_inputs: default_5_u64(),
        }
    }
}

/// Sticker craft configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickerCraftConfig {
    /// Maximum sticker slots per eligible weapon skin instance.
    #[serde(default = "default_5_u8")]
    pub max_slots: u8,
    /// Fraction of sticker reference value applied to the skin, in bps.
    #[serde(default = "default_3000_sticker")]
    pub apply_rate_bps: u64,
    /// Bonus when five identical stickers fill every slot, in bps of sticker sum.
    #[serde(default = "default_combo_bonus_bps")]
    pub combo_bonus_bps: u64,
    /// Total sticker uplift cap relative to base skin reference, in bps.
    #[serde(default = "default_uplift_cap_bps")]
    pub uplift_cap_bps: u64,
}

const fn default_5_u8() -> u8 {
    5
}
const fn default_3000_sticker() -> u64 {
    3_000
}
const fn default_combo_bonus_bps() -> u64 {
    1_000
}
const fn default_uplift_cap_bps() -> u64 {
    5_000
}

impl Default for StickerCraftConfig {
    fn default() -> Self {
        Self {
            max_slots: default_5_u8(),
            apply_rate_bps: default_3000_sticker(),
            combo_bonus_bps: default_combo_bonus_bps(),
            uplift_cap_bps: default_uplift_cap_bps(),
        }
    }
}

/// Unique instance pricing premium caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UniquePricingConfig {
    /// Maximum low-float premium in bps.
    #[serde(default = "default_1000_u64")]
    pub float_premium_max_bps: u64,
    /// Maximum pattern tier premium in bps.
    #[serde(default = "default_2000_u64")]
    pub pattern_premium_max_bps: u64,
    /// Combined unique attribute premium cap in bps (before provenance cap).
    #[serde(default = "default_8000_u64")]
    pub total_premium_cap_bps: u64,
}

const fn default_1000_u64() -> u64 {
    1_000
}
const fn default_2000_u64() -> u64 {
    2_000
}
const fn default_8000_u64() -> u64 {
    8_000
}

impl Default for UniquePricingConfig {
    fn default() -> Self {
        Self {
            float_premium_max_bps: default_1000_u64(),
            pattern_premium_max_bps: default_2000_u64(),
            total_premium_cap_bps: default_8000_u64(),
        }
    }
}

impl UniquePricingConfig {
    /// Maximum combined float + pattern attribute premium in bps after the
    /// total premium cap.
    #[must_use]
    pub fn max_attribute_premium_bps(&self) -> u64 {
        self.float_premium_max_bps
            .saturating_add(self.pattern_premium_max_bps)
            .min(self.total_premium_cap_bps)
    }
}

impl CraftingConfig {
    /// Validates container, trade-up and sticker-craft anchors.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.containers.max_bulk_open == 0
            || !(1_000..=5_000).contains(&self.containers.ev_house_edge_bps)
            || self.trade_up.standard_inputs == 0
            || self.trade_up.covert_inputs == 0
            || self.stickers.max_slots == 0
            || self.stickers.apply_rate_bps >= 10_000
        {
            return Err(invalid_config("invalid Task 6 provenance/crafting anchors"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::CraftingConfig;
    use crate::error::DomainError;

    fn assert_invalid(mutate: impl FnOnce(&mut CraftingConfig)) {
        let mut crafting = CraftingConfig::default();
        mutate(&mut crafting);
        assert_eq!(
            crafting.validate().expect_err("crafting should be invalid"),
            DomainError::InvalidConfig("invalid Task 6 provenance/crafting anchors".to_string())
        );
    }

    #[test]
    fn crafting_defaults_when_empty_and_validates_anchors() {
        let empty: CraftingConfig = serde_json::from_value(json!({})).expect("empty crafting");
        assert_eq!(empty, CraftingConfig::default());
        assert!(empty.validate().is_ok());

        assert_invalid(|crafting| crafting.containers.max_bulk_open = 0);
        assert_invalid(|crafting| crafting.containers.ev_house_edge_bps = 0);
        assert_invalid(|crafting| crafting.containers.ev_house_edge_bps = 999);
        assert_invalid(|crafting| crafting.containers.ev_house_edge_bps = 5_001);
        assert_invalid(|crafting| crafting.trade_up.standard_inputs = 0);
        assert_invalid(|crafting| crafting.trade_up.covert_inputs = 0);
        assert_invalid(|crafting| crafting.stickers.max_slots = 0);
        assert_invalid(|crafting| crafting.stickers.apply_rate_bps = 10_000);

        let mut boundaries = CraftingConfig::default();
        boundaries.stickers.apply_rate_bps = 9_999;
        boundaries.containers.ev_house_edge_bps = 1_000;
        assert!(boundaries.validate().is_ok());
        boundaries.containers.ev_house_edge_bps = 5_000;
        assert!(boundaries.validate().is_ok());
    }
}
