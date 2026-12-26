//! Collector/unboxer demand model: fundamental-anchored target pricing.

use domain::content::config::SimulationAgentModelsConfig;

use super::intention::{AgentModelInputs, AgentReservationQuote, compute_agent_reservation_quote};
use super::profile::AgentBehaviorProfile;
use super::state::AgentModelState;

/// Collector/unboxer target price in cents for a desired premium over fair
/// value (bounded and promo-capped by the caller).
#[must_use]
pub fn target_price_cents(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
    premium_bps: i64,
) -> i64 {
    let quote = compute_agent_reservation_quote(profile, state, inputs, config);
    let base = if profile.risk_aversion_bps >= 6_000 {
        quote.fair_cents.min(quote.ask_cents)
    } else {
        quote.fair_cents
    };
    crate::valuation::mul_div_sat(base.max(1), premium_bps.clamp(5_000, 20_000), 10_000).max(1)
}

/// Reservation quote view for collector/unboxer order intentions.
#[must_use]
pub fn quote(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
) -> AgentReservationQuote {
    compute_agent_reservation_quote(profile, state, inputs, config)
}
