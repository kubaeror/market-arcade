//! `promos` configuration section: CS.MONEY-style campaigns and clearance
//! anchors (Batch P).

use serde::{Deserialize, Serialize};

use crate::content::config::{invalid_config, is_valid_range};
use crate::error::DomainError;

/// `promos` section (Batch P: CS.MONEY-style campaigns plus clearance).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromoConfig {
    /// Maximum concurrent live SKU promo records across active and scheduled
    /// hero campaigns, clearance and scheduled promos.
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: u8,
    /// Maximum concurrent clearance promos (filled after hero campaigns).
    #[serde(default = "default_max_clearance")]
    pub max_clearance_concurrent: u8,
    /// Clearance promo duration range in game ms `[min, max]`.
    #[serde(default = "default_duration_range")]
    pub duration_range_ms: Vec<u64>,
    /// Promo stock limit range `[min, max]`.
    #[serde(default = "default_stock_limit_range")]
    pub stock_limit_range: Vec<u64>,
    /// Minimum promo discount in bps.
    #[serde(default = "default_min_discount")]
    pub min_discount_bps: u64,
    /// Maximum headline promo discount in bps.
    #[serde(default = "default_6500")]
    pub max_discount_bps: u64,
    /// Default clearance promo discount in bps.
    #[serde(default = "default_clearance_discount")]
    pub clearance_discount_bps: u64,
    /// Minimum active hero campaigns maintained at all times.
    #[serde(default = "default_hero_min")]
    pub hero_min_active: u8,
    /// Target active hero campaigns maintained by the tick refresher.
    #[serde(default = "default_hero_target")]
    pub hero_target_active: u8,
    /// Maximum active hero campaigns (including boom tie-ins).
    #[serde(default = "default_max_hero")]
    pub max_hero_campaigns: u8,
    /// Campaign featured SKU count range `[min, max]`.
    #[serde(default = "default_featured_range")]
    pub featured_skus_range: Vec<u64>,
    /// Campaign duration range in game ms `[min, max]`.
    #[serde(default = "default_campaign_duration_range")]
    pub campaign_duration_range_ms: Vec<u64>,
    /// Minimum stock target topped up for featured unique skin variants.
    #[serde(default = "default_restock_unique")]
    pub campaign_restock_unique_target: u64,
    /// Minimum stock target topped up for featured stackable SKUs.
    #[serde(default = "default_restock_stackable")]
    pub campaign_restock_stackable_target: u64,
    /// Number of scheduled upcoming hero campaigns kept visible.
    #[serde(default = "default_upcoming_campaigns")]
    pub upcoming_campaigns: u8,
    /// Post-promo bot buy-price cooling window in game ms. After a promo
    /// ends/exhausts, bot buy caps ramp linearly from the promo sale price
    /// back to normal over this window.
    #[serde(default = "default_promo_overhang_ms")]
    pub promo_overhang_ms: u64,
}

const fn default_max_concurrent() -> u8 {
    32
}
const fn default_max_clearance() -> u8 {
    8
}
fn default_duration_range() -> Vec<u64> {
    vec![3_600_000, 172_800_000]
}
fn default_stock_limit_range() -> Vec<u64> {
    vec![5, 250]
}
const fn default_min_discount() -> u64 {
    1_500
}
const fn default_6500() -> u64 {
    6_500
}
const fn default_clearance_discount() -> u64 {
    5_000
}
const fn default_hero_min() -> u8 {
    4
}
const fn default_hero_target() -> u8 {
    5
}
const fn default_max_hero() -> u8 {
    6
}
fn default_featured_range() -> Vec<u64> {
    vec![4, 5]
}
fn default_campaign_duration_range() -> Vec<u64> {
    vec![21_600_000, 129_600_000]
}
const fn default_restock_unique() -> u64 {
    3
}
const fn default_restock_stackable() -> u64 {
    14
}
const fn default_upcoming_campaigns() -> u8 {
    1
}
const fn default_promo_overhang_ms() -> u64 {
    172_800_000
}

impl Default for PromoConfig {
    fn default() -> Self {
        Self {
            max_concurrent: default_max_concurrent(),
            max_clearance_concurrent: default_max_clearance(),
            duration_range_ms: default_duration_range(),
            stock_limit_range: default_stock_limit_range(),
            min_discount_bps: default_min_discount(),
            max_discount_bps: default_6500(),
            clearance_discount_bps: default_clearance_discount(),
            hero_min_active: default_hero_min(),
            hero_target_active: default_hero_target(),
            max_hero_campaigns: default_max_hero(),
            featured_skus_range: default_featured_range(),
            campaign_duration_range_ms: default_campaign_duration_range(),
            campaign_restock_unique_target: default_restock_unique(),
            campaign_restock_stackable_target: default_restock_stackable(),
            upcoming_campaigns: default_upcoming_campaigns(),
            promo_overhang_ms: default_promo_overhang_ms(),
        }
    }
}

