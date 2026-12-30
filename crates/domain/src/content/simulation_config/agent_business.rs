//! Agent operating costs, payroll, dividends and external investor settings.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

use super::super::invalid_config;

/// Agent operating costs, payroll, dividends, ownership shares and external
/// investor flows (Task T14; disabled by default for tiny fixtures).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationAgentBusinessConfig {
    /// Enables business cost/dividend/investor hooks and operations.
    pub enabled: bool,
    /// Game ticks between operating cost assessments.
    pub operating_cost_interval_ticks: u64,
    /// Flat operating cost per assessment in cents.
    pub operating_cost_flat_cents: i64,
    /// Operating cost as bps of live net worth per assessment.
    pub operating_cost_bps: u64,
    /// Hard cap on one operating cost assessment in cents.
    pub max_operating_cost_per_period_cents: i64,
    /// Game ticks between scheduled payroll payments.
    pub payroll_interval_ticks: u64,
    /// Flat scheduled payroll per active agent in cents (0 disables).
    pub payroll_cents_per_period: i64,
    /// Hard cap on one explicit/scheduled payroll payment in cents.
    pub max_payroll_per_period_cents: i64,
    /// Game ticks between scheduled dividend distributions.
    pub dividend_interval_ticks: u64,
    /// Share of positive realized `PnL` distributed per dividend period in bps.
    pub dividend_payout_bps: u64,
    /// Hard cap on one dividend distribution in cents.
    pub max_dividend_per_period_cents: i64,
    /// Maximum distinct shareholders per agent.
    pub max_shareholders_per_agent: u32,
    /// Maximum single external investor contribution in cents.
    pub investor_contribution_max_cents: i64,
    /// Maximum single external investor buyback in cents.
    pub investor_buyback_max_cents: i64,
}

impl Default for SimulationAgentBusinessConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            operating_cost_interval_ticks: 288,
            operating_cost_flat_cents: 100,
            operating_cost_bps: 0,
            max_operating_cost_per_period_cents: 10_000,
            payroll_interval_ticks: 288,
            payroll_cents_per_period: 0,
            max_payroll_per_period_cents: 10_000,
            dividend_interval_ticks: 2_016,
            dividend_payout_bps: 2_000,
            max_dividend_per_period_cents: 50_000,
            max_shareholders_per_agent: 8,
            investor_contribution_max_cents: 1_000_000,
            investor_buyback_max_cents: 1_000_000,
        }
    }
}

impl SimulationAgentBusinessConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.operating_cost_interval_ticks == 0
            || self.operating_cost_interval_ticks > 100_000
            || self.payroll_interval_ticks == 0
            || self.payroll_interval_ticks > 100_000
            || self.dividend_interval_ticks == 0
            || self.dividend_interval_ticks > 100_000
        {
            return Err(invalid_config(
                "simulation.agent_business intervals must be within 1..=100000 ticks",
            ));
        }
        if self.operating_cost_flat_cents < 0
            || self.max_operating_cost_per_period_cents <= 0
            || self.payroll_cents_per_period < 0
            || self.max_payroll_per_period_cents <= 0
            || self.max_dividend_per_period_cents <= 0
            || self.investor_contribution_max_cents <= 0
            || self.investor_buyback_max_cents <= 0
        {
            return Err(invalid_config(
                "simulation.agent_business monetary caps must be positive and nonnegative",
            ));
        }
        if self.operating_cost_bps > 10_000 || self.dividend_payout_bps > 10_000 {
            return Err(invalid_config(
                "simulation.agent_business bps rates must be <= 10000",
            ));
        }
        if self.max_shareholders_per_agent == 0 || self.max_shareholders_per_agent > 64 {
            return Err(invalid_config(
                "simulation.agent_business.max_shareholders_per_agent must be within 1..=64",
            ));
        }
        Ok(())
    }
}
