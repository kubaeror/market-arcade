//! `armory` configuration section: pass price, credit math, rotation and XP
//! caps.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{invalid_config, is_valid_range};
use crate::error::DomainError;

/// `armory` section: pass price, credit math, rotation and XP caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmoryConfig {
    /// Armory Pass price in cents (default 999 = $9.99).
    #[serde(default = "default_armory_pass_price")]
    pub pass_price_cents: i64,
    /// Maximum concurrent active passes.
    #[serde(default = "default_armory_max_active")]
    pub max_active_passes: u8,
    /// Credits earned per completed pass.
    #[serde(default = "default_armory_credits")]
    pub credits_per_pass: u8,
    /// XP required per Armory credit.
    #[serde(default = "default_armory_xp_per_credit")]
    pub xp_per_credit: u64,
    /// Rotation length in weeks.
    #[serde(default = "default_armory_rotation_weeks")]
    pub rotation_weeks: u8,
    /// Inclusive offer cost range in credits.
    #[serde(default = "default_armory_cost_range")]
    pub offer_cost_credits_range: Vec<u8>,
    /// Inclusive per-profile redemption limit range.
    #[serde(default = "default_armory_limit_range")]
    pub offer_profile_limit_range: Vec<u8>,
    /// Minimum live/reference FVM in cents eligible for an Armory offer.
    #[serde(default = "default_armory_min_fvm")]
    pub offer_min_fvm_cents: i64,
    /// Maximum live/reference FVM in cents eligible for an Armory offer.
    #[serde(default = "default_armory_max_fvm")]
    pub offer_max_fvm_cents: i64,
    /// Target offer FVM value per credit in cents (`credits = ceil(FVM / target)`).
    #[serde(default = "default_armory_target_value_per_credit")]
    pub offer_target_value_per_credit_cents: i64,
    /// Maximum gross offer EV per pass in bps of `pass_price_cents`.
    #[serde(default = "default_armory_max_ev_bps_per_pass")]
    pub offer_max_ev_bps_per_pass: u64,
    /// Maximum total redeemable FVM (`FVM * profile_limit`) per offer/profile.
    #[serde(default = "default_armory_max_profile_redeemable_fvm")]
    pub offer_max_profile_redeemable_fvm_cents: i64,
    /// Reward lock applied to redeemed offers in game milliseconds.
    #[serde(default = "default_armory_redeem_lock")]
    pub redeem_lock_ms: u64,
    /// Daily XP caps per event type (`trade`, `quest`, `contract`, `opening`, `trade_up`, `craft`).
    #[serde(default = "default_armory_xp_caps")]
    pub xp_event_caps_per_day: BTreeMap<String, u64>,
    /// Per-offer redemption limit for non-profile actors/bots per rotation.
    #[serde(default = "default_bot_offer_limit")]
    pub bot_redemption_limit_per_offer: u8,
    /// Total redemption units per non-profile actor/bot per rotation.
    #[serde(default = "default_bot_rotation_limit")]
    pub bot_redemption_limit_per_rotation: u64,
}

const fn default_armory_pass_price() -> i64 {
    999
}
const fn default_armory_max_active() -> u8 {
    5
}
const fn default_armory_credits() -> u8 {
    40
}
const fn default_armory_xp_per_credit() -> u64 {
    100
}
const fn default_armory_rotation_weeks() -> u8 {
    4
}
fn default_armory_cost_range() -> Vec<u8> {
    vec![5, 40]
}
fn default_armory_limit_range() -> Vec<u8> {
    vec![5, 20]
}
const fn default_armory_min_fvm() -> i64 {
    100
}
const fn default_armory_max_fvm() -> i64 {
    800
}
const fn default_armory_target_value_per_credit() -> i64 {
    20
}
const fn default_armory_max_ev_bps_per_pass() -> u64 {
    9_000
}
const fn default_armory_max_profile_redeemable_fvm() -> i64 {
    10_000
}
const fn default_armory_redeem_lock() -> u64 {
    21_600_000
}
const fn default_bot_offer_limit() -> u8 {
    10
}
const fn default_bot_rotation_limit() -> u64 {
    40
}
fn default_armory_xp_caps() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("trade".to_string(), 1_000),
        ("quest".to_string(), 5_000),
        ("contract".to_string(), 3_000),
        ("opening".to_string(), 1_000),
        ("trade_up".to_string(), 1_000),
        ("craft".to_string(), 1_000),
    ])
}

