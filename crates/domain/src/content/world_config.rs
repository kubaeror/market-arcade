//! World bootstrap config anchors: clock, session, locks, risk caps,
//! locker defaults and legacy fee rules. Every default matches the committed
//! `data/content/config.json` so legacy snapshots keep working.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::invalid_config;
use crate::error::DomainError;

/// `clock` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockConfig {
    /// Length of one game tick in milliseconds (300 000 = 5 minutes).
    pub tick_ms: u64,
    /// Allowed online speed multipliers (1, 5, 10, 25, 100, 250, 1000).
    pub speed_presets: Vec<u64>,
    /// Default speed when a session starts.
    #[serde(default = "default_speed")]
    pub default_speed: u64,
    /// Offline catch-up speed (always 1).
    #[serde(default = "default_speed")]
    pub offline_catchup_speed: u64,
}

const fn default_speed() -> u64 {
    1
}

/// `session` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionConfig {
    /// Expected heartbeat interval in real seconds.
    pub heartbeat_seconds: u64,
    /// Session ends after this many real seconds without a heartbeat.
    pub inactive_end_seconds: u64,
}

/// `locks` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocksConfig {
    /// Purchase lock in game milliseconds.
    pub purchase_lock_ms: u64,
    /// Reward/container/trade-up/armory lock in game milliseconds.
    pub reward_lock_ms: u64,
    /// Offer expiry in game milliseconds.
    pub offer_expiry_ms: u64,
    /// Default trade lock multiplier in bps (10 000 = 1.0).
    pub trade_lock_multiplier_default_bps: u64,
}

/// `risk_caps` section (market order/basket limits and position guards).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiskCapsConfig {
    /// Max position share of float in bps.
    #[serde(default = "default_max_share")]
    pub max_position_share_of_float_bps: u64,
    /// Max units per order.
    #[serde(default = "default_max_order_units")]
    pub max_order_units: u64,
    /// Max basket legs.
    #[serde(default = "default_max_basket_legs")]
    pub max_basket_legs: u8,
    /// Max pending orders per owner.
    #[serde(default = "default_max_pending_orders")]
    pub max_pending_orders: u64,
    /// Liquidation net-worth hysteresis in bps.
    #[serde(default = "default_hysteresis")]
    pub liquidation_net_worth_hysteresis_bps: u64,
}

const fn default_max_share() -> u64 {
    9_000
}
const fn default_max_order_units() -> u64 {
    1_000
}
const fn default_max_basket_legs() -> u8 {
    10
}
const fn default_max_pending_orders() -> u64 {
    200
}
const fn default_hysteresis() -> u64 {
    8_000
}

impl Default for RiskCapsConfig {
    fn default() -> Self {
        Self {
            max_position_share_of_float_bps: default_max_share(),
            max_order_units: default_max_order_units(),
            max_basket_legs: default_max_basket_legs(),
            max_pending_orders: default_max_pending_orders(),
            liquidation_net_worth_hysteresis_bps: default_hysteresis(),
        }
    }
}

/// Default locker templates and limits from `lockers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockerRules {
    /// Default lockers created for every new profile.
    pub default_lockers: Vec<LockerTemplate>,
    /// Maximum lockers per profile.
    pub max_lockers: u32,
    /// Maximum auto-file rules per profile.
    pub max_auto_file_rules: u32,
    /// Default auto-file rules (currently empty).
    #[serde(default)]
    pub default_auto_file_rules: Vec<Value>,
}

/// One default locker template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockerTemplate {
    /// Display name.
    pub name: String,
    /// Icon key.
    pub icon: String,
    /// `#rrggbb` accent color.
    pub color: String,
}

/// `fees` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeeRules {
    /// Exchange commission in bps.
    pub exchange_commission_bps: u64,
    /// Wanted Board commission in bps.
    pub wanted_commission_bps: u64,
    /// Inclusive OTC commission range in bps.
    pub otc_commission_range_bps: Vec<u64>,
}

impl ClockConfig {
    /// Validates clock tick and speed anchors.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.tick_ms == 0 {
            return Err(invalid_config("clock.tick_ms must be positive"));
        }
        if self.speed_presets.is_empty() {
            return Err(invalid_config("clock.speed_presets must not be empty"));
        }
        if !self.speed_presets.contains(&1) {
            return Err(invalid_config("clock.speed_presets must include 1"));
        }
        if self.speed_presets.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid_config(
                "clock.speed_presets must be strictly ascending",
            ));
        }
        if self.speed_presets.iter().any(|speed| *speed > self.tick_ms) {
            return Err(invalid_config(
                "clock.speed_presets must not exceed clock.tick_ms",
            ));
        }
        if self.offline_catchup_speed != 1 {
            return Err(invalid_config("clock.offline_catchup_speed must be 1"));
        }
        Ok(())
    }
}

