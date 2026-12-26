//! Value/fundamental model helpers: blend T42 fundamental anchor with FVM.

use super::intention::AgentModelInputs;
use super::profile::AgentBehaviorProfile;

/// Blends current FVM and the T42 fundamental anchor according to the agent's
/// value weight. When fundamentals are disabled the anchor is ignored.
#[must_use]
pub fn value_fair_cents(profile: &AgentBehaviorProfile, inputs: &AgentModelInputs) -> i64 {
    let fvm = inputs.fvm_cents.max(1);
    let anchor = if inputs.fundamentals_enabled {
        inputs.fundamental_anchor_cents.max(1)
    } else {
        fvm
    };
    let weight = profile.value_weight_bps.clamp(0, 10_000);
    fvm.saturating_add(crate::valuation::mul_div_sat(
        anchor.saturating_sub(fvm),
        weight,
        10_000,
    ))
    .max(1)
}

/// Value reversion signal in bps: positive when the fundamental anchor sits
/// above FVM, negative when it sits below (bounded to ±2 000 bps).
#[must_use]
pub fn value_gap_bps(inputs: &AgentModelInputs) -> i64 {
    let fvm = inputs.fvm_cents.max(1);
    let anchor = inputs.fundamental_anchor_cents.max(1);
    crate::valuation::mul_div_sat(anchor.saturating_sub(fvm), 10_000, fvm).clamp(-2_000, 2_000)
}