impl PromoConfig {
    /// Validates promo campaign, discount, range and overhang anchors.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.max_concurrent == 0
            || self.hero_min_active == 0
            || self.hero_target_active < self.hero_min_active
            || self.max_hero_campaigns < self.hero_target_active
            || self.min_discount_bps == 0
            || self.max_discount_bps < self.min_discount_bps
            || self.max_discount_bps >= 10_000
            || self.clearance_discount_bps < self.min_discount_bps
            || self.clearance_discount_bps > self.max_discount_bps
            || !is_valid_range(&self.duration_range_ms, true)
            || !is_valid_range(&self.campaign_duration_range_ms, true)
            || !is_valid_range(&self.stock_limit_range, false)
            || !is_valid_range(&self.featured_skus_range, false)
            || self.promo_overhang_ms == 0
            || u64::from(self.max_concurrent)
                < u64::from(self.hero_min_active).saturating_mul(self.featured_skus_range[0])
        {
            return Err(invalid_config(
                "invalid promo/campaign configuration anchors",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::PromoConfig;
    use crate::error::DomainError;

    fn assert_invalid(mutate: impl FnOnce(&mut PromoConfig)) {
        let mut promos = PromoConfig::default();
        mutate(&mut promos);
        assert_eq!(
            promos.validate().expect_err("promos should be invalid"),
            DomainError::InvalidConfig("invalid promo/campaign configuration anchors".to_string())
        );
    }

    #[test]
    fn promo_validation_preserves_rules_and_messages() {
        assert!(PromoConfig::default().validate().is_ok());
        assert_invalid(|promos| promos.max_concurrent = 0);
        assert_invalid(|promos| promos.hero_min_active = 0);
        assert_invalid(|promos| promos.hero_target_active = 3);
        assert_invalid(|promos| promos.max_hero_campaigns = 4);
        assert_invalid(|promos| promos.min_discount_bps = 0);
        assert_invalid(|promos| promos.max_discount_bps = 1_000);
        assert_invalid(|promos| promos.max_discount_bps = 10_000);
        assert_invalid(|promos| promos.clearance_discount_bps = 1_000);
        assert_invalid(|promos| promos.clearance_discount_bps = 7_000);
        assert_invalid(|promos| promos.duration_range_ms = vec![1]);
        assert_invalid(|promos| promos.duration_range_ms = vec![0, 10]);
        assert_invalid(|promos| promos.duration_range_ms = vec![10, 10]);
        assert_invalid(|promos| promos.duration_range_ms = vec![20, 10]);
        assert_invalid(|promos| promos.campaign_duration_range_ms = vec![1]);
        assert_invalid(|promos| promos.campaign_duration_range_ms = vec![0, 10]);
        assert_invalid(|promos| promos.campaign_duration_range_ms = vec![10, 10]);
        assert_invalid(|promos| promos.stock_limit_range = vec![1]);
        assert_invalid(|promos| promos.stock_limit_range = vec![0, 10]);
        assert_invalid(|promos| promos.stock_limit_range = vec![20, 10]);
        assert_invalid(|promos| promos.featured_skus_range = vec![1]);
        assert_invalid(|promos| promos.featured_skus_range = vec![0, 10]);
        assert_invalid(|promos| promos.featured_skus_range = vec![20, 10]);
        assert_invalid(|promos| promos.promo_overhang_ms = 0);
        assert_invalid(|promos| {
            promos.max_concurrent = 31;
            promos.featured_skus_range = vec![8, 10];
        });

        let boundaries = PromoConfig {
            duration_range_ms: vec![10, 11],
            campaign_duration_range_ms: vec![10, 11],
            stock_limit_range: vec![5, 5],
            featured_skus_range: vec![8, 10],
            ..PromoConfig::default()
        };
        assert!(boundaries.validate().is_ok());
    }

    #[test]
    fn promos_default_when_empty_and_accepts_partial_overrides() {
        let empty: PromoConfig = serde_json::from_value(json!({})).expect("empty promos");
        assert_eq!(empty, PromoConfig::default());
        assert_eq!(empty.max_concurrent, 32);
        assert_eq!(empty.clearance_discount_bps, 5_000);
        assert_eq!(empty.promo_overhang_ms, 172_800_000);
        assert_eq!(empty.featured_skus_range, vec![4, 5]);

        let partial: PromoConfig =
            serde_json::from_value(json!({"max_concurrent": 40})).expect("partial promos");
        assert_eq!(partial.max_concurrent, 40);
        assert_eq!(partial.max_clearance_concurrent, 8);
        assert_eq!(
            partial.campaign_duration_range_ms,
            vec![21_600_000, 129_600_000]
        );
    }
}
