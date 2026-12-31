//! Difficulty, fee tier and locker-independent profile configuration.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::invalid_config;
use crate::enums::{Difficulty, Wallet};
use crate::error::DomainError;
use crate::money::{Bps, Micro, Money};

/// One seller-fee tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeeTier {
    /// Upper gross bound in cents (exclusive); `None` means unbounded.
    pub below_gross_cents: Option<i64>,
    /// Fee rate in basis points.
    pub rate_bps: u64,
}

/// Per-difficulty profile from `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DifficultyProfile {
    /// Display name.
    pub name: String,
    /// Short English description shown in the profile picker.
    pub description: String,
    /// Starting Market Balance in cents.
    pub starting_market_cents: i64,
    /// Starting Vault Balance in cents.
    pub starting_vault_cents: i64,
    /// Ordered seller-fee tiers; the first tier whose bound exceeds gross wins.
    pub seller_fee_tiers: Vec<FeeTier>,
    /// VAULT730 listing markup over Steam Price in bps.
    pub vault_base_markup_bps: u64,
    /// VAULT730 buyback margin in bps.
    pub vault_base_buyback_margin_bps: u64,
    /// Bot activity multiplier in micro-units.
    pub bot_activity_multiplier_micro: u64,
    /// Market volatility multiplier in micro-units.
    pub volatility_multiplier_micro: u64,
    /// Event frequency multiplier in micro-units.
    pub event_frequency_multiplier_micro: u64,
    /// Inclusive promo discount range in bps.
    pub promo_discount_range_bps: Vec<u64>,
    /// Promo stock multiplier in micro-units.
    pub promo_stock_multiplier_micro: u64,
    /// Quest cash reward multiplier in micro-units.
    pub quest_cash_reward_multiplier_micro: u64,
    /// Contact trust threshold multiplier in micro-units.
    pub trust_threshold_multiplier_micro: u64,
    /// Vault intake capacity multiplier in micro-units.
    pub intake_capacity_multiplier_micro: u64,
}

impl DifficultyProfile {
    /// Starting balance for `wallet` in cents.
    #[must_use]
    pub const fn starting_balance(&self, wallet: Wallet) -> Money {
        match wallet {
            Wallet::Market => Money::from_cents(self.starting_market_cents),
            Wallet::Vault => Money::from_cents(self.starting_vault_cents),
        }
    }

    /// Seller fee rate for a gross sale of `gross_cents`.
    #[must_use]
    pub fn seller_fee_bps(&self, gross_cents: i64) -> Bps {
        for tier in &self.seller_fee_tiers {
            if tier
                .below_gross_cents
                .is_none_or(|bound| gross_cents < bound)
            {
                return Bps::from_bps(i64::try_from(tier.rate_bps).unwrap_or(i64::MAX));
            }
        }
        Bps::ZERO
    }

    /// Quest cash reward after the difficulty multiplier (half-up cents).
    #[must_use]
    pub fn quest_cash_reward(&self, base_cents: Money) -> Option<Money> {
        base_cents.apply_micro(Micro::from_micro(
            i64::try_from(self.quest_cash_reward_multiplier_micro).ok()?,
        ))
    }

    /// Scales a base trust threshold by the difficulty multiplier.
    #[must_use]
    pub fn trust_threshold(&self, base_xp: i64) -> Option<i64> {
        Micro::from_micro(i64::try_from(self.trust_threshold_multiplier_micro).ok()?)
            .apply_i64(base_xp)
    }
}

