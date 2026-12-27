//! Collector/unboxer demand model: fundamental-anchored reservation quotes.

use domain::content::config::SimulationAgentModelsConfig;

use super::intention::{AgentModelInputs, AgentReservationQuote, compute_agent_reservation_quote};
use super::profile::AgentBehaviorProfile;
use super::state::AgentModelState;

/// Reservation quote view for collector/unboxer order intentions (wired
/// through `World::bot_model_quote` whenever `agent_models.enabled` is true).
#[must_use]
pub fn quote(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
) -> AgentReservationQuote {
    compute_agent_reservation_quote(profile, state, inputs, config)
}