impl SessionConfig {
    /// Validates heartbeat and inactivity anchors.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.heartbeat_seconds == 0 {
            return Err(invalid_config("session.heartbeat_seconds must be positive"));
        }
        if self.inactive_end_seconds < self.heartbeat_seconds {
            return Err(invalid_config(
                "session.inactive_end_seconds must be >= heartbeat_seconds",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ClockConfig, FeeRules, LockerRules, RiskCapsConfig, SessionConfig};
    use crate::error::DomainError;

    fn valid_clock() -> ClockConfig {
        ClockConfig {
            tick_ms: 300_000,
            speed_presets: vec![1, 5],
            default_speed: 1,
            offline_catchup_speed: 1,
        }
    }

    fn valid_session() -> SessionConfig {
        SessionConfig {
            heartbeat_seconds: 10,
            inactive_end_seconds: 30,
        }
    }

    fn assert_invalid_clock(mutate: impl FnOnce(&mut ClockConfig), expected: &str) {
        let mut clock = valid_clock();
        mutate(&mut clock);
        assert_eq!(
            clock.validate().expect_err("clock should be invalid"),
            DomainError::InvalidConfig(expected.to_string())
        );
    }

    fn assert_invalid_session(mutate: impl FnOnce(&mut SessionConfig), expected: &str) {
        let mut session = valid_session();
        mutate(&mut session);
        assert_eq!(
            session.validate().expect_err("session should be invalid"),
            DomainError::InvalidConfig(expected.to_string())
        );
    }

    #[test]
    fn clock_validation_preserves_rules_and_messages() {
        assert!(valid_clock().validate().is_ok());
        assert_invalid_clock(|clock| clock.tick_ms = 0, "clock.tick_ms must be positive");
        assert_invalid_clock(
            |clock| clock.speed_presets.clear(),
            "clock.speed_presets must not be empty",
        );
        assert_invalid_clock(
            |clock| clock.speed_presets = vec![5],
            "clock.speed_presets must include 1",
        );
        assert_invalid_clock(
            |clock| clock.speed_presets = vec![1, 5, 5],
            "clock.speed_presets must be strictly ascending",
        );
        assert_invalid_clock(
            |clock| {
                clock.tick_ms = 10;
                clock.speed_presets = vec![1, 5, 11];
            },
            "clock.speed_presets must not exceed clock.tick_ms",
        );
        assert_invalid_clock(
            |clock| clock.offline_catchup_speed = 2,
            "clock.offline_catchup_speed must be 1",
        );
    }

    #[test]
    fn session_validation_preserves_rules_and_messages() {
        assert!(valid_session().validate().is_ok());
        assert_invalid_session(
            |session| session.heartbeat_seconds = 0,
            "session.heartbeat_seconds must be positive",
        );
        assert_invalid_session(
            |session| session.inactive_end_seconds = 9,
            "session.inactive_end_seconds must be >= heartbeat_seconds",
        );
        let mut equal = valid_session();
        equal.inactive_end_seconds = equal.heartbeat_seconds;
        assert!(equal.validate().is_ok());
    }

    #[test]
    fn risk_caps_defaults_when_empty_and_accepts_partial_overrides() {
        let empty: RiskCapsConfig = serde_json::from_value(json!({})).expect("empty risk caps");
        assert_eq!(empty, RiskCapsConfig::default());
        let partial: RiskCapsConfig =
            serde_json::from_value(json!({"max_basket_legs": 4})).expect("partial risk caps");
        assert_eq!(partial.max_basket_legs, 4);
        assert_eq!(partial.max_order_units, 1_000);
        assert_eq!(partial.liquidation_net_worth_hysteresis_bps, 8_000);
    }

    #[test]
    fn clock_defaults_speed_anchors_when_omitted() {
        let clock: ClockConfig = serde_json::from_value(json!({
            "tick_ms": 300_000,
            "speed_presets": [1, 5]
        }))
        .expect("partial clock");
        assert_eq!(clock.default_speed, 1);
        assert_eq!(clock.offline_catchup_speed, 1);
    }

    #[test]
    fn locker_rules_default_auto_file_rules_and_fee_rules_decode() {
        let lockers: LockerRules = serde_json::from_value(json!({
            "default_lockers": [],
            "max_lockers": 8,
            "max_auto_file_rules": 4
        }))
        .expect("locker rules");
        assert!(lockers.default_auto_file_rules.is_empty());

        let fees: FeeRules = serde_json::from_value(json!({
            "exchange_commission_bps": 300,
            "wanted_commission_bps": 0,
            "otc_commission_range_bps": [100, 500]
        }))
        .expect("fee rules");
        assert_eq!(fees.otc_commission_range_bps, vec![100, 500]);
    }
}
