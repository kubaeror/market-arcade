//! News diffusion, NPC rivalry, game-demand and calendar settings.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::agent::AGENT_ARCHETYPES;
use crate::error::DomainError;

use super::super::invalid_config;

/// Known scheduler venue keys accepted by calendar activity overrides.
pub const CALENDAR_VENUE_IDS: [&str; 12] = [
    "market",
    "vault",
    "exchange",
    "otc",
    "quiet",
    "wanted",
    "lots",
    "predictions",
    "circle",
    "games",
    "craft",
    "armory",
];

/// Hard upper bound for configured calendar activity multiplier maps.
pub const MAX_CALENDAR_MULTIPLIER_KEYS: usize = 32;
/// Hard upper bound for one calendar activity multiplier in bps (5x).
pub const MAX_CALENDAR_MULTIPLIER_BPS: u64 = 50_000;

/// News/analyst signal delivery, delay, noise and attention caps (T53/T56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationNewsDiffusionConfig {
    /// Enables heterogeneous signal diffusion.
    pub enabled: bool,
    /// Minimum delivery delay in game ticks.
    pub min_delay_ticks: u32,
    /// Maximum delivery delay in game ticks.
    pub max_delay_ticks: u32,
    /// Signal noise in bps.
    pub noise_bps: u64,
    /// Signals delivered per agent attention budget.
    pub attention_budget_per_agent: u8,
    /// Maximum signals generated per tick.
    pub max_signals_per_tick: u32,
    /// Maximum delivery records created by fan-out and processed per tick.
    pub max_deliveries_per_tick: u32,
    /// Maximum signal deliveries delivered to one agent per tick.
    pub max_signals_per_agent_per_tick: u8,
    /// Signal lifetime in game ticks.
    pub signal_ttl_ticks: u32,
    /// Maximum pending undelivered signals.
    pub max_pending_signals: u32,
    /// Maximum recipients per signal delivery.
    pub max_recipients_per_signal: u16,
}

impl Default for SimulationNewsDiffusionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_delay_ticks: 0,
            max_delay_ticks: 6,
            noise_bps: 1_500,
            attention_budget_per_agent: 8,
            max_signals_per_tick: 500,
            max_deliveries_per_tick: 2_000,
            max_signals_per_agent_per_tick: 4,
            signal_ttl_ticks: 144,
            max_pending_signals: 4_000,
            max_recipients_per_signal: 250,
        }
    }
}

impl SimulationNewsDiffusionConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.min_delay_ticks > self.max_delay_ticks {
            return Err(invalid_config(
                "simulation.news_diffusion.max_delay_ticks must be >= min_delay_ticks",
            ));
        }
        if self.noise_bps > 10_000 {
            return Err(invalid_config(
                "simulation.news_diffusion.noise_bps must be <= 10000",
            ));
        }
        if self.max_deliveries_per_tick == 0 {
            return Err(invalid_config(
                "simulation.news_diffusion.max_deliveries_per_tick must be positive",
            ));
        }
        if self.attention_budget_per_agent == 0
            || self.max_signals_per_tick == 0
            || self.max_signals_per_agent_per_tick == 0
            || self.max_signals_per_agent_per_tick > self.attention_budget_per_agent
            || self.signal_ttl_ticks == 0
            || self.max_pending_signals == 0
            || self.max_recipients_per_signal == 0
        {
            return Err(invalid_config(
                "simulation.news_diffusion attention/delivery caps are invalid",
            ));
        }
        Ok(())
    }
}

/// NPC rivalry tracking and challenge caps (T53/T56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationRivalryConfig {
    /// Enables NPC rivalry dynamics.
    pub enabled: bool,
    /// Maximum rivals tracked per agent.
    pub max_tracked_rivals_per_agent: u8,
    /// Maximum concurrent open challenges per agent.
    pub max_open_challenges_per_agent: u8,
    /// Maximum challenges issued per agent per day.
    pub max_challenges_per_day: u8,
    /// Rivalry score rolling window in game ticks.
    pub score_window_ticks: u32,
    /// Daily rivalry score decay in bps.
    pub score_decay_per_day_bps: u64,
    /// Maximum rivalry score change per tick in bps.
    pub max_score_delta_per_tick_bps: u64,
}

