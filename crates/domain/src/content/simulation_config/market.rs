//! Fundamentals, instruments and market-event settings.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

use super::super::invalid_config;

/// Demand cycle, forecast, hedging and EV-input settings (T42/T44).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationFundamentalsConfig {
    /// Enables fundamental/demand models. When false, T42 fundamental anchors
    /// are market-only (no EV/scarcity/agent overrides), sparse flow recording
    /// and fundamental pressure are disabled.
    pub enabled: bool,
    /// Demand cycle length in game ticks.
    pub demand_cycle_ticks: u64,
    /// Demand cycle amplitude in bps.
    pub demand_amplitude_bps: u64,
    /// Forecast horizon in game ticks.
    pub forecast_horizon_ticks: u32,
    /// Bounded forecast error in bps.
    pub forecast_error_bps: u64,
    /// Enables hedging behavior for forward/inventory risk.
    pub hedging_enabled: bool,
    /// Maximum hedged share of exposure in bps.
    pub max_hedge_ratio_bps: u64,
    /// Rebalance interval in game ticks.
    pub hedge_rebalance_interval_ticks: u64,
    /// Case-opening EV weight in bps.
    pub case_ev_weight_bps: u64,
    /// Trade-up EV weight in bps.
    pub trade_up_weight_bps: u64,
    /// Scarcity/float weight in bps.
    pub scarcity_weight_bps: u64,
    /// Demand sensitivity to price/pressure in bps.
    pub demand_sensitivity_bps: u64,
    /// Supply-pressure weight in bps.
    pub supply_pressure_weight_bps: u64,
    /// Enables T44 demand cycles and recorded demand shocks in fundamental
    /// anchors (default false keeps legacy T42 anchors/dynamics untouched).
    #[serde(default, skip_serializing_if = "is_false")]
    pub demand_cycles_enabled: bool,
    /// Enables automatic T44 analyst forecast tracking on analyst ticks
    /// (default false keeps snapshots free of forecast state).
    #[serde(default, skip_serializing_if = "is_false")]
    pub forecast_tracking_enabled: bool,
}

impl Default for SimulationFundamentalsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            demand_cycle_ticks: 288,
            demand_amplitude_bps: 1_500,
            forecast_horizon_ticks: 576,
            forecast_error_bps: 2_000,
            hedging_enabled: true,
            max_hedge_ratio_bps: 5_000,
            hedge_rebalance_interval_ticks: 12,
            case_ev_weight_bps: 4_000,
            trade_up_weight_bps: 2_000,
            scarcity_weight_bps: 2_000,
            demand_sensitivity_bps: 2_500,
            supply_pressure_weight_bps: 2_000,
            demand_cycles_enabled: false,
            forecast_tracking_enabled: false,
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}

impl SimulationFundamentalsConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.demand_cycle_ticks < 4 {
            return Err(invalid_config(
                "simulation.fundamentals.demand_cycle_ticks must be >= 4",
            ));
        }
        if self.forecast_horizon_ticks == 0 || self.hedge_rebalance_interval_ticks == 0 {
            return Err(invalid_config(
                "simulation.fundamentals horizon/interval must be positive",
            ));
        }
        for (label, value) in [
            ("demand_amplitude_bps", self.demand_amplitude_bps),
            ("forecast_error_bps", self.forecast_error_bps),
            ("max_hedge_ratio_bps", self.max_hedge_ratio_bps),
            ("case_ev_weight_bps", self.case_ev_weight_bps),
            ("trade_up_weight_bps", self.trade_up_weight_bps),
            ("scarcity_weight_bps", self.scarcity_weight_bps),
            ("demand_sensitivity_bps", self.demand_sensitivity_bps),
            (
                "supply_pressure_weight_bps",
                self.supply_pressure_weight_bps,
            ),
        ] {
            if value > 10_000 {
                return Err(invalid_config(format!(
                    "simulation.fundamentals.{label} must be <= 10000"
                )));
            }
        }
        Ok(())
    }
}

/// `simulation.instruments` config: config-gated index-basket and event-linked
/// derivative contracts with real escrow, bounded state and deterministic
/// settlement (Task T45). Disabled by default and omitted from serialized
/// defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationInstrumentsConfig {
    /// Enables instrument creation, trading and deterministic settlement.
    pub enabled: bool,
    /// Maximum retained instrument records.
    pub max_instruments: u32,
    /// Maximum legs in one index-basket instrument.
    pub max_basket_legs: u8,
    /// Maximum notional cost per actor per instrument in cents.
    pub max_position_cents: i64,
    /// Maximum total escrow (issuer collateral + pool cash) per instrument.
    pub max_pool_cents: i64,
    /// Maximum aggregate payout/outstanding shares per instrument in cents.
    pub max_payout_cents: i64,
    /// Trading fee in bps routed to the House Treasury.
    pub fee_bps: u64,
    /// Minimum displayed YES price in cents (1..=99).
    pub price_min_cents: u8,
    /// Maximum displayed YES price in cents (1..=99).
    pub price_max_cents: u8,
}

impl Default for SimulationInstrumentsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_instruments: 16,
            max_basket_legs: 8,
            max_position_cents: 1_000_000,
            max_pool_cents: 10_000_000,
            max_payout_cents: 10_000_000,
            fee_bps: 100,
            price_min_cents: 1,
            price_max_cents: 99,
        }
    }
}

