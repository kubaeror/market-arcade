//! Casual/retail participant model: low-attention bounded demand thresholds.

use domain::content::config::SimulationAgentModelsConfig;

use super::intention::{AgentModelInputs, AgentReservationQuote, compute_agent_reservation_quote};
use super::profile::AgentBehaviorProfile;
use super::state::AgentModelState;

/// Maximum price a casual agent will pay for a liked SKU. `fomo_bps` adds a
/// bounded hype boost consistent with existing boom behavior.
#[must_use]
pub fn max_buy_price_cents(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
    fomo_bps: i64,
) -> i64 {
    let quote = compute_agent_reservation_quote(profile, state, inputs, config);
    let boost = fomo_bps.clamp(0, 4_000) / 2;
    crate::valuation::mul_div_sat(
        quote.fair_cents.max(1),
        10_000_i64.saturating_add(boost),
        10_000,
    )
    .max(1)
}

/// Limit price a casual agent lists unlocked inventory at.
#[must_use]
pub fn list_price_cents(quote: &AgentReservationQuote, profile: &AgentBehaviorProfile) -> i64 {
    let risk_premium =
        crate::valuation::mul_div_sat(profile.risk_aversion_bps.clamp(0, 10_000), 400, 10_000);
    crate::valuation::mul_div_sat(
        quote.fair_cents.max(1),
        10_000_i64.saturating_sub(risk_premium),
        10_000,
    )
    .max(1)
}