impl Default for SimulationRivalryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_tracked_rivals_per_agent: 12,
            max_open_challenges_per_agent: 2,
            max_challenges_per_day: 4,
            score_window_ticks: 2_016,
            score_decay_per_day_bps: 500,
            max_score_delta_per_tick_bps: 2_000,
        }
    }
}

impl SimulationRivalryConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.max_tracked_rivals_per_agent == 0
            || self.max_tracked_rivals_per_agent > 128
            || self.max_open_challenges_per_agent == 0
            || self.max_open_challenges_per_agent > self.max_tracked_rivals_per_agent
        {
            return Err(invalid_config(
                "simulation.rivalry.max_tracked_rivals_per_agent/max_open_challenges_per_agent must be positive with open <= tracked",
            ));
        }
        if self.max_challenges_per_day == 0 || self.max_challenges_per_day > 64 {
            return Err(invalid_config(
                "simulation.rivalry.max_challenges_per_day must be within 1..=64",
            ));
        }
        if self.score_window_ticks == 0
            || self.score_decay_per_day_bps > 10_000
            || self.max_score_delta_per_tick_bps > 10_000
        {
            return Err(invalid_config(
                "simulation.rivalry score window/bounds are invalid",
            ));
        }
        Ok(())
    }
}

/// NPC game-demand knobs (T54); game odds and player EV/RTP are untouched.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationGameDemandConfig {
    /// Enables NPC game demand simulation (staged false).
    pub enabled: bool,
    /// Enables NPC case-opening demand.
    pub cases_enabled: bool,
    /// Enables NPC battle demand.
    pub battles_enabled: bool,
    /// Enables NPC upgrader demand.
    pub upgrader_enabled: bool,
    /// Maximum NPC game actions per tick.
    pub max_npc_actions_per_tick: u32,
    /// Maximum game actions per agent per game day.
    pub max_actions_per_agent_per_day: u8,
    /// Maximum spend per single game action (cents).
    pub max_spend_per_action_cents: i64,
    /// Maximum daily NPC game spend per agent (cents).
    pub max_daily_spend_cents: i64,
    /// NPC demand EV scoring multiplier in micro-units (1.0 = 1,000,000).
    /// Applied only to NPC demand scoring; player game EV/RTP is unchanged.
    pub ev_calibration_micro: u64,
    /// Minimum EV edge in bps required before NPC demand reacts.
    pub min_ev_edge_bps: u64,
}

impl Default for SimulationGameDemandConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            cases_enabled: false,
            battles_enabled: false,
            upgrader_enabled: false,
            max_npc_actions_per_tick: 200,
            max_actions_per_agent_per_day: 8,
            max_spend_per_action_cents: 100_000,
            max_daily_spend_cents: 1_000_000,
            ev_calibration_micro: 1_000_000,
            min_ev_edge_bps: 500,
        }
    }
}

impl SimulationGameDemandConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.max_npc_actions_per_tick == 0 {
            return Err(invalid_config(
                "simulation.game_demand.max_npc_actions_per_tick must be positive",
            ));
        }
        if self.max_actions_per_agent_per_day == 0 {
            return Err(invalid_config(
                "simulation.game_demand.max_actions_per_agent_per_day must be positive",
            ));
        }
        if self.max_spend_per_action_cents <= 0 || self.max_daily_spend_cents <= 0 {
            return Err(invalid_config(
                "simulation.game_demand spend caps must be positive",
            ));
        }
        if !(100_000..=2_000_000).contains(&self.ev_calibration_micro) {
            return Err(invalid_config(
                "simulation.game_demand.ev_calibration_micro must be within 100000..=2000000",
            ));
        }
        if self.min_ev_edge_bps > 10_000 {
            return Err(invalid_config(
                "simulation.game_demand.min_ev_edge_bps must be <= 10000",
            ));
        }
        Ok(())
    }
}