impl SimulationInstrumentsConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates instrument retention, leg, cap, fee and price bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.max_instruments == 0 || self.max_instruments > 1_024 {
            return Err(invalid_config(
                "simulation.instruments.max_instruments must be within 1..=1024",
            ));
        }
        if self.max_basket_legs == 0 || self.max_basket_legs > 32 {
            return Err(invalid_config(
                "simulation.instruments.max_basket_legs must be within 1..=32",
            ));
        }
        for (label, value) in [
            ("max_position_cents", self.max_position_cents),
            ("max_pool_cents", self.max_pool_cents),
            ("max_payout_cents", self.max_payout_cents),
        ] {
            if value <= 0 || value > 1_000_000_000_000 {
                return Err(invalid_config(format!(
                    "simulation.instruments.{label} must be positive and <= 1000000000000"
                )));
            }
        }
        if self.max_position_cents > self.max_payout_cents {
            return Err(invalid_config(
                "simulation.instruments.max_position_cents must be <= max_payout_cents",
            ));
        }
        if self.fee_bps > 10_000 {
            return Err(invalid_config(
                "simulation.instruments.fee_bps must be <= 10000",
            ));
        }
        if self.price_min_cents == 0
            || self.price_max_cents < self.price_min_cents
            || self.price_max_cents > 99
        {
            return Err(invalid_config(
                "simulation.instruments price bounds must satisfy 1 <= min <= max <= 99",
            ));
        }
        Ok(())
    }
}

/// `simulation.market_events` config: config-gated P2 narrative, regulatory
/// and esports-tournament event markets linked to predictions/T45 instruments
/// (Task T57). Disabled by default and omitted from serialized defaults.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationMarketEventsConfig {
    /// Master switch for T57 event-market scheduling/effects/resolution.
    pub enabled: bool,
    /// Enables tournament/esports templates.
    pub tournament_enabled: bool,
    /// Enables regulatory templates.
    pub regulatory_enabled: bool,
    /// Enables narrative/scandal templates.
    pub narrative_enabled: bool,
    /// Game ticks between automatic template scheduling.
    pub schedule_interval_ticks: u64,
    /// Game ticks between schedule and event start.
    pub lead_ticks: u64,
    /// Minimum event duration in game ticks.
    pub min_duration_ticks: u64,
    /// Maximum event duration in game ticks.
    pub max_duration_ticks: u64,
    /// Maximum concurrently scheduled/active events.
    pub max_active_events: u8,
    /// Maximum retained resolved event history records.
    pub max_history_events: u32,
    /// Maximum target SKUs per event effect.
    pub max_target_skus: u8,
    /// Maximum absolute demand shock in bps.
    pub max_demand_shock_bps: u64,
    /// Maximum absolute supply/reference shock in bps.
    pub max_supply_shock_bps: u64,
    /// Maximum attention shock in bps.
    pub max_attention_bps: u64,
}

impl Default for SimulationMarketEventsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            tournament_enabled: true,
            regulatory_enabled: true,
            narrative_enabled: true,
            schedule_interval_ticks: 288,
            lead_ticks: 0,
            min_duration_ticks: 2,
            max_duration_ticks: 144,
            max_active_events: 4,
            max_history_events: 32,
            max_target_skus: 4,
            max_demand_shock_bps: 1_500,
            max_supply_shock_bps: 500,
            max_attention_bps: 2_500,
        }
    }
}

impl SimulationMarketEventsConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates schedule/cap/shock bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.schedule_interval_ticks == 0 || self.schedule_interval_ticks > 100_000 {
            return Err(invalid_config(
                "simulation.market_events.schedule_interval_ticks must be within 1..=100000",
            ));
        }
        if self.lead_ticks > 100_000 {
            return Err(invalid_config(
                "simulation.market_events.lead_ticks must be <= 100000",
            ));
        }
        if self.min_duration_ticks == 0
            || self.max_duration_ticks < self.min_duration_ticks
            || self.max_duration_ticks > 100_000
        {
            return Err(invalid_config(
                "simulation.market_events durations must satisfy 1 <= min <= max <= 100000",
            ));
        }
        if self.max_active_events == 0 || self.max_active_events > 16 {
            return Err(invalid_config(
                "simulation.market_events.max_active_events must be within 1..=16",
            ));
        }
        if self.max_history_events == 0 || self.max_history_events > 128 {
            return Err(invalid_config(
                "simulation.market_events.max_history_events must be within 1..=128",
            ));
        }
        if self.max_target_skus == 0 || self.max_target_skus > 8 {
            return Err(invalid_config(
                "simulation.market_events.max_target_skus must be within 1..=8",
            ));
        }
        if self.max_demand_shock_bps == 0 || self.max_demand_shock_bps > 5_000 {
            return Err(invalid_config(
                "simulation.market_events.max_demand_shock_bps must be within 1..=5000",
            ));
        }
        if self.max_supply_shock_bps == 0 || self.max_supply_shock_bps > 5_000 {
            return Err(invalid_config(
                "simulation.market_events.max_supply_shock_bps must be within 1..=5000",
            ));
        }
        if self.max_attention_bps == 0 || self.max_attention_bps > 10_000 {
            return Err(invalid_config(
                "simulation.market_events.max_attention_bps must be within 1..=10000",
            ));
        }
        Ok(())
    }
}
