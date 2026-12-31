//! `market_maker` configuration section: deterministic indicative Market
//! Maker quote/spread anchors (display-only) plus the bounded backed venue
//! configuration (real ledger-backed quotes in large-catalog worlds only).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::invalid_config;
use crate::error::DomainError;

/// Confidence buckets for the indicative quote source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MarketMakerConfidencePenalty {
    /// Extra spread (bps) when the effective reference is a live `PriceBook`
    /// median.
    pub live: u64,
    /// Extra spread (bps) when the SKU falls back to the catalog heuristic.
    pub heuristic: u64,
    /// Extra spread (bps) when the applied `PriceBook` artifact is stale.
    pub stale: u64,
}

impl Default for MarketMakerConfidencePenalty {
    fn default() -> Self {
        Self {
            live: 0,
            heuristic: 40,
            stale: 80,
        }
    }
}

/// `market_maker` section consumed by the indicative and backed Market Maker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MarketMakerConfig {
    /// Whether the indicative depth is exposed (display-only).
    pub enabled: bool,
    /// Retired legacy backup flag retained for config/snapshot schema
    /// compatibility. The single-actor backed venue (`market_maker_core`) is
    /// permanently disabled; executable liquidity comes from account-backed
    /// Market Maker desks.
    pub backed_enabled: bool,
    /// One-time Market cash funding for the backed venue actor.
    pub capital_cents: i64,
    /// Maximum active quote SKUs (1..=128, default 32).
    pub max_active_skus: u8,
    /// Backed quote levels per side (1..=5, default 2).
    pub levels_per_side: u8,
    /// Maximum unique units quoted per side per active unique SKU.
    pub unique_units_per_side: u64,
    /// Maximum stackable units quoted per side per active stackable SKU
    /// (also bounds seeded stack inventory).
    pub stack_units: u64,
    /// Tick interval between quote refreshes (>= 1).
    pub requote_interval_ticks: u64,
    /// Maximum quote lifetime in ticks before stale quotes are pulled.
    pub quote_ttl_ticks: u64,
    /// Maximum marked value of backed MM inventory.
    pub max_inventory_value_cents: i64,
    /// Maximum marked value of backed MM inventory per catalog category.
    pub category_exposure_cents: i64,
    /// Drawdown circuit breaker in bps of high-water equity.
    pub max_drawdown_bps: u64,
    /// Minimum available Market cash reserve kept outside resting bids.
    pub min_reserve_cents: i64,
    /// Number of bid and ask levels to synthesize (1..=5, default 3).
    pub indicative_levels: u8,
    /// Base half-spread anchors (bps) by catalog liquidity tier.
    pub base_spread_bps: BTreeMap<String, u64>,
    /// Additional spread (bps) per persisted `PriceBook` supply tier 0..=5.
    pub supply_tier_spread_bps: Vec<u64>,
    /// Confidence/staleness spread penalties (bps).
    pub confidence_penalty_bps: MarketMakerConfidencePenalty,
    /// Maximum volatility-driven spread addition (bps); the component is
    /// clamped to this cap.
    pub volatility_spread_bps: u64,
    /// Maximum absolute inventory skew applied to the quote center (bps).
    pub inventory_skew_max_bps: u64,
    /// Additional outward bps between consecutive indicative levels.
    pub level_step_bps: u64,
    /// Per-level quantity weights in bps of the tier/liquidity baseline
    /// (`10_000` = 100%). Length must equal `indicative_levels`.
    pub level_qty_weights_bps: Vec<u64>,
    /// Minimum final spread (bps).
    pub min_spread_bps: u64,
    /// Maximum final spread (bps).
    pub max_spread_bps: u64,
}

impl Default for MarketMakerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            backed_enabled: false,
            capital_cents: 50_000_000,
            max_active_skus: 32,
            levels_per_side: 2,
            unique_units_per_side: 2,
            stack_units: 12,
            requote_interval_ticks: 1,
            quote_ttl_ticks: 5,
            max_inventory_value_cents: 25_000_000,
            category_exposure_cents: 10_000_000,
            max_drawdown_bps: 2_500,
            min_reserve_cents: 5_000_000,
            indicative_levels: 3,
            base_spread_bps: BTreeMap::from([
                ("high".to_string(), 80),
                ("medium".to_string(), 150),
                ("low".to_string(), 300),
            ]),
            supply_tier_spread_bps: vec![600, 350, 200, 100, 40, 0],
            confidence_penalty_bps: MarketMakerConfidencePenalty::default(),
            volatility_spread_bps: 250,
            inventory_skew_max_bps: 30,
            level_step_bps: 60,
            level_qty_weights_bps: vec![10_000, 6_000, 3_500],
            min_spread_bps: 20,
            max_spread_bps: 1_200,
        }
    }
}

