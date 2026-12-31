//! `booms` configuration section: deterministic category/collection boom
//! scheduler anchors (Batch P).

use serde::{Deserialize, Serialize};

use crate::content::config::{invalid_config, is_valid_range};
use crate::error::DomainError;

/// `booms` section (Batch P deterministic category/collection boom scheduler).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoomsConfig {
    /// Enable the deterministic boom scheduler.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Cadence between scheduled booms in game ms.
    #[serde(default = "default_boom_cadence")]
    pub cadence_ms: u64,
    /// Boom duration range `[min, max]` in game ms (template bounds also apply).
    #[serde(default = "default_boom_duration_range")]
    pub duration_range_ms: Vec<u64>,
    /// Maximum simultaneous active booms.
    #[serde(default = "default_boom_max_active")]
    pub max_active: u8,
    /// Per-template cooldown in game ms.
    #[serde(default = "default_boom_cooldown")]
    pub cooldown_ms: u64,
    /// Chance in bps that a boom is followed by a correction/bust event.
    #[serde(default = "default_bust_chance")]
    pub bust_chance_bps: u64,
    /// Delay after world load before the first boom (0 = immediately).
    #[serde(default)]
    pub first_boom_delay_ms: u64,
}

const fn default_true() -> bool {
    true
}
const fn default_boom_cadence() -> u64 {
    21_600_000
}
fn default_boom_duration_range() -> Vec<u64> {
    vec![43_200_000, 129_600_000]
}
const fn default_boom_max_active() -> u8 {
    2
}
const fn default_boom_cooldown() -> u64 {
    172_800_000
}
const fn default_bust_chance() -> u64 {
    5_000
}

impl Default for BoomsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cadence_ms: default_boom_cadence(),
            duration_range_ms: default_boom_duration_range(),
            max_active: default_boom_max_active(),
            cooldown_ms: default_boom_cooldown(),
            bust_chance_bps: default_bust_chance(),
            first_boom_delay_ms: 0,
        }
    }
}

impl BoomsConfig {
    /// Validates boom cadence, duration and chance anchors.
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.cadence_ms == 0
            || self.max_active == 0
            || !is_valid_range(&self.duration_range_ms, true)
            || self.bust_chance_bps > 10_000
        {
            return Err(invalid_config("invalid booms configuration anchors"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::BoomsConfig;
    use crate::error::DomainError;

    fn assert_invalid(mutate: impl FnOnce(&mut BoomsConfig)) {
        let mut booms = BoomsConfig::default();
        mutate(&mut booms);
        assert_eq!(
            booms.validate().expect_err("booms should be invalid"),
            DomainError::InvalidConfig("invalid booms configuration anchors".to_string())
        );
    }

    #[test]
    fn boom_validation_preserves_rules_and_messages() {
        assert!(BoomsConfig::default().validate().is_ok());
        assert_invalid(|booms| booms.cadence_ms = 0);
        assert_invalid(|booms| booms.max_active = 0);
        assert_invalid(|booms| booms.duration_range_ms = vec![1]);
        assert_invalid(|booms| booms.duration_range_ms = vec![0, 10]);
        assert_invalid(|booms| booms.duration_range_ms = vec![10, 10]);
        assert_invalid(|booms| booms.duration_range_ms = vec![20, 10]);
        assert_invalid(|booms| booms.bust_chance_bps = 10_001);

        let boundaries = BoomsConfig {
            duration_range_ms: vec![10, 11],
            bust_chance_bps: 10_000,
            ..BoomsConfig::default()
        };
        assert!(boundaries.validate().is_ok());
    }

    #[test]
    fn booms_default_when_empty_and_accepts_partial_overrides() {
        let empty: BoomsConfig = serde_json::from_value(json!({})).expect("empty booms");
        assert_eq!(empty, BoomsConfig::default());
        assert!(empty.enabled);
        assert_eq!(empty.cadence_ms, 21_600_000);
        assert_eq!(empty.duration_range_ms, vec![43_200_000, 129_600_000]);
        assert_eq!(empty.bust_chance_bps, 5_000);
        assert_eq!(empty.first_boom_delay_ms, 0);

        let partial: BoomsConfig = serde_json::from_value(json!({
            "enabled": false,
            "first_boom_delay_ms": 60_000
        }))
        .expect("partial booms");
        assert!(!partial.enabled);
        assert_eq!(partial.first_boom_delay_ms, 60_000);
        assert_eq!(partial.max_active, 2);
    }
}
