//! `market_maker` configuration section: deterministic indicative Market
//! Maker quote/spread anchors. Display-only in Phase MM-0/1; no orders are
//! placed, matched or escrowed from these quotes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::invalid_config;
use crate::error::DomainError;

/// Confidence buckets for the indicative quote source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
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

/// `market_maker` section consumed by the indicative quote engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketMakerConfig {
    /// Whether the indicative depth is exposed (display-only).
    pub enabled: bool,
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
    /// Validates the indicative Market Maker anchors.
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

        let partial: MarketMakerConfig =
            serde_json::from_str(r#"{"enabled": false, "indicative_levels": 2}"#)
                .expect("partial config");
        assert!(!partial.enabled);
        assert_eq!(partial.indicative_levels, 2);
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
    }
}
