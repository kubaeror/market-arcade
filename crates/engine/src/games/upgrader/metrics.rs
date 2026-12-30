use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::validation::ResolvedUpgradeStep;

/// One resolved stake input summary shown in previews and results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeInputSummary {
    /// Unique instance or stack lot input.
    pub kind: crate::games::prizes::OutcomeKind,
    /// Unique instance id for instance inputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// Stack lot id for stack inputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_id: Option<String>,
    /// Input SKU id.
    pub sku: String,
    /// Input units.
    pub qty: u32,
    /// Intrinsic value per unit in cents.
    pub unit_intrinsic_value_cents: i64,
    /// Total intrinsic value of this input line in cents.
    pub total_intrinsic_value_cents: i64,
    /// Consumed cost basis of this input line in cents.
    pub cost_basis_cents: i64,
}

/// Per-step validated preview values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeStepPreview {
    /// One-based step number.
    pub step: u8,
    /// Target SKU id.
    pub target_sku: String,
    /// Target display name resolved from catalog metadata.
    pub target_name: String,
    /// Target catalog category id.
    pub target_category: String,
    /// Target catalog rarity id.
    pub target_rarity: String,
    /// Target catalog image filename.
    pub target_image: String,
    /// Expected intrinsic prize value in cents.
    pub target_expected_value_cents: i64,
    /// Stake intrinsic value for this step in cents.
    pub stake_value_cents: i64,
    /// Raw computed chance `floor(S * 9500 / T)` in bps.
    pub raw_chance_bps: i64,
    /// Effective capped chance in bps.
    pub chance_bps: i64,
    /// Whether the raw chance exceeded the 80% cap.
    pub capped: bool,
    /// Expected step prize value `floor(chance * T / 10000)` in cents.
    pub expected_prize_value_cents: i64,
}

pub(super) fn cumulative_metrics(steps: &[ResolvedUpgradeStep]) -> Result<(i64, i64), WorldError> {
    let mut product: i128 = 1;
    for step in steps {
        product = product
            .checked_mul(i128::from(step.chance_bps))
            .ok_or_else(|| {
                WorldError::InvalidGameRequest("upgrade cumulative probability overflow".into())
            })?;
    }
    let denominator = 10_000_i128
        .checked_pow(u32::try_from(steps.len()).map_err(|_| {
            WorldError::InvalidUpgradePlan("upgrade plan length overflow".to_string())
        })?)
        .ok_or_else(|| {
            WorldError::InvalidGameRequest("upgrade cumulative denominator overflow".into())
        })?;
    let cumulative_chance = product
        .checked_mul(10_000)
        .map(|value| value / denominator)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or_else(|| {
            WorldError::InvalidGameRequest("upgrade cumulative probability overflow".into())
        })?;
    let final_expected = steps
        .last()
        .map_or(0_i64, |step| step.target_expected_value_cents);
    let cumulative_expected = product
        .checked_mul(i128::from(final_expected))
        .map(|value| value / denominator)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or_else(|| WorldError::InvalidGameRequest("upgrade cumulative EV overflow".into()))?;
    Ok((cumulative_chance, cumulative_expected))
}
