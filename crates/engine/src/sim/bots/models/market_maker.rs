//! Market-maker model wrapper around the shared reservation quote.

use domain::content::config::SimulationAgentModelsConfig;

use super::intention::{AgentModelInputs, AgentReservationQuote, compute_agent_reservation_quote};
use super::profile::AgentBehaviorProfile;
use super::state::AgentModelState;

/// Computes two-sided reservation quotes for one market-maker agent.
#[must_use]
pub fn quote(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
) -> AgentReservationQuote {
    compute_agent_reservation_quote(profile, state, inputs, config)
}