impl MarketMakerConfig {
    /// Validates the indicative and backed Market Maker anchors.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if !(1..=5).contains(&self.indicative_levels) {
            return Err(invalid_config(
                "market_maker.indicative_levels must be between 1 and 5",
            ));
        }
        for tier in ["high", "medium", "low"] {
            let Some(spread) = self.base_spread_bps.get(tier).copied() else {
                return Err(invalid_config(format!(
                    "market_maker.base_spread_bps missing `{tier}`"
                )));
            };
            if spread == 0 || spread > 5_000 {
                return Err(invalid_config(format!(
                    "market_maker.base_spread_bps.{tier} must be within 1..=5000"
                )));
            }
        }
        if self.supply_tier_spread_bps.len() != 6 {
            return Err(invalid_config(
                "market_maker.supply_tier_spread_bps must have 6 entries (tiers 0..=5)",
            ));
        }
        if self
            .supply_tier_spread_bps
            .iter()
            .any(|penalty| *penalty > 5_000)
        {
            return Err(invalid_config(
                "market_maker.supply_tier_spread_bps entries must be <= 5000",
            ));
        }
        let penalty = &self.confidence_penalty_bps;
        if penalty.live > 5_000 || penalty.heuristic > 5_000 || penalty.stale > 5_000 {
            return Err(invalid_config(
                "market_maker.confidence_penalty_bps entries must be <= 5000",
            ));
        }
        if self.volatility_spread_bps > 5_000
            || self.inventory_skew_max_bps > 5_000
            || self.level_step_bps == 0
            || self.level_step_bps > 5_000
        {
            return Err(invalid_config(
                "market_maker volatility/skew/step anchors are invalid",
            ));
        }
        if self.level_qty_weights_bps.len() != usize::from(self.indicative_levels) {
            return Err(invalid_config(
                "market_maker.level_qty_weights_bps length must equal indicative_levels",
            ));
        }
        if self
            .level_qty_weights_bps
            .iter()
            .any(|weight| *weight == 0 || *weight > 10_000)
        {
            return Err(invalid_config(
                "market_maker.level_qty_weights_bps entries must be within 1..=10000",
            ));
        }
        if self.min_spread_bps == 0
            || self.max_spread_bps < self.min_spread_bps
            || self.max_spread_bps > 10_000
        {
            return Err(invalid_config(
                "market_maker spread bounds must satisfy 1 <= min <= max <= 10000",
            ));
        }
        if !(1..=128).contains(&self.max_active_skus) {
            return Err(invalid_config(
                "market_maker.max_active_skus must be between 1 and 128",
            ));
        }
        if !(1..=5).contains(&self.levels_per_side) {
            return Err(invalid_config(
                "market_maker.levels_per_side must be between 1 and 5",
            ));
        }
        if !(1..=100).contains(&self.unique_units_per_side) {
            return Err(invalid_config(
                "market_maker.unique_units_per_side must be between 1 and 100",
            ));
        }
        if !(1..=1_000).contains(&self.stack_units) {
            return Err(invalid_config(
                "market_maker.stack_units must be between 1 and 1000",
            ));
        }
        if self.requote_interval_ticks == 0 || self.requote_interval_ticks > 1_000 {
            return Err(invalid_config(
                "market_maker.requote_interval_ticks must be between 1 and 1000",
            ));
        }
        if self.quote_ttl_ticks == 0 || self.quote_ttl_ticks > 10_000 {
            return Err(invalid_config(
                "market_maker.quote_ttl_ticks must be between 1 and 10000",
            ));
        }
        if self.capital_cents <= 0
            || self.min_reserve_cents < 0
            || self.min_reserve_cents >= self.capital_cents
        {
            return Err(invalid_config(
                "market_maker capital/reserve must satisfy 0 <= min_reserve < capital",
            ));
        }
        if self.max_inventory_value_cents <= 0 || self.category_exposure_cents <= 0 {
            return Err(invalid_config(
                "market_maker inventory/category exposure caps must be positive",
            ));
        }
        if self.max_drawdown_bps == 0 || self.max_drawdown_bps > 10_000 {
            return Err(invalid_config(
                "market_maker.max_drawdown_bps must be within 1..=10000",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{MarketMakerConfidencePenalty, MarketMakerConfig};
    use crate::error::DomainError;

    fn assert_invalid(config: &MarketMakerConfig, expected: &str) {
        assert_eq!(
            config
                .validate()
                .expect_err("market maker config should fail"),
            DomainError::InvalidConfig(expected.to_string())
        );
    }

    #[test]
    fn default_config_is_valid_and_partial_json_uses_defaults() {
        let config = MarketMakerConfig::default();
        assert!(config.validate().is_ok());
        assert_eq!(config.indicative_levels, 3);
        assert_eq!(config.level_qty_weights_bps, vec![10_000, 6_000, 3_500]);

        assert!(!config.backed_enabled, "legacy backed venue is retired");
        assert_eq!(config.capital_cents, 50_000_000);
        assert_eq!(config.max_active_skus, 32);
        assert_eq!(config.levels_per_side, 2);
        assert_eq!(config.unique_units_per_side, 2);
        assert_eq!(config.stack_units, 12);
        assert_eq!(config.requote_interval_ticks, 1);
        assert_eq!(config.quote_ttl_ticks, 5);
        assert_eq!(config.max_inventory_value_cents, 25_000_000);
        assert_eq!(config.category_exposure_cents, 10_000_000);
        assert_eq!(config.max_drawdown_bps, 2_500);
        assert_eq!(config.min_reserve_cents, 5_000_000);

        let partial: MarketMakerConfig =
            serde_json::from_str(r#"{"enabled": false, "indicative_levels": 2}"#)
                .expect("partial config");
        assert!(!partial.enabled);
        assert_eq!(partial.indicative_levels, 2);
        assert!(!partial.backed_enabled, "legacy backed venue is retired");
        assert_eq!(partial.capital_cents, 50_000_000);
        assert_eq!(
            partial.confidence_penalty_bps,
            MarketMakerConfidencePenalty::default()
        );
        // Length mismatch from the 2 levels is still rejected explicitly.
        assert_invalid(
            &partial,
            "market_maker.level_qty_weights_bps length must equal indicative_levels",
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn validation_checks_bounds_and_ranges() {
        let mut config = MarketMakerConfig {
            indicative_levels: 0,
            ..MarketMakerConfig::default()
        };
        assert_invalid(
            &config,
            "market_maker.indicative_levels must be between 1 and 5",
        );
        config.indicative_levels = 6;
        assert_invalid(
            &config,
            "market_maker.indicative_levels must be between 1 and 5",
        );
        config.indicative_levels = 3;
        config.base_spread_bps.remove("medium");
        assert_invalid(&config, "market_maker.base_spread_bps missing `medium`");
        config.base_spread_bps.insert("medium".to_string(), 0);
        assert_invalid(
            &config,
            "market_maker.base_spread_bps.medium must be within 1..=5000",
        );
        config.base_spread_bps.insert("medium".to_string(), 150);
        config.supply_tier_spread_bps.pop();
        assert_invalid(
            &config,
            "market_maker.supply_tier_spread_bps must have 6 entries (tiers 0..=5)",
        );
        config.supply_tier_spread_bps = vec![0, 0, 0, 1, 2, 3];
        config.level_qty_weights_bps.push(100);
        assert_invalid(
            &config,
            "market_maker.level_qty_weights_bps length must equal indicative_levels",
        );
        config.level_qty_weights_bps.pop();
        config.level_qty_weights_bps[0] = 0;
        assert_invalid(
            &config,
            "market_maker.level_qty_weights_bps entries must be within 1..=10000",
        );
        config.level_qty_weights_bps[0] = 10_000;
        config.min_spread_bps = 0;
        assert_invalid(
            &config,
            "market_maker spread bounds must satisfy 1 <= min <= max <= 10000",
        );
        config.min_spread_bps = 20;
        config.max_spread_bps = 10;
        assert_invalid(
            &config,
            "market_maker spread bounds must satisfy 1 <= min <= max <= 10000",
        );
        config.max_spread_bps = 1_200;
        config.max_active_skus = 0;
        assert_invalid(
            &config,
            "market_maker.max_active_skus must be between 1 and 128",
        );
        config.max_active_skus = 129;
        assert_invalid(
            &config,
            "market_maker.max_active_skus must be between 1 and 128",
        );
        config.max_active_skus = 32;
        config.levels_per_side = 6;
        assert_invalid(
            &config,
            "market_maker.levels_per_side must be between 1 and 5",
        );
        config.levels_per_side = 2;
        config.unique_units_per_side = 0;
        assert_invalid(
            &config,
            "market_maker.unique_units_per_side must be between 1 and 100",
        );
        config.unique_units_per_side = 2;
        config.stack_units = 0;
        assert_invalid(
            &config,
            "market_maker.stack_units must be between 1 and 1000",
        );
        config.stack_units = 12;
        config.requote_interval_ticks = 0;
        assert_invalid(
            &config,
            "market_maker.requote_interval_ticks must be between 1 and 1000",
        );
        config.requote_interval_ticks = 1;
        config.quote_ttl_ticks = 0;
        assert_invalid(
            &config,
            "market_maker.quote_ttl_ticks must be between 1 and 10000",
        );
        config.quote_ttl_ticks = 5;
        config.capital_cents = 0;
        assert_invalid(
            &config,
            "market_maker capital/reserve must satisfy 0 <= min_reserve < capital",
        );
        config.capital_cents = 50_000_000;
        config.min_reserve_cents = 50_000_000;
        assert_invalid(
            &config,
            "market_maker capital/reserve must satisfy 0 <= min_reserve < capital",
        );
        config.min_reserve_cents = 5_000_000;
        config.max_inventory_value_cents = 0;
        assert_invalid(
            &config,
            "market_maker inventory/category exposure caps must be positive",
        );
        config.max_inventory_value_cents = 25_000_000;
        config.max_drawdown_bps = 0;
        assert_invalid(
            &config,
            "market_maker.max_drawdown_bps must be within 1..=10000",
        );
    }
}
