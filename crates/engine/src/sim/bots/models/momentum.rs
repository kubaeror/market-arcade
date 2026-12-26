//! Momentum/trend model helpers driven by T40 derived dynamics and mid offset.

use super::intention::AgentModelInputs;
use super::profile::AgentBehaviorProfile;

/// Bounded momentum tilt in bps applied to fair value. `contrarian_bps`
/// interpolates from following momentum (`0`) to fully fading it (`10_000`).
#[must_use]
pub fn momentum_tilt_bps(profile: &AgentBehaviorProfile, inputs: &AgentModelInputs) -> i64 {
    let signal = inputs
        .momentum_bps
        .saturating_add(inputs.mid_offset_bps / 2)
        .clamp(-5_000, 5_000);
    let direction_factor = 10_000i64
        .saturating_sub(profile.contrarian_bps.clamp(0, 10_000).saturating_mul(2))
        .clamp(-10_000, 10_000);
    let signed = crate::valuation::mul_div_sat(signal, direction_factor, 10_000);
    crate::valuation::mul_div_sat(profile.momentum_weight_bps.clamp(0, 10_000), signed, 10_000)
        .clamp(-3_000, 3_000)
}

/// Raw momentum signal in bps used by style helpers/read models.
#[must_use]
pub fn momentum_signal_bps(inputs: &AgentModelInputs) -> i64 {
    inputs
        .momentum_bps
        .saturating_add(inputs.mid_offset_bps / 2)
        .clamp(-5_000, 5_000)
}
