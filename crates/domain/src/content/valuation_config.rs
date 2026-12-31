//! Market and valuation configuration sections (Task 5).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::invalid_config;
use crate::error::DomainError;

/// `market` section consumed by the order book, ladders and tape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MarketConfig {
    /// Notional threshold in cents at which a tape print gets `BIG PRINT`.
    pub big_print_threshold_cents: i64,
    /// Number of 5-minute tick candles retained per active SKU.
    pub tick_candle_history_ticks: u64,
    /// Minimum ladder steps.
    pub ladder_min_steps: u8,
    /// Maximum ladder steps.
    pub ladder_max_steps: u8,
    /// Recent trades retained per SKU.
    pub recent_trades_limit: u64,
    /// Bounded Global Tape history retained in the snapshot.
    pub tape_history_entries: u64,
    /// Default visible iceberg tip as bps of total size.
    pub iceberg_default_tip_bps: u64,
    /// Minimum iceberg tip quantity.
    pub iceberg_min_tip_qty: u64,
}

impl Default for MarketConfig {
    fn default() -> Self {
        Self {
            big_print_threshold_cents: 50_000,
            tick_candle_history_ticks: 500,
            ladder_min_steps: 2,
            ladder_max_steps: 10,
            recent_trades_limit: 100,
            tape_history_entries: 5_000,
            iceberg_default_tip_bps: 2_000,
            iceberg_min_tip_qty: 1,
        }
    }
}

/// Valuation configuration (Steam reference price, tape impact and FVM).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ValuationConfig {
    /// Reference price drift and mean-reversion parameters.
    #[serde(default)]
    pub reference: ReferenceValuation,
    /// Per-print impact parameters applied from Global Tape prints.
    #[serde(default)]
    pub tape_impact: TapeImpactValuation,
    /// Fair Value Mark blend parameters.
    #[serde(default)]
    pub fvm: FvmValuation,
}

/// Reference price (simulated Steam Price) parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceValuation {
    /// Minimum reference/FVM price in cents.
    pub min_price_cents: i64,
    /// Maximum symmetric daily anchor drift in bps.
    pub daily_drift_max_bps: i64,
    /// Daily anchor mean-reversion pull toward the catalog seed in bps.
    pub daily_mean_reversion_bps: i64,
    /// Per-tick reference pull toward the anchor in bps.
    pub tick_mean_reversion_bps: i64,
    /// Cap for a single event shock in bps.
    pub shock_max_bps: i64,
}

impl Default for ReferenceValuation {
    fn default() -> Self {
        Self {
            min_price_cents: 1,
            daily_drift_max_bps: 150,
            daily_mean_reversion_bps: 100,
            tick_mean_reversion_bps: 5,
            shock_max_bps: 5_000,
        }
    }
}

/// Per-print tape impact parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TapeImpactValuation {
    /// Base impact as bps of the distance between trade price and reference.
    pub base_impact_bps: i64,
    /// Minimum move in cents for every public print (never zero).
    pub min_impact_cents: i64,
    /// Cap of a single print's move relative to the current reference (bps).
    pub max_print_impact_bps: i64,
    /// Cap of the notional-to-liquidity ratio in bps (50 000 = 5x).
    pub max_size_ratio_bps: i64,
    /// Liquidity proxy units per liquidity tier.
    pub size_reference_units: BTreeMap<String, i64>,
    /// Liquidity proxy units per liquidity tier for Vault buyback prints.
    #[serde(default = "default_vault_buyback_size_reference_units")]
    pub vault_buyback_size_reference_units: BTreeMap<String, i64>,
    /// Relative credibility/weight of each venue in bps (10 000 = 1.0).
    pub venue_weights_bps: BTreeMap<String, i64>,
}

fn default_vault_buyback_size_reference_units() -> BTreeMap<String, i64> {
    BTreeMap::from([
        ("high".to_string(), 8),
        ("medium".to_string(), 4),
        ("low".to_string(), 2),
    ])
}

