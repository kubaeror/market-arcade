//! `vault.pricing` configuration anchors.

use serde::{Deserialize, Serialize};

/// `vault.pricing` anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultPricingConfig {
    /// Maximum upward price pressure when stock is scarce (bps).
    #[serde(default = "default_3000")]
    pub supply_pressure_max_bps: u64,
    /// Maximum downward pressure from excess demand (bps).
    #[serde(default = "default_4000")]
    pub demand_pressure_max_bps: u64,
    /// Purely deterministic volatility premium cap (bps).
    #[serde(default = "default_2500")]
    pub volatility_premium_max_bps: u64,
    /// Minimum storefront price in cents.
    #[serde(default = "default_one_i64")]
    pub min_sale_cents: i64,
    /// Minimum buyback quote in cents.
    #[serde(default = "default_one_i64")]
    pub min_buyback_cents: i64,
    /// Decaying Vault buyback sell-pressure added per bought-back unit (bps).
    #[serde(default = "default_300")]
    pub buyback_pressure_per_unit_bps: u64,
    /// Cap for accumulated Vault buyback sell-pressure (bps).
    #[serde(default = "default_3000")]
    pub buyback_pressure_max_bps: u64,
}

const fn default_300() -> u64 {
    300
}

const fn default_3000() -> u64 {
    3_000
}

const fn default_4000() -> u64 {
    4_000
}

const fn default_2500() -> u64 {
    2_500
}

const fn default_one_i64() -> i64 {
    1
}

impl Default for VaultPricingConfig {
    fn default() -> Self {
        Self {
            supply_pressure_max_bps: default_3000(),
            demand_pressure_max_bps: default_4000(),
            volatility_premium_max_bps: default_2500(),
            min_sale_cents: 1,
            min_buyback_cents: 1,
            buyback_pressure_per_unit_bps: default_300(),
            buyback_pressure_max_bps: default_3000(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::VaultPricingConfig;

    #[test]
    fn vault_pricing_defaults_when_empty_and_accepts_partial_overrides() {
        let empty: VaultPricingConfig =
            serde_json::from_value(json!({})).expect("empty vault pricing");
        assert_eq!(empty, VaultPricingConfig::default());
        assert_eq!(empty.supply_pressure_max_bps, 3_000);
        assert_eq!(empty.min_sale_cents, 1);
        assert_eq!(empty.buyback_pressure_per_unit_bps, 300);
        assert_eq!(empty.buyback_pressure_max_bps, 3_000);

        let partial: VaultPricingConfig =
            serde_json::from_value(json!({"min_sale_cents": 50})).expect("partial vault pricing");
        assert_eq!(partial.min_sale_cents, 50);
        assert_eq!(partial.min_buyback_cents, 1);
        assert_eq!(partial.demand_pressure_max_bps, 4_000);
        assert_eq!(partial.buyback_pressure_per_unit_bps, 300);
        assert_eq!(partial.buyback_pressure_max_bps, 3_000);
    }
}
