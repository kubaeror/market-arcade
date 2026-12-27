//! Casual/retail participant model: low-attention bounded reservation quotes.

use domain::content::config::SimulationAgentModelsConfig;

use super::intention::{AgentModelInputs, AgentReservationQuote, compute_agent_reservation_quote};
use super::profile::AgentBehaviorProfile;
use super::state::AgentModelState;

/// Computes the bounded casual reservation quote (wired through
/// `World::bot_model_quote` whenever `agent_models.enabled` is true).
#[must_use]
pub fn quote(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
) -> AgentReservationQuote {
    compute_agent_reservation_quote(profile, state, inputs, config)
}