impl Default for TapeImpactValuation {
    fn default() -> Self {
        Self {
            base_impact_bps: 2_500,
            min_impact_cents: 1,
            max_print_impact_bps: 250,
            max_size_ratio_bps: 50_000,
            size_reference_units: BTreeMap::from([
                ("high".to_string(), 200),
                ("medium".to_string(), 80),
                ("low".to_string(), 25),
            ]),
            vault_buyback_size_reference_units: default_vault_buyback_size_reference_units(),
            venue_weights_bps: BTreeMap::from([
                ("market".to_string(), 10_000),
                ("vault_retail".to_string(), 8_000),
                ("vault_buyback".to_string(), 10_000),
                ("exchange".to_string(), 5_000),
                ("wanted".to_string(), 5_000),
                ("otc".to_string(), 4_000),
                ("quiet".to_string(), 0),
                ("bundle".to_string(), 4_000),
                ("auction".to_string(), 5_000),
                ("liquidation".to_string(), 6_000),
            ]),
        }
    }
}

/// Fair Value Mark blend parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FvmValuation {
    /// Minimum FVM price in cents.
    pub min_cents: i64,
    /// Maximum market weight (bps) per liquidity tier.
    pub liquidity_weights_bps: BTreeMap<String, i64>,
    /// Base confidence score (bps) per liquidity tier.
    pub liquidity_confidence_bps: BTreeMap<String, i64>,
    /// Relative weight of one-sided book quotes (bps of the two-sided weight).
    pub one_sided_quote_weight_bps: i64,
    /// Quote influence is clamped to this deviation from reference (bps).
    pub max_quote_deviation_bps: i64,
    /// Maximum FVM move per game tick (bps of the tick-start FVM).
    pub max_tick_move_bps: i64,
    /// Optional Vault quote weight (bps); ignored when the vault quote is absent.
    pub vault_weight_bps: i64,
    /// Hard cap for the attribute premium hook (bps).
    pub attribute_premium_cap_bps: i64,
}

impl Default for FvmValuation {
    fn default() -> Self {
        Self {
            min_cents: 1,
            liquidity_weights_bps: BTreeMap::from([
                ("high".to_string(), 4_000),
                ("medium".to_string(), 2_500),
                ("low".to_string(), 1_000),
            ]),
            liquidity_confidence_bps: BTreeMap::from([
                ("high".to_string(), 8_000),
                ("medium".to_string(), 5_000),
                ("low".to_string(), 2_500),
            ]),
            one_sided_quote_weight_bps: 2_500,
            max_quote_deviation_bps: 1_500,
            max_tick_move_bps: 300,
            vault_weight_bps: 2_000,
            attribute_premium_cap_bps: 1_500,
        }
    }
}

impl MarketConfig {
    /// Validates order-book, ladder and tape anchors.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.tick_candle_history_ticks == 0
            || self.recent_trades_limit == 0
            || self.tape_history_entries == 0
            || self.big_print_threshold_cents <= 0
            || self.ladder_min_steps < 2
            || self.ladder_max_steps < self.ladder_min_steps
        {
            return Err(invalid_config("invalid market configuration anchors"));
        }
        Ok(())
    }
}

