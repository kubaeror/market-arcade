//! `bots` configuration section: named ecosphere counts and finite capital
//! tiers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `bots` section: named ecosphere counts and finite capital tiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct BotsConfig {
    /// Active counts keyed by difficulty then archetype.
    #[serde(default)]
    pub counts: BTreeMap<String, BTreeMap<String, u8>>,
    /// Capital tiers (tier, min/max cents, difficulty multiplier micro).
    #[serde(default)]
    pub capital_tiers: Vec<CapitalTierConfig>,
}

/// One bot capital tier entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapitalTierConfig {
    /// Tier number (1–4).
    pub tier: u8,
    /// Inclusive minimum net worth in cents.
    pub min_cents: i64,
    /// Inclusive maximum net worth in cents.
    pub max_cents: i64,
    /// Difficulty multiplier in micro-units.
    #[serde(default)]
    pub difficulty_multiplier_micro: BTreeMap<String, u64>,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{BotsConfig, CapitalTierConfig};

    #[test]
    fn bots_default_when_empty_and_accepts_partial_overrides() {
        let empty: BotsConfig = serde_json::from_value(json!({})).expect("empty bots");
        assert_eq!(empty, BotsConfig::default());
        assert!(empty.counts.is_empty());
        assert!(empty.capital_tiers.is_empty());

        let partial: BotsConfig = serde_json::from_value(json!({
            "counts": {"standard": {"trader": 4}},
            "capital_tiers": [{"tier": 1, "min_cents": 0, "max_cents": 100_000}]
        }))
        .expect("partial bots");
        assert_eq!(partial.counts["standard"]["trader"], 4);
        assert_eq!(partial.capital_tiers.len(), 1);
        assert_eq!(partial.capital_tiers[0].tier, 1);
        assert!(
            partial.capital_tiers[0]
                .difficulty_multiplier_micro
                .is_empty()
        );

        let tier = CapitalTierConfig {
            tier: 2,
            min_cents: 100_000,
            max_cents: 500_000,
            difficulty_multiplier_micro: BTreeMap::from([("standard".to_string(), 1_000_000)]),
        };
        let encoded = serde_json::to_value(&tier).expect("encode");
        assert_eq!(
            serde_json::from_value::<CapitalTierConfig>(encoded).expect("decode"),
            tier
        );
    }
}
