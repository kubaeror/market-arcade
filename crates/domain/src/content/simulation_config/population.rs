//! Population bands, lifecycle and staged activation settings.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::agent::AGENT_ARCHETYPES;
use crate::error::DomainError;

use super::super::invalid_config;

/// Default population band counts by archetype (sum = 1,000 active agents).
///
/// `market_maker` is the canonical liquidity-desk archetype id.
pub const DEFAULT_POPULATION_BANDS: [(&str, u32); 8] = [
    ("market_maker", 100),
    ("flipper", 220),
    ("sniper", 120),
    ("collector_fund", 90),
    ("whale", 50),
    ("unboxer_alchemist", 120),
    ("casual_cohort", 250),
    ("analyst", 50),
];

/// Default active-agent population bands (sum 1,000).
#[must_use]
pub fn default_population_bands() -> BTreeMap<String, u32> {
    DEFAULT_POPULATION_BANDS
        .iter()
        .map(|(archetype, count)| ((*archetype).to_owned(), *count))
        .collect()
}

/// Population bands, founders, stress scaling and lifecycle caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationPopulationConfig {
    /// Enables the generated agent population (staged false until T48/T61).
    pub enabled: bool,
    /// Whether curated `firms.json` founders count against their bands.
    pub include_founders: bool,
    /// Active band counts keyed by canonical archetype id (`market_maker` is
    /// the liquidity desk; `analyst` is the analyst/research pool).
    pub bands: BTreeMap<String, u32>,
    /// Stress population multiplier in bps over the base band total
    /// (20,000 = 2x = 2,000 active agents for the default 1,000 bands).
    pub stress_multiplier_bps: u32,
    /// Hard cap on active agents, including stress populations.
    pub max_active: u32,
    /// Hard cap on archived former/bankrupt identities retained for history.
    pub max_archived: u32,
    /// Game ticks between procedural entry checks.
    pub birth_cadence_ticks: u64,
    /// Game ticks between retirement checks.
    pub retire_cadence_ticks: u64,
    /// Delay ticks before a retired/bankrupt slot is replenished.
    pub replenish_delay_ticks: u64,
    /// Maximum new agents admitted per game tick.
    pub max_births_per_tick: u32,
    /// Maximum agents retired per game tick.
    pub max_retirements_per_tick: u32,
}

impl Default for SimulationPopulationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            include_founders: true,
            bands: default_population_bands(),
            stress_multiplier_bps: 20_000,
            max_active: 2_000,
            max_archived: 4_000,
            birth_cadence_ticks: 12,
            retire_cadence_ticks: 288,
            replenish_delay_ticks: 72,
            max_births_per_tick: 4,
            max_retirements_per_tick: 4,
        }
    }
}

impl SimulationPopulationConfig {
    /// Validates band keys/counts, lifecycle caps and stress bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.max_active == 0 || self.max_active > 100_000 {
            return Err(invalid_config(
                "simulation.population.max_active must be within 1..=100000",
            ));
        }
        if self.max_archived == 0 || self.max_archived > 1_000_000 {
            return Err(invalid_config(
                "simulation.population.max_archived must be within 1..=1000000",
            ));
        }
        if !(10_000..=30_000).contains(&self.stress_multiplier_bps) {
            return Err(invalid_config(
                "simulation.population.stress_multiplier_bps must be within 10000..=30000",
            ));
        }
        if self.birth_cadence_ticks == 0
            || self.retire_cadence_ticks == 0
            || self.max_births_per_tick == 0
            || self.max_retirements_per_tick == 0
        {
            return Err(invalid_config(
                "simulation.population lifecycle cadence/caps must be positive",
            ));
        }
        if self.bands.is_empty() {
            if self.enabled {
                return Err(invalid_config(
                    "simulation.population.bands must not be empty when population is enabled",
                ));
            }
            return Ok(());
        }
        let mut total = 0_u64;
        for (archetype, count) in &self.bands {
            if !AGENT_ARCHETYPES.contains(&archetype.as_str()) {
                return Err(invalid_config(format!(
                    "simulation.population.bands contains unknown archetype `{archetype}`"
                )));
            }
            if self.enabled && *count == 0 {
                return Err(invalid_config(format!(
                    "simulation.population.bands.{archetype} must be positive when population is enabled"
                )));
            }
            total = total.saturating_add(u64::from(*count));
        }
        if self.enabled {
            for archetype in AGENT_ARCHETYPES {
                if !self.bands.contains_key(archetype) {
                    return Err(invalid_config(format!(
                        "simulation.population.bands missing archetype `{archetype}`"
                    )));
                }
            }
        }
        if total > u64::from(self.max_active) {
            return Err(invalid_config(
                "simulation.population.bands total exceeds max_active",
            ));
        }
        let stress_total = total.saturating_mul(u64::from(self.stress_multiplier_bps)) / 10_000;
        if stress_total > u64::from(self.max_active) {
            return Err(invalid_config(
                "simulation.population stress total exceeds max_active",
            ));
        }
        Ok(())
    }
}
