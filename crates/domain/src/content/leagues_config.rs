//! `leagues` configuration section (Task 9).

use serde::{Deserialize, Serialize};

/// `leagues` section (Task 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaguesConfig {
    /// Weeks in one season (8).
    #[serde(default = "default_season_weeks")]
    pub season_weeks: u8,
    /// Inclusive cohort size range (20..=30).
    #[serde(default = "default_cohort_range")]
    pub cohort_size_range: Vec<u16>,
    /// Fraction promoted each week in bps (2500 = top 25%).
    #[serde(default = "default_promote_ratio")]
    pub promote_ratio_bps: u32,
    /// Fraction demoted each week in bps (2000 = bottom 20%).
    #[serde(default = "default_demote_ratio")]
    pub demote_ratio_bps: u32,
    /// Minimum actions during a week to count as Active (1).
    #[serde(default = "default_inactivity_threshold")]
    pub inactivity_action_threshold: u32,
    /// Tiebreak order keys.
    #[serde(default = "default_tiebreak_order")]
    pub tiebreak_order: Vec<String>,
    /// Ordered divisions.
    #[serde(default = "default_league_divisions")]
    pub divisions: Vec<LeagueDivisionConfig>,
}

/// One league division entry from config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeagueDivisionConfig {
    /// Division id.
    pub id: String,
    /// Ascending display/skill order (1 = lowest).
    pub order: u32,
}

const fn default_season_weeks() -> u8 {
    8
}
fn default_cohort_range() -> Vec<u16> {
    vec![20, 30]
}
const fn default_promote_ratio() -> u32 {
    2_500
}
const fn default_demote_ratio() -> u32 {
    2_000
}
const fn default_inactivity_threshold() -> u32 {
    1
}
fn default_tiebreak_order() -> Vec<String> {
    vec![
        "liquidation_value".to_string(),
        "lower_drawdown".to_string(),
        "achieved_earlier".to_string(),
    ]
}
fn default_league_divisions() -> Vec<LeagueDivisionConfig> {
    [
        "bronze",
        "silver",
        "gold",
        "platinum",
        "diamond",
        "vault_elite",
    ]
    .into_iter()
    .enumerate()
    .map(|(index, id)| LeagueDivisionConfig {
        id: id.to_string(),
        order: u32::try_from(index + 1).unwrap_or(1),
    })
    .collect()
}

impl Default for LeaguesConfig {
    fn default() -> Self {
        Self {
            season_weeks: default_season_weeks(),
            cohort_size_range: default_cohort_range(),
            promote_ratio_bps: default_promote_ratio(),
            demote_ratio_bps: default_demote_ratio(),
            inactivity_action_threshold: default_inactivity_threshold(),
            tiebreak_order: default_tiebreak_order(),
            divisions: default_league_divisions(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::LeaguesConfig;

    #[test]
    fn leagues_defaults_when_empty_and_accepts_partial_overrides() {
        let empty: LeaguesConfig = serde_json::from_value(json!({})).expect("empty leagues");
        assert_eq!(empty, LeaguesConfig::default());
        assert_eq!(empty.season_weeks, 8);
        assert_eq!(empty.cohort_size_range, vec![20, 30]);
        assert_eq!(empty.divisions.len(), 6);
        assert_eq!(empty.divisions[0].id, "bronze");
        assert_eq!(empty.divisions[0].order, 1);

        let partial: LeaguesConfig =
            serde_json::from_value(json!({"season_weeks": 4})).expect("partial leagues");
        assert_eq!(partial.season_weeks, 4);
        assert_eq!(partial.promote_ratio_bps, 2_500);
        assert_eq!(partial.tiebreak_order.len(), 3);
    }
}
