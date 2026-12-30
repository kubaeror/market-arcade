//! Realism systems: sponsorships, rumors, negotiation/auction depth and
//! cross-archetype prediction participation.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

use super::super::invalid_config;

/// `simulation.realism` config: sponsorships/ownership contracts, public
/// analyst track records and rumor cycles, negotiation/auction depth and
/// cross-archetype prediction participation (Task T56). Disabled by default and
/// omitted from serialized defaults so legacy worlds stay byte-clean.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationRealismConfig {
    /// Master switch for all T56 realism systems.
    pub enabled: bool,
    /// Enables sponsor/ownership/league-prize contracts.
    pub sponsorships_enabled: bool,
    /// Enables public rumor cycles driven by T44 forecast track records.
    pub rumor_cycles_enabled: bool,
    /// Enables negotiation round caps and Wanted counteroffers.
    pub negotiation_depth_enabled: bool,
    /// Enables auction sniping/bid-shading strategy events.
    pub auction_strategy_enabled: bool,
    /// Enables cross-archetype prediction participation/information scoring.
    pub prediction_depth_enabled: bool,
    /// Maximum retained sponsor contracts.
    pub max_sponsor_contracts: u32,
    /// Maximum retained sponsor payment records.
    pub max_sponsor_payments: u32,
    /// Maximum retained sponsor/league story records.
    pub max_sponsor_stories: u32,
    /// Maximum single sponsor payment/contract amount in cents.
    pub max_sponsor_payment_cents: i64,
    /// Maximum sponsor contract duration in game ticks.
    pub max_sponsor_duration_ticks: u64,
    /// Maximum negotiation/counteroffer rounds per thread.
    pub max_negotiation_rounds: u8,
    /// Maximum retained negotiation records.
    pub max_negotiation_records: u32,
    /// Maximum retained auction strategy events.
    pub max_auction_events: u32,
    /// Maximum bid-shading discount below the bot's reservation bid in bps.
    pub auction_snipe_shade_bps: u64,
    /// Maximum retained prediction participation records.
    pub max_prediction_participation_records: u32,
    /// Maximum information-score bonus in bps.
    pub prediction_information_bonus_cap_bps: u64,
    /// Ticks between automatic rumor cycle openings.
    pub rumor_cycle_interval_ticks: u64,
    /// Lifetime of one rumor cycle in game ticks.
    pub rumor_cycle_ttl_ticks: u64,
    /// Maximum concurrently open rumor cycles.
    pub max_active_rumor_cycles: u8,
    /// Maximum retained rumor cycle records.
    pub max_rumor_cycles: u32,
}

impl Default for SimulationRealismConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sponsorships_enabled: true,
            rumor_cycles_enabled: true,
            negotiation_depth_enabled: true,
            auction_strategy_enabled: true,
            prediction_depth_enabled: true,
            max_sponsor_contracts: 32,
            max_sponsor_payments: 128,
            max_sponsor_stories: 32,
            max_sponsor_payment_cents: 1_000_000,
            max_sponsor_duration_ticks: 4_032,
            max_negotiation_rounds: 3,
            max_negotiation_records: 128,
            max_auction_events: 32,
            auction_snipe_shade_bps: 250,
            max_prediction_participation_records: 64,
            prediction_information_bonus_cap_bps: 500,
            rumor_cycle_interval_ticks: 288,
            rumor_cycle_ttl_ticks: 288,
            max_active_rumor_cycles: 4,
            max_rumor_cycles: 32,
        }
    }
}

impl SimulationRealismConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates caps/cadence/duration bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        for (label, value, max) in [
            ("max_sponsor_contracts", self.max_sponsor_contracts, 512),
            ("max_sponsor_payments", self.max_sponsor_payments, 2_048),
            ("max_sponsor_stories", self.max_sponsor_stories, 256),
            (
                "max_negotiation_records",
                self.max_negotiation_records,
                2_048,
            ),
            ("max_auction_events", self.max_auction_events, 512),
            (
                "max_prediction_participation_records",
                self.max_prediction_participation_records,
                2_048,
            ),
            ("max_rumor_cycles", self.max_rumor_cycles, 2_048),
        ] {
            if value == 0 || value > max {
                return Err(invalid_config(format!(
                    "simulation.realism.{label} must be within 1..={max}"
                )));
            }
        }
        if self.max_sponsor_payment_cents <= 0 || self.max_sponsor_payment_cents > 1_000_000_000_000
        {
            return Err(invalid_config(
                "simulation.realism.max_sponsor_payment_cents must be positive and <= 1000000000000",
            ));
        }
        if self.max_sponsor_duration_ticks == 0 || self.max_sponsor_duration_ticks > 100_000 {
            return Err(invalid_config(
                "simulation.realism.max_sponsor_duration_ticks must be within 1..=100000",
            ));
        }
        if self.max_negotiation_rounds == 0 || self.max_negotiation_rounds > 16 {
            return Err(invalid_config(
                "simulation.realism.max_negotiation_rounds must be within 1..=16",
            ));
        }
        if self.auction_snipe_shade_bps > 1_000 {
            return Err(invalid_config(
                "simulation.realism.auction_snipe_shade_bps must be <= 1000",
            ));
        }
        if self.prediction_information_bonus_cap_bps > 10_000 {
            return Err(invalid_config(
                "simulation.realism.prediction_information_bonus_cap_bps must be <= 10000",
            ));
        }
        if self.rumor_cycle_interval_ticks == 0
            || self.rumor_cycle_interval_ticks > 100_000
            || self.rumor_cycle_ttl_ticks == 0
            || self.rumor_cycle_ttl_ticks > 100_000
        {
            return Err(invalid_config(
                "simulation.realism rumor cycle interval/ttl must be within 1..=100000",
            ));
        }
        if self.max_active_rumor_cycles == 0
            || self.max_active_rumor_cycles > 32
            || u32::from(self.max_active_rumor_cycles) > self.max_rumor_cycles
        {
            return Err(invalid_config(
                "simulation.realism.max_active_rumor_cycles must be 1..=32 and <= max_rumor_cycles",
            ));
        }
        Ok(())
    }
}