impl Default for ArmoryConfig {
    fn default() -> Self {
        Self {
            pass_price_cents: default_armory_pass_price(),
            max_active_passes: default_armory_max_active(),
            credits_per_pass: default_armory_credits(),
            xp_per_credit: default_armory_xp_per_credit(),
            rotation_weeks: default_armory_rotation_weeks(),
            offer_cost_credits_range: default_armory_cost_range(),
            offer_profile_limit_range: default_armory_limit_range(),
            offer_min_fvm_cents: default_armory_min_fvm(),
            offer_max_fvm_cents: default_armory_max_fvm(),
            offer_target_value_per_credit_cents: default_armory_target_value_per_credit(),
            offer_max_ev_bps_per_pass: default_armory_max_ev_bps_per_pass(),
            offer_max_profile_redeemable_fvm_cents: default_armory_max_profile_redeemable_fvm(),
            redeem_lock_ms: default_armory_redeem_lock(),
            xp_event_caps_per_day: default_armory_xp_caps(),
            bot_redemption_limit_per_offer: default_bot_offer_limit(),
            bot_redemption_limit_per_rotation: default_bot_rotation_limit(),
        }
    }
}

impl ArmoryConfig {
    /// Validates pass, rotation, offer range and XP-cap anchors.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.pass_price_cents <= 0
            || self.max_active_passes == 0
            || self.credits_per_pass == 0
            || self.xp_per_credit == 0
            || self.rotation_weeks == 0
            || self.redeem_lock_ms == 0
            || !is_valid_range(&self.offer_cost_credits_range, false)
            || !is_valid_range(&self.offer_profile_limit_range, false)
            || self.bot_redemption_limit_per_offer == 0
            || self.bot_redemption_limit_per_rotation == 0
            || self.offer_min_fvm_cents <= 0
            || self.offer_max_fvm_cents < self.offer_min_fvm_cents
            || self.offer_target_value_per_credit_cents <= 0
            || self.offer_max_ev_bps_per_pass == 0
            || self.offer_max_ev_bps_per_pass > 10_000
            || self.offer_max_profile_redeemable_fvm_cents < self.offer_max_fvm_cents
        {
            return Err(invalid_config("invalid armory configuration anchors"));
        }
        let min_profile_limit =
            i64::from(self.offer_profile_limit_range.first().copied().unwrap_or(5));
        if i128::from(self.offer_max_profile_redeemable_fvm_cents)
            < i128::from(self.offer_max_fvm_cents) * i128::from(min_profile_limit)
        {
            return Err(invalid_config(
                "armory profile-redeemable FVM cap below min profile limit × max offer FVM",
            ));
        }
        let max_credits = i64::from(self.offer_cost_credits_range.get(1).copied().unwrap_or(40));
        let target = self.offer_target_value_per_credit_cents;
        if i128::from(self.offer_max_fvm_cents) > i128::from(max_credits) * i128::from(target) {
            return Err(invalid_config(
                "armory offer max FVM exceeds max credits × target value per credit",
            ));
        }
        let credits_per_pass = i64::from(self.credits_per_pass);
        if i128::from(credits_per_pass) * i128::from(target) * 10_000
            > i128::from(self.pass_price_cents) * i128::from(self.offer_max_ev_bps_per_pass)
        {
            return Err(invalid_config(
                "armory offer EV budget exceeds pass EV multiple",
            ));
        }
        for key in ["trade", "quest", "contract", "opening", "trade_up", "craft"] {
            if self.xp_event_caps_per_day.get(key).copied().unwrap_or(0) == 0 {
                return Err(invalid_config(format!(
                    "armory.xp_event_caps_per_day missing positive cap `{key}`"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::ArmoryConfig;
    use crate::error::DomainError;

    fn assert_invalid(mutate: impl FnOnce(&mut ArmoryConfig), expected: &str) {
        let mut armory = ArmoryConfig::default();
        mutate(&mut armory);
        assert_eq!(
            armory.validate().expect_err("armory should be invalid"),
            DomainError::InvalidConfig(expected.to_string())
        );
    }

    #[test]
    fn armory_validation_preserves_rules_and_messages() {
        assert!(ArmoryConfig::default().validate().is_ok());
        let anchors = "invalid armory configuration anchors";
        assert_invalid(|armory| armory.pass_price_cents = 0, anchors);
        assert_invalid(|armory| armory.max_active_passes = 0, anchors);
        assert_invalid(|armory| armory.credits_per_pass = 0, anchors);
        assert_invalid(|armory| armory.xp_per_credit = 0, anchors);
        assert_invalid(|armory| armory.rotation_weeks = 0, anchors);
        assert_invalid(|armory| armory.redeem_lock_ms = 0, anchors);
        assert_invalid(|armory| armory.offer_cost_credits_range = vec![5], anchors);
        assert_invalid(
            |armory| armory.offer_cost_credits_range = vec![0, 40],
            anchors,
        );
        assert_invalid(
            |armory| armory.offer_cost_credits_range = vec![41, 40],
            anchors,
        );
        assert_invalid(|armory| armory.offer_profile_limit_range = vec![5], anchors);
        assert_invalid(
            |armory| armory.offer_profile_limit_range = vec![0, 20],
            anchors,
        );
        assert_invalid(
            |armory| armory.offer_profile_limit_range = vec![21, 20],
            anchors,
        );
        assert_invalid(|armory| armory.bot_redemption_limit_per_offer = 0, anchors);
        assert_invalid(
            |armory| armory.bot_redemption_limit_per_rotation = 0,
            anchors,
        );
        assert_invalid(|armory| armory.offer_min_fvm_cents = 0, anchors);
        assert_invalid(|armory| armory.offer_max_fvm_cents = 99, anchors);
        assert_invalid(
            |armory| armory.offer_target_value_per_credit_cents = 0,
            anchors,
        );
        assert_invalid(|armory| armory.offer_max_ev_bps_per_pass = 0, anchors);
        assert_invalid(|armory| armory.offer_max_ev_bps_per_pass = 10_001, anchors);
        assert_invalid(
            |armory| armory.offer_max_profile_redeemable_fvm_cents = 799,
            anchors,
        );
        assert_invalid(
            |armory| armory.offer_max_fvm_cents = 801,
            "armory offer max FVM exceeds max credits × target value per credit",
        );
        assert_invalid(
            |armory| armory.pass_price_cents = 100,
            "armory offer EV budget exceeds pass EV multiple",
        );

        let equal_bounds = ArmoryConfig {
            offer_cost_credits_range: vec![5, 5],
            offer_profile_limit_range: vec![5, 5],
            offer_max_fvm_cents: 100,
            ..ArmoryConfig::default()
        };
        assert!(equal_bounds.validate().is_ok());
    }

    #[test]
    fn armory_validation_preserves_xp_cap_keys_and_order() {
        for key in ["trade", "quest", "contract", "opening", "trade_up", "craft"] {
            let mut armory = ArmoryConfig::default();
            armory.xp_event_caps_per_day.remove(key);
            assert_eq!(
                armory.validate().expect_err("armory should be invalid"),
                DomainError::InvalidConfig(format!(
                    "armory.xp_event_caps_per_day missing positive cap `{key}`"
                ))
            );
        }
        let mut zero_cap = ArmoryConfig::default();
        zero_cap
            .xp_event_caps_per_day
            .insert("quest".to_string(), 0);
        assert_eq!(
            zero_cap.validate().expect_err("armory should be invalid"),
            DomainError::InvalidConfig(
                "armory.xp_event_caps_per_day missing positive cap `quest`".to_string()
            )
        );
    }

    #[test]
    fn armory_defaults_when_empty_and_accepts_partial_overrides() {
        let empty: ArmoryConfig = serde_json::from_value(json!({})).expect("empty armory");
        assert_eq!(empty, ArmoryConfig::default());
        assert_eq!(empty.pass_price_cents, 999);
        assert_eq!(empty.offer_cost_credits_range, vec![5, 40]);
        assert_eq!(empty.offer_min_fvm_cents, 100);
        assert_eq!(empty.offer_max_fvm_cents, 800);
        assert_eq!(empty.offer_target_value_per_credit_cents, 20);
        assert_eq!(empty.offer_max_ev_bps_per_pass, 9_000);
        assert_eq!(empty.offer_max_profile_redeemable_fvm_cents, 10_000);
        assert_eq!(empty.xp_event_caps_per_day["quest"], 5_000);

        let partial: ArmoryConfig = serde_json::from_value(json!({
            "pass_price_cents": 1_200,
            "offer_cost_credits_range": [10, 50]
        }))
        .expect("partial armory");
        assert_eq!(partial.pass_price_cents, 1_200);
        assert_eq!(partial.offer_cost_credits_range, vec![10, 50]);
        assert_eq!(partial.offer_min_fvm_cents, 100);
        assert_eq!(partial.offer_max_fvm_cents, 800);
        assert_eq!(partial.max_active_passes, 5);
        assert_eq!(partial.bot_redemption_limit_per_rotation, 40);
    }
}