impl ValuationConfig {
    /// Validates reference, tape-impact and FVM minimum prices.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.reference.min_price_cents <= 0
            || self.fvm.min_cents <= 0
            || self.tape_impact.min_impact_cents <= 0
        {
            return Err(invalid_config("valuation minimum prices must be positive"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{FvmValuation, MarketConfig, TapeImpactValuation, ValuationConfig};
    use crate::error::DomainError;

    fn assert_invalid_market(mutate: impl FnOnce(&mut MarketConfig)) {
        let mut market = MarketConfig::default();
        mutate(&mut market);
        assert_eq!(
            market.validate().expect_err("market should be invalid"),
            DomainError::InvalidConfig("invalid market configuration anchors".to_string())
        );
    }

    fn assert_invalid_valuation(mutate: impl FnOnce(&mut ValuationConfig)) {
        let mut valuation = ValuationConfig::default();
        mutate(&mut valuation);
        assert_eq!(
            valuation
                .validate()
                .expect_err("valuation should be invalid"),
            DomainError::InvalidConfig("valuation minimum prices must be positive".to_string())
        );
    }

    #[test]
    fn market_validation_preserves_rules_and_messages() {
        assert!(MarketConfig::default().validate().is_ok());
        assert_invalid_market(|market| market.tick_candle_history_ticks = 0);
        assert_invalid_market(|market| market.recent_trades_limit = 0);
        assert_invalid_market(|market| market.tape_history_entries = 0);
        assert_invalid_market(|market| market.big_print_threshold_cents = 0);
        assert_invalid_market(|market| market.ladder_min_steps = 1);
        assert_invalid_market(|market| market.ladder_max_steps = 1);
    }

    #[test]
    fn valuation_validation_preserves_rules_and_messages() {
        assert!(ValuationConfig::default().validate().is_ok());
        assert_invalid_valuation(|valuation| valuation.reference.min_price_cents = 0);
        assert_invalid_valuation(|valuation| valuation.fvm.min_cents = -1);
        assert_invalid_valuation(|valuation| valuation.tape_impact.min_impact_cents = 0);
    }

    #[test]
    fn market_config_decodes_partial_legacy_json_with_defaults() {
        let empty: MarketConfig = serde_json::from_str("{}").expect("empty market config");
        assert_eq!(empty, MarketConfig::default());
        let partial: MarketConfig =
            serde_json::from_str(r#"{"big_print_threshold_cents":12345}"#).expect("partial");
        assert_eq!(partial.big_print_threshold_cents, 12_345);
        assert_eq!(
            partial.tick_candle_history_ticks,
            MarketConfig::default().tick_candle_history_ticks
        );
        assert_eq!(
            partial.iceberg_min_tip_qty,
            MarketConfig::default().iceberg_min_tip_qty
        );
    }

    #[test]
    fn valuation_subsections_roundtrip_with_defaults() {
        let valuation: ValuationConfig = serde_json::from_str("{}").expect("empty valuation");
        assert_eq!(valuation, ValuationConfig::default());
        let encoded = serde_json::to_value(&valuation).expect("encode");
        let decoded: ValuationConfig = serde_json::from_value(encoded).expect("decode");
        assert_eq!(decoded, valuation);
        let fvm: FvmValuation =
            serde_json::from_value(serde_json::to_value(FvmValuation::default()).unwrap())
                .expect("fvm roundtrip");
        assert_eq!(fvm.min_cents, 1);
    }

    #[test]
    fn tape_impact_buyback_defaults_and_legacy_field_serde_default() {
        let defaults = TapeImpactValuation::default();
        assert_eq!(
            defaults.venue_weights_bps.get("vault_buyback"),
            Some(&10_000)
        );
        assert_eq!(
            defaults.vault_buyback_size_reference_units,
            BTreeMap::from([
                ("high".to_string(), 8),
                ("medium".to_string(), 4),
                ("low".to_string(), 2),
            ])
        );
        let legacy = serde_json::json!({
            "base_impact_bps": 2500,
            "min_impact_cents": 1,
            "max_print_impact_bps": 250,
            "max_size_ratio_bps": 50_000,
            "size_reference_units": {"high": 200, "medium": 80, "low": 25},
            "venue_weights_bps": {"vault_buyback": 6_000}
        });
        let decoded: TapeImpactValuation = serde_json::from_value(legacy).expect("legacy impact");
        assert_eq!(
            decoded.vault_buyback_size_reference_units,
            defaults.vault_buyback_size_reference_units
        );
        assert_eq!(decoded.venue_weights_bps.get("vault_buyback"), Some(&6_000));
    }
}
