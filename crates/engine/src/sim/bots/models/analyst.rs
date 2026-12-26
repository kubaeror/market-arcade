//! Analyst/prediction model helpers: heterogeneous information weighting.

use domain::content::config::SimulationAgentModelsConfig;

use super::intention::AgentModelInputs;
use super::profile::AgentBehaviorProfile;
use super::state::AgentModelState;

/// Model probability adjustment in bps for a prediction market. Positive
/// signal/bias raises the YES probability; value agents lean on consensus
/// fair changes while momentum agents follow recent price momentum.
#[must_use]
pub fn probability_adjustment_bps(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    consensus_change_bps: i64,
    price_momentum_bps: i64,
    private_noise_bps: i64,
    config: &SimulationAgentModelsConfig,
) -> i64 {
    let max_dev = i64::try_from(config.max_belief_deviation_bps)
        .unwrap_or(2_500)
        .clamp(0, 10_000);
    let value_component = crate::valuation::mul_div_sat(
        consensus_change_bps.clamp(-2_000, 2_000),
        profile.value_weight_bps.clamp(0, 10_000),
        10_000,
    );
    let direction = 10_000i64
        .saturating_sub(profile.contrarian_bps.clamp(0, 10_000).saturating_mul(2))
        .clamp(-10_000, 10_000);
    let momentum_component = crate::valuation::mul_div_sat(
        crate::valuation::mul_div_sat(price_momentum_bps.clamp(-2_000, 2_000), direction, 10_000),
        profile.momentum_weight_bps.clamp(0, 10_000),
        10_000,
    );
    let signal = state
        .learned_bias_bps
        .saturating_add(profile.private_signal_bias)
        .saturating_add(private_noise_bps);
    (value_component / 4 + momentum_component / 4 + signal / 4).clamp(-max_dev, max_dev)
}

/// Analyst signal multiplier: analysts and event-driven profiles attend more
/// strongly to consensus changes than casual profiles.
#[must_use]
pub fn attention_weight_bps(
    profile: &AgentBehaviorProfile,
    config: &SimulationAgentModelsConfig,
) -> i64 {
    let budget = i64::from(config.attention_budget_per_tick).max(1);
    let scaled = crate::valuation::mul_div_sat(i64::from(profile.attention_limit), 10_000, budget);
    scaled.clamp(1_000, 15_000)
}

/// Convenience wrapper returning the value-gap/momentum input snapshot used
/// by T44 forecast hooks.
#[must_use]
pub fn forecast_inputs_summary(inputs: &AgentModelInputs) -> (i64, i64, i64) {
    (
        inputs.fvm_cents,
        inputs.fundamental_anchor_cents,
        inputs.momentum_bps,
    )
}