/// Deterministic game-epoch calendar seasonality, buckets and burst caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationCalendarConfig {
    /// Enables seasonality/activity multipliers (neutral defaults until T55).
    pub enabled: bool,
    /// Number of deterministic game-time buckets per day.
    pub buckets_per_day: u8,
    /// Season length in game days.
    pub season_days: u16,
    /// Seasonal activity amplitude in bps.
    pub season_amplitude_bps: u64,
    /// Weekday activity multiplier in bps.
    pub weekday_activity_multiplier_bps: u64,
    /// Weekend activity multiplier in bps.
    pub weekend_activity_multiplier_bps: u64,
    /// Off-peak bucket activity multiplier in bps.
    pub offpeak_activity_multiplier_bps: u64,
    /// Peak bucket activity multiplier in bps.
    pub peak_activity_multiplier_bps: u64,
    /// Maximum scheduled activity bursts per game day.
    pub max_bursts_per_day: u8,
    /// Maximum burst actions per tick.
    pub max_burst_actions_per_tick: u32,
    /// Burst window length in game ticks.
    pub burst_window_ticks: u16,
    /// Optional direct archetype activity multipliers in bps (10000 = neutral;
    /// omitted keys use the built-in deterministic sensitivity profile).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub archetype_activity_multipliers_bps: BTreeMap<String, u64>,
    /// Optional direct venue activity multipliers in bps (10000 = neutral;
    /// omitted keys use the built-in deterministic sensitivity profile).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub venue_activity_multipliers_bps: BTreeMap<String, u64>,
}

impl Default for SimulationCalendarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            buckets_per_day: 24,
            season_days: 56,
            season_amplitude_bps: 2_000,
            weekday_activity_multiplier_bps: 9_500,
            weekend_activity_multiplier_bps: 11_000,
            offpeak_activity_multiplier_bps: 8_000,
            peak_activity_multiplier_bps: 12_000,
            max_bursts_per_day: 6,
            max_burst_actions_per_tick: 250,
            burst_window_ticks: 12,
            archetype_activity_multipliers_bps: BTreeMap::new(),
            venue_activity_multipliers_bps: BTreeMap::new(),
        }
    }
}

impl SimulationCalendarConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if !(1..=24).contains(&self.buckets_per_day) {
            return Err(invalid_config(
                "simulation.calendar.buckets_per_day must be within 1..=24",
            ));
        }
        if self.season_days == 0 || self.season_days > 366 {
            return Err(invalid_config(
                "simulation.calendar.season_days must be within 1..=366",
            ));
        }
        if self.season_amplitude_bps > 10_000 {
            return Err(invalid_config(
                "simulation.calendar.season_amplitude_bps must be <= 10000",
            ));
        }
        for (label, value) in [
            (
                "weekday_activity_multiplier_bps",
                self.weekday_activity_multiplier_bps,
            ),
            (
                "weekend_activity_multiplier_bps",
                self.weekend_activity_multiplier_bps,
            ),
            (
                "offpeak_activity_multiplier_bps",
                self.offpeak_activity_multiplier_bps,
            ),
            (
                "peak_activity_multiplier_bps",
                self.peak_activity_multiplier_bps,
            ),
        ] {
            if value == 0 || value > 50_000 {
                return Err(invalid_config(format!(
                    "simulation.calendar.{label} must be within 1..=50000"
                )));
            }
        }
        if self.max_bursts_per_day == 0
            || self.max_bursts_per_day > 100
            || self.max_burst_actions_per_tick == 0
            || self.burst_window_ticks == 0
        {
            return Err(invalid_config(
                "simulation.calendar burst caps must be positive and bounded",
            ));
        }
        validate_calendar_override_map(
            &self.archetype_activity_multipliers_bps,
            "archetype_activity_multipliers_bps",
            &AGENT_ARCHETYPES,
        )?;
        validate_calendar_override_map(
            &self.venue_activity_multipliers_bps,
            "venue_activity_multipliers_bps",
            &CALENDAR_VENUE_IDS,
        )?;
        Ok(())
    }
}

fn validate_calendar_override_map(
    map: &BTreeMap<String, u64>,
    label: &str,
    allowed_keys: &[&str],
) -> Result<(), DomainError> {
    if map.len() > MAX_CALENDAR_MULTIPLIER_KEYS {
        return Err(invalid_config(format!(
            "simulation.calendar.{label} must contain at most {MAX_CALENDAR_MULTIPLIER_KEYS} entries"
        )));
    }
    for (key, value) in map {
        if !allowed_keys.contains(&key.as_str()) {
            return Err(invalid_config(format!(
                "simulation.calendar.{label} contains unknown key `{key}`"
            )));
        }
        if *value == 0 || *value > MAX_CALENDAR_MULTIPLIER_BPS {
            return Err(invalid_config(format!(
                "simulation.calendar.{label}.{key} must be within 1..={MAX_CALENDAR_MULTIPLIER_BPS}"
            )));
        }
    }
    Ok(())
}