/// Validates every required difficulty profile in `Difficulty::ALL` order.
pub(crate) fn validate_profiles(
    profiles: &BTreeMap<String, DifficultyProfile>,
) -> Result<(), DomainError> {
    for difficulty in Difficulty::ALL {
        let Some(profile) = profiles.get(difficulty.as_str()) else {
            return Err(invalid_config(format!(
                "difficulty `{difficulty}` missing from config"
            )));
        };
        if profile.starting_market_cents < 0 || profile.starting_vault_cents < 0 {
            return Err(invalid_config(format!(
                "difficulty `{difficulty}` has negative starting balances"
            )));
        }
        if profile.seller_fee_tiers.is_empty() {
            return Err(invalid_config(format!(
                "difficulty `{difficulty}` has no seller fee tiers"
            )));
        }
        if profile
            .seller_fee_tiers
            .last()
            .is_some_and(|tier| tier.below_gross_cents.is_some())
        {
            return Err(invalid_config(format!(
                "difficulty `{difficulty}` seller fee tiers must end with an unbounded tier"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{DifficultyProfile, FeeTier, validate_profiles};
    use crate::enums::Difficulty;
    use crate::error::DomainError;

    fn profile() -> DifficultyProfile {
        DifficultyProfile {
            name: "Test".to_string(),
            description: "Test difficulty".to_string(),
            starting_market_cents: 100_000,
            starting_vault_cents: 100_000,
            seller_fee_tiers: vec![FeeTier {
                below_gross_cents: None,
                rate_bps: 300,
            }],
            vault_base_markup_bps: 1_000,
            vault_base_buyback_margin_bps: 1_200,
            bot_activity_multiplier_micro: 1_000_000,
            volatility_multiplier_micro: 1_000_000,
            event_frequency_multiplier_micro: 1_000_000,
            promo_discount_range_bps: vec![3_000, 5_000],
            promo_stock_multiplier_micro: 1_500_000,
            quest_cash_reward_multiplier_micro: 1_250_000,
            trust_threshold_multiplier_micro: 1_000_000,
            intake_capacity_multiplier_micro: 1_000_000,
        }
    }

    fn profiles() -> BTreeMap<String, DifficultyProfile> {
        Difficulty::ALL
            .into_iter()
            .map(|difficulty| (difficulty.as_str().to_string(), profile()))
            .collect()
    }

    fn assert_invalid(profiles: &BTreeMap<String, DifficultyProfile>, expected: &str) {
        assert_eq!(
            validate_profiles(profiles).expect_err("profiles should be invalid"),
            DomainError::InvalidConfig(expected.to_string())
        );
    }

    #[test]
    fn profile_validation_preserves_rules_order_and_messages() {
        let valid = profiles();
        assert!(validate_profiles(&valid).is_ok());

        let mut missing = profiles();
        missing.remove("casual");
        assert_invalid(&missing, "difficulty `casual` missing from config");

        let mut missing_standard = profiles();
        missing_standard.remove("standard");
        assert_invalid(
            &missing_standard,
            "difficulty `standard` missing from config",
        );

        let mut negative_market = profiles();
        negative_market
            .get_mut("casual")
            .expect("casual profile")
            .starting_market_cents = -1;
        assert_invalid(
            &negative_market,
            "difficulty `casual` has negative starting balances",
        );

        let mut negative_vault = profiles();
        negative_vault
            .get_mut("hardcore")
            .expect("hardcore profile")
            .starting_vault_cents = -1;
        assert_invalid(
            &negative_vault,
            "difficulty `hardcore` has negative starting balances",
        );

        let mut no_tiers = profiles();
        no_tiers
            .get_mut("hardcore")
            .expect("hardcore profile")
            .seller_fee_tiers
            .clear();
        assert_invalid(&no_tiers, "difficulty `hardcore` has no seller fee tiers");

        let mut bounded = profiles();
        bounded
            .get_mut("standard")
            .expect("standard profile")
            .seller_fee_tiers = vec![
            FeeTier {
                below_gross_cents: None,
                rate_bps: 500,
            },
            FeeTier {
                below_gross_cents: Some(100_000),
                rate_bps: 300,
            },
        ];
        assert_invalid(
            &bounded,
            "difficulty `standard` seller fee tiers must end with an unbounded tier",
        );
    }

    #[test]
    fn difficulty_profile_roundtrips_with_null_and_bounded_fee_tiers() {
        let value = json!({
            "name": "Standard",
            "description": "Balanced",
            "starting_market_cents": 35_000,
            "starting_vault_cents": 35_000,
            "seller_fee_tiers": [
                {"below_gross_cents": 100_000, "rate_bps": 500},
                {"below_gross_cents": null, "rate_bps": 300}
            ],
            "vault_base_markup_bps": 1_600,
            "vault_base_buyback_margin_bps": 1_800,
            "bot_activity_multiplier_micro": 1_000_000,
            "volatility_multiplier_micro": 1_000_000,
            "event_frequency_multiplier_micro": 1_000_000,
            "promo_discount_range_bps": [1_500, 4_500],
            "promo_stock_multiplier_micro": 1_000_000,
            "quest_cash_reward_multiplier_micro": 1_000_000,
            "trust_threshold_multiplier_micro": 1_000_000,
            "intake_capacity_multiplier_micro": 1_000_000
        });
        let profile: DifficultyProfile =
            serde_json::from_value(value.clone()).expect("difficulty profile");
        assert_eq!(profile.seller_fee_tiers.len(), 2);
        assert_eq!(serde_json::to_value(&profile).expect("encode"), value);
    }
}
