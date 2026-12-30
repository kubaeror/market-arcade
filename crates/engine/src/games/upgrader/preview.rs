use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::state::GameValidationIssue;
use crate::games::validation::{
    plan_upgrade_stake, resolve_upgrade_steps, validate_and_price_upgrade_steps,
};
use crate::world::World;

use super::metrics::{UpgradeInputSummary, UpgradeStepPreview, cumulative_metrics};
use super::targets::target_name;

/// Stack stake input withdrawing `qty` units of `sku` from owned stack lots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradeStackInput {
    /// Stackable SKU id.
    pub sku: String,
    /// Requested stack units (positive; combined stake max is 20 units).
    pub qty: u32,
}

/// One target step of a ladder Upgrader request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradeStepRequest {
    /// Exact target SKU for this step.
    pub target_sku: String,
}

/// Upgrader preview/execute request (single target or 1..=5-step ladder).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradeRequest {
    /// Unique instance ids staked.
    #[serde(default)]
    pub instance_ids: Vec<String>,
    /// Stackable stake inputs.
    #[serde(default)]
    pub stacks: Vec<UpgradeStackInput>,
    /// Single target SKU (mutually exclusive with `steps`).
    #[serde(default)]
    pub target_sku: Option<String>,
    /// Ladder steps 1..=5 (mutually exclusive with `target_sku`).
    #[serde(default)]
    pub steps: Option<Vec<UpgradeStepRequest>>,
}

/// Full valid Upgrader preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradePreview {
    /// Stake input summaries.
    pub input_summaries: Vec<UpgradeInputSummary>,
    /// Total intrinsic stake value in cents.
    pub stake_value_cents: i64,
    /// Consumed cost basis carried to a winning target in cents.
    pub expected_basis_cents: i64,
    /// Eligible units available for the requested inputs.
    pub eligible_units: u32,
    /// Requested stake units.
    pub requested_units: u32,
    /// Ordered per-step previews.
    pub steps: Vec<UpgradeStepPreview>,
    /// All-steps cumulative success probability in bps (`floor(prod * 10000 / 10000^n)`).
    pub cumulative_success_bps: i64,
    /// All-steps cumulative expected prize value in cents.
    pub cumulative_expected_prize_value_cents: i64,
}

/// Preview response: valid preview or business validation errors (HTTP 200).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradePreviewResult {
    /// Whether the request passed business validation.
    pub valid: bool,
    /// Business validation issues when invalid.
    pub errors: Vec<GameValidationIssue>,
    /// Preview payload when valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<UpgradePreview>,
}

/// Advisory target-picker presets (pinned wire strings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UpgradePreset {
    /// Nearest target value to `stake * 1.5`.
    #[serde(rename = "x1_5")]
    Multiplier1_5,
    /// Nearest target value to `stake * 2`.
    #[serde(rename = "x2")]
    Multiplier2,
    /// Nearest target value to `stake * 5`.
    #[serde(rename = "x5")]
    Multiplier5,
    /// Nearest target value to `stake * 10`.
    #[serde(rename = "x10")]
    Multiplier10,
    /// Nearest computed capped chance to 50%.
    #[serde(rename = "fifty_fifty")]
    FiftyFifty,
}

impl UpgradePreset {
    /// Target multiplier in bps for multiplier presets (`None` for 50/50).
    #[must_use]
    pub const fn multiplier_bps(self) -> Option<i64> {
        match self {
            Self::Multiplier1_5 => Some(15_000),
            Self::Multiplier2 => Some(20_000),
            Self::Multiplier5 => Some(50_000),
            Self::Multiplier10 => Some(100_000),
            Self::FiftyFifty => None,
        }
    }
}

impl World {
    pub(super) fn ensure_active_games_actor(
        &self,
        profile_id: &str,
    ) -> Result<crate::games::GameActor, WorldError> {
        let actor = self.resolve_game_actor(profile_id)?;
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        Ok(actor)
    }

    fn build_upgrade_preview(
        &self,
        profile_id: &str,
        request: &UpgradeRequest,
    ) -> Result<UpgradePreview, WorldError> {
        let step_requests = resolve_upgrade_steps(self, request)?;
        let plan = plan_upgrade_stake(self, profile_id, request)?;
        let resolved =
            validate_and_price_upgrade_steps(self, plan.stake_value_cents, &step_requests)?;
        let (cumulative_success_bps, cumulative_expected_prize_value_cents) =
            cumulative_metrics(&resolved)?;
        let mut steps = Vec::with_capacity(resolved.len());
        for step in &resolved {
            let meta = self.catalog.sku(&step.target_sku).ok_or_else(|| {
                WorldError::UpgradeTargetInvalid("unknown upgrade target".to_string())
            })?;
            steps.push(UpgradeStepPreview {
                step: step.step,
                target_sku: step.target_sku.clone(),
                target_name: target_name(self, meta),
                target_category: meta.category.clone(),
                target_rarity: meta.rarity.clone(),
                target_image: meta.image.clone(),
                target_expected_value_cents: step.target_expected_value_cents,
                stake_value_cents: step.stake_value_cents,
                raw_chance_bps: step.raw_chance_bps,
                chance_bps: step.chance_bps,
                capped: step.capped,
                expected_prize_value_cents: step.expected_prize_value_cents,
            });
        }
        Ok(UpgradePreview {
            input_summaries: plan.input_summaries,
            stake_value_cents: plan.stake_value_cents,
            expected_basis_cents: plan.consumed_basis_cents,
            eligible_units: plan.eligible_units,
            requested_units: plan.total_units,
            steps,
            cumulative_success_bps,
            cumulative_expected_prize_value_cents,
        })
    }

    /// Previews an Upgrader single or ladder request without mutation.
    ///
    /// Business validation failures (stake, plan, target, chance floor/cap
    /// rules) return `Ok(UpgradePreviewResult { valid: false, errors, .. })`.
    /// Missing/retired profiles, unavailable games/pricing remain `Err`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`], [`WorldError::ProfileRetired`],
    /// [`WorldError::GamesUnavailable`] and valuation infrastructure errors.
    pub fn preview_upgrade(
        &self,
        profile_id: &str,
        request: &UpgradeRequest,
    ) -> Result<UpgradePreviewResult, WorldError> {
        let actor = self.ensure_active_games_actor(profile_id)?;
        match self.build_upgrade_preview(&actor.id, request) {
            Ok(preview) => Ok(UpgradePreviewResult {
                valid: true,
                errors: Vec::new(),
                preview: Some(preview),
            }),
            Err(
                err @ (WorldError::ProfileNotFound
                | WorldError::ProfileRetired
                | WorldError::GamesUnavailable),
            ) => Err(err),
            Err(err) => Ok(UpgradePreviewResult {
                valid: false,
                errors: vec![GameValidationIssue {
                    code: err.code().to_string(),
                    message: err.to_string(),
                    field: None,
                }],
                preview: None,
            }),
        }
    }
}
