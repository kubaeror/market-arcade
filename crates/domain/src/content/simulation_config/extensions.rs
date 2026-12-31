//! Optional P1/P2 extension settings: RFQ, streaming, telemetry and scenarios.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

use super::super::invalid_config;

/// RFQ/dark-pool contract settings (T39, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationRfqConfig {
    /// Enables RFQ/dark-pool flow.
    pub enabled: bool,
    /// Maximum open RFQ requests per agent.
    pub max_open_requests_per_agent: u8,
    /// RFQ request TTL in game ticks.
    pub request_ttl_ticks: u32,
    /// Minimum quote size in units.
    pub min_quote_size_units: u64,
    /// Maximum quote size in units.
    pub max_quote_size_units: u64,
    /// Maximum quotes per RFQ request.
    pub max_quotes_per_request: u8,
    /// Maximum price improvement over reference in bps.
    pub price_improvement_cap_bps: u64,
    /// Maximum RFQ exposure in cents.
    pub exposure_cap_cents: i64,
}

impl Default for SimulationRfqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_open_requests_per_agent: 5,
            request_ttl_ticks: 12,
            min_quote_size_units: 1,
            max_quote_size_units: 1_000,
            max_quotes_per_request: 5,
            price_improvement_cap_bps: 500,
            exposure_cap_cents: 5_000_000,
        }
    }
}

impl SimulationRfqConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.max_open_requests_per_agent == 0 {
            return Err(invalid_config(
                "simulation.rfq.max_open_requests_per_agent must be positive",
            ));
        }
        if self.request_ttl_ticks == 0 {
            return Err(invalid_config(
                "simulation.rfq.request_ttl_ticks must be positive",
            ));
        }
        if self.min_quote_size_units == 0 {
            return Err(invalid_config(
                "simulation.rfq.min_quote_size_units must be positive",
            ));
        }
        if self.min_quote_size_units > self.max_quote_size_units {
            return Err(invalid_config(
                "simulation.rfq.max_quote_size_units must be >= min_quote_size_units",
            ));
        }
        if self.max_quotes_per_request == 0 {
            return Err(invalid_config(
                "simulation.rfq.max_quotes_per_request must be positive",
            ));
        }
        if self.price_improvement_cap_bps > 10_000 {
            return Err(invalid_config(
                "simulation.rfq.price_improvement_cap_bps must be <= 10000",
            ));
        }
        if self.exposure_cap_cents <= 0 {
            return Err(invalid_config(
                "simulation.rfq.exposure_cap_cents must be positive",
            ));
        }
        Ok(())
    }
}

/// Streaming event contract settings (T39, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationStreamConfig {
    /// Enables streaming subscriptions.
    pub enabled: bool,
    /// Maximum stream subscriptions per agent.
    pub max_subscriptions_per_agent: u16,
    /// Maximum queued events before backpressure.
    pub max_queue_events: u32,
    /// Event TTL in game ticks.
    pub event_ttl_ticks: u32,
    /// Maximum events published per tick.
    pub max_events_per_tick: u32,
    /// Heartbeat interval in game ticks.
    pub heartbeat_ticks: u32,
}

impl Default for SimulationStreamConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_subscriptions_per_agent: 32,
            max_queue_events: 512,
            event_ttl_ticks: 12,
            max_events_per_tick: 1_000,
            heartbeat_ticks: 1,
        }
    }
}

impl SimulationStreamConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.max_subscriptions_per_agent == 0
            || self.max_queue_events == 0
            || self.event_ttl_ticks == 0
            || self.max_events_per_tick == 0
            || self.heartbeat_ticks == 0
        {
            return Err(invalid_config(
                "simulation.stream.max_queue_events/max_events_per_tick/heartbeat must be positive",
            ));
        }
        Ok(())
    }
}

/// Operator telemetry sampling settings (T52, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationTelemetryConfig {
    /// Enables telemetry collection.
    pub enabled: bool,
    /// Sampling interval in game ticks.
    pub sample_interval_ticks: u32,
    /// Maximum events recorded per tick.
    pub max_events_per_tick: u32,
    /// Retention horizon in game ticks.
    pub retention_ticks: u32,
    /// Maximum metric series tracked.
    pub max_series: u16,
}

impl Default for SimulationTelemetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sample_interval_ticks: 12,
            max_events_per_tick: 500,
            retention_ticks: 12_000,
            max_series: 256,
        }
    }
}

impl SimulationTelemetryConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.sample_interval_ticks == 0
            || self.max_events_per_tick == 0
            || self.retention_ticks == 0
            || self.max_series == 0
        {
            return Err(invalid_config(
                "simulation.telemetry.retention_ticks/sample_interval/max_series must be positive",
            ));
        }
        Ok(())
    }
}

/// Offline scenario runner caps (T52, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationScenarioConfig {
    /// Enables the offline scenario runner.
    pub enabled: bool,
    /// Maximum stored scenario definitions.
    pub max_scenarios: u16,
    /// Maximum concurrent scenario runs.
    pub max_concurrent_runs: u8,
    /// Maximum simulated days per run.
    pub max_days: u16,
    /// Maximum scripted events per run.
    pub max_events_per_run: u32,
}

impl Default for SimulationScenarioConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_scenarios: 16,
            max_concurrent_runs: 1,
            max_days: 30,
            max_events_per_run: 1_000,
        }
    }
}

impl SimulationScenarioConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.max_scenarios == 0 || self.max_events_per_run == 0 {
            return Err(invalid_config(
                "simulation.scenario count/events caps must be positive",
            ));
        }
        if !(1..=8).contains(&self.max_concurrent_runs) {
            return Err(invalid_config(
                "simulation.scenario.max_concurrent_runs must be within 1..=8",
            ));
        }
        if self.max_days == 0 || self.max_days > 365 {
            return Err(invalid_config(
                "simulation.scenario.max_days must be within 1..=365",
            ));
        }
        Ok(())
    }
}
