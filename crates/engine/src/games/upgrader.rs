//! Upgrader public request/preview/target-search types and read-only engine
//! methods (stake planning, chance pricing, presets and favorites).

use std::collections::BTreeSet;

use domain::games::ELIGIBLE_GAME_CATEGORIES;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::state::GameValidationIssue;
use crate::games::validation::{
    ResolvedUpgradeStep, plan_upgrade_stake, resolve_upgrade_steps,
    validate_and_price_upgrade_steps,
};
use crate::games::value::{
    expected_intrinsic_value_cents_from_premiums, unique_authored_bounds,
    world_usable_reference_price_cents,
};
use crate::world::World;

const TARGET_SEARCH_DEFAULT_LIMIT: u32 = 20;
const TARGET_SEARCH_MAX_LIMIT: u32 = 50;
const TARGET_SEARCH_QUERY_MAX_CHARS: usize = 64;
const FIFTY_FIFTY_CHANCE_BPS: i64 = 5_000;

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

/// Read-only Upgrader target search request.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpgraderTargetRequest {
    /// Case-insensitive search over SKU/display/base name.
    #[serde(default)]
    pub q: Option<String>,
    /// Exact eligible category filter.
    #[serde(default)]
    pub category: Option<String>,
    /// Minimum expected intrinsic value in cents.
    #[serde(default)]
    pub min_value_cents: Option<i64>,
    /// Maximum expected intrinsic value in cents.
    #[serde(default)]
    pub max_value_cents: Option<i64>,
    /// Advisory preset sort.
    #[serde(default)]
    pub preset: Option<UpgradePreset>,
    /// Advisory current stake value in cents for chance/preset filtering.
    #[serde(default)]
    pub stake_value_cents: Option<i64>,
    /// Restrict to the profile's favorite target SKUs (requires a profile).
    #[serde(default)]
    pub favorites_only: Option<bool>,
    /// Opaque pagination cursor (`o:<offset>`).
    #[serde(default)]
    pub cursor: Option<String>,
    /// Page size (default 20, max 50).
    #[serde(default)]
    pub limit: Option<u32>,
}

/// One target candidate row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgraderTargetView {
    /// Exact target SKU id.
    pub sku: String,
    /// Display name resolved from catalog metadata.
    pub name: String,
    /// Catalog category id.
    pub category: String,
    /// Catalog rarity id.
    pub rarity: String,
    /// Catalog image filename.
    pub image: String,
    /// Whether the SKU is stackable.
    pub stackable: bool,
    /// Expected intrinsic prize value in cents.
    pub expected_value_cents: i64,
    /// Advisory capped chance for the request stake, when supplied.
    pub advisory_chance_bps: Option<i64>,
    /// Whether the profile favorited this target SKU.
    pub favorite: bool,
}

/// Paginated Upgrader target search page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgraderTargetPage {
    /// Requested page rows.
    pub items: Vec<UpgraderTargetView>,
    /// Total matching candidate count before pagination.
    pub total: usize,
    /// Next page cursor (`o:<offset>`) when more rows exist.
    pub next_cursor: Option<String>,
}

fn cumulative_metrics(steps: &[ResolvedUpgradeStep]) -> Result<(i64, i64), WorldError> {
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

fn target_name(world: &World, meta: &crate::catalog_index::SkuMeta) -> String {
    if !meta.display_name.trim().is_empty() {
        return meta.display_name.clone();
    }
    world
        .catalog
        .base(&meta.base_id)
        .map_or_else(|| meta.display_name.clone(), |base| base.name.clone())
}

fn advisory_chance_bps(
    stake_value_cents: i64,
    expected_value_cents: i64,
) -> Result<i64, WorldError> {
    if expected_value_cents <= 0 {
        return Err(WorldError::InvalidGameRequest(
            "target expected value must be positive".to_string(),
        ));
    }
    let raw = i128::from(stake_value_cents)
        .checked_mul(9_500)
        .map(|value| value / i128::from(expected_value_cents))
        .ok_or_else(|| {
            WorldError::InvalidGameRequest("advisory chance arithmetic overflow".to_string())
        })?;
    let capped = raw.min(8_000);
    i64::try_from(capped)
        .map_err(|_| WorldError::InvalidGameRequest("advisory chance overflow".to_string()))
}

fn parse_target_cursor(cursor: &str) -> Result<usize, WorldError> {
    let Some(offset_text) = cursor.strip_prefix("o:") else {
        return Err(WorldError::InvalidGameRequest(
            "cursor must have the form `o:<offset>`".to_string(),
        ));
    };
    if offset_text.is_empty() || !offset_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(WorldError::InvalidGameRequest(
            "cursor must have the form `o:<offset>`".to_string(),
        ));
    }
    let offset = offset_text
        .parse::<u32>()
        .map_err(|_| WorldError::InvalidGameRequest("cursor offset is out of range".to_string()))?;
    usize::try_from(offset)
        .map_err(|_| WorldError::InvalidGameRequest("cursor offset is out of range".to_string()))
}

impl World {
    fn ensure_active_games_profile(&self, profile_id: &str) -> Result<(), WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        Ok(())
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
                WorldError::UpgradeTargetInvalid(format!(
                    "unknown target SKU `{}`",
                    step.target_sku
                ))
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
        self.ensure_active_games_profile(profile_id)?;
        match self.build_upgrade_preview(profile_id, request) {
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

    /// Read-only Upgrader target search with filters, presets, favorites and
    /// cursor pagination.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] / [`WorldError::ProfileRetired`]
    /// for an invalid profile, [`WorldError::GamesUnavailable`] without an
    /// artifact, and [`WorldError::InvalidGameRequest`] for invalid bounds,
    /// cursors, categories, presets or anonymous `favorites_only`.
    #[allow(clippy::too_many_lines)]
    pub fn upgrader_targets(
        &self,
        profile_id: Option<&str>,
        request: &UpgraderTargetRequest,
    ) -> Result<UpgraderTargetPage, WorldError> {
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let profile = match profile_id {
            Some(id) => {
                let profile = self.profile(id).ok_or(WorldError::ProfileNotFound)?;
                if profile.retired {
                    return Err(WorldError::ProfileRetired);
                }
                Some(profile)
            }
            None => None,
        };
        let query = match &request.q {
            Some(text) => {
                if text.chars().count() > TARGET_SEARCH_QUERY_MAX_CHARS {
                    return Err(WorldError::InvalidGameRequest(format!(
                        "q must be at most {TARGET_SEARCH_QUERY_MAX_CHARS} characters"
                    )));
                }
                Some(text.trim().to_lowercase())
            }
            None => None,
        };
        if let Some(category) = &request.category
            && !ELIGIBLE_GAME_CATEGORIES.contains(&category.as_str())
        {
            return Err(WorldError::InvalidGameRequest(format!(
                "category `{category}` is not an eligible target category"
            )));
        }
        if let Some(min) = request.min_value_cents
            && min < 0
        {
            return Err(WorldError::InvalidGameRequest(
                "min_value_cents must be non-negative".to_string(),
            ));
        }
        if let Some(max) = request.max_value_cents
            && max < 0
        {
            return Err(WorldError::InvalidGameRequest(
                "max_value_cents must be non-negative".to_string(),
            ));
        }
        if let (Some(min), Some(max)) = (request.min_value_cents, request.max_value_cents)
            && min > max
        {
            return Err(WorldError::InvalidGameRequest(
                "min_value_cents must not exceed max_value_cents".to_string(),
            ));
        }
        let limit = request.limit.unwrap_or(TARGET_SEARCH_DEFAULT_LIMIT);
        if limit == 0 || limit > TARGET_SEARCH_MAX_LIMIT {
            return Err(WorldError::InvalidGameRequest(format!(
                "limit must be in 1..={TARGET_SEARCH_MAX_LIMIT}, got {limit}"
            )));
        }
        let offset = match &request.cursor {
            Some(cursor) => parse_target_cursor(cursor)?,
            None => 0,
        };
        if let Some(stake) = request.stake_value_cents
            && stake <= 0
        {
            return Err(WorldError::InvalidGameRequest(
                "stake_value_cents must be positive".to_string(),
            ));
        }
        if request.preset.is_some() && request.stake_value_cents.is_none() {
            return Err(WorldError::InvalidGameRequest(
                "preset requires positive stake_value_cents".to_string(),
            ));
        }
        if request.favorites_only == Some(true) && profile.is_none() {
            return Err(WorldError::InvalidGameRequest(
                "favorites_only requires a profile session".to_string(),
            ));
        }
        let favorite_skus: BTreeSet<String> = profile
            .and_then(|profile| self.games.profile(&profile.id))
            .map(|state| {
                state
                    .preferences
                    .favorite_target_skus
                    .iter()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let favorites_only = request.favorites_only.unwrap_or(false);

        let mut candidates: Vec<UpgraderTargetView> = Vec::new();
        for (sku, meta) in &self.catalog.skus {
            if !ELIGIBLE_GAME_CATEGORIES.contains(&meta.category.as_str()) {
                continue;
            }
            if let Some(category) = &request.category
                && meta.category != *category
            {
                continue;
            }
            if !meta.stackable && unique_authored_bounds(meta).is_err() {
                continue;
            }
            let Some(reference) = world_usable_reference_price_cents(self, sku) else {
                continue;
            };
            let expected_value_cents = if meta.stackable {
                reference
            } else {
                let (float_num, float_den, pattern_num, pattern_den) = self
                    .games_catalog
                    .cached_expected_premiums_bps_exact(&self.rules.crafting, sku)?;
                expected_intrinsic_value_cents_from_premiums(
                    &self.rules.crafting,
                    reference,
                    (float_num, float_den),
                    (pattern_num, pattern_den),
                )?
            };
            if let Some(min) = request.min_value_cents
                && expected_value_cents < min
            {
                continue;
            }
            if let Some(max) = request.max_value_cents
                && expected_value_cents > max
            {
                continue;
            }
            if let Some(term) = &query
                && !term.is_empty()
            {
                let sku_match = sku.to_lowercase().contains(term);
                let display_match = meta.display_name.to_lowercase().contains(term);
                let base_match = !display_match
                    && self
                        .catalog
                        .base(&meta.base_id)
                        .is_some_and(|base| base.name.to_lowercase().contains(term));
                if !sku_match && !display_match && !base_match {
                    continue;
                }
            }
            let favorite = profile.is_some() && favorite_skus.contains(sku.as_str());
            if favorites_only && !favorite {
                continue;
            }
            let advisory_chance = match request.stake_value_cents {
                Some(stake) => Some(advisory_chance_bps(stake, expected_value_cents)?),
                None => None,
            };
            candidates.push(UpgraderTargetView {
                sku: sku.clone(),
                name: target_name(self, meta),
                category: meta.category.clone(),
                rarity: meta.rarity.clone(),
                image: meta.image.clone(),
                stackable: meta.stackable,
                expected_value_cents,
                advisory_chance_bps: advisory_chance,
                favorite,
            });
        }

        match request.preset {
            None => candidates.sort_by(|left, right| {
                left.expected_value_cents
                    .cmp(&right.expected_value_cents)
                    .then_with(|| left.sku.cmp(&right.sku))
            }),
            Some(UpgradePreset::FiftyFifty) => {
                candidates.sort_by(|left, right| {
                    let left_delta = (left.advisory_chance_bps.unwrap_or_default()
                        - FIFTY_FIFTY_CHANCE_BPS)
                        .abs();
                    let right_delta = (right.advisory_chance_bps.unwrap_or_default()
                        - FIFTY_FIFTY_CHANCE_BPS)
                        .abs();
                    left_delta
                        .cmp(&right_delta)
                        .then_with(|| left.expected_value_cents.cmp(&right.expected_value_cents))
                        .then_with(|| left.sku.cmp(&right.sku))
                });
            }
            Some(preset) => {
                let multiplier_bps = preset
                    .multiplier_bps()
                    .ok_or_else(|| WorldError::InvalidGameRequest("invalid preset".to_string()))?;
                let stake = request.stake_value_cents.ok_or_else(|| {
                    WorldError::InvalidGameRequest(
                        "preset requires positive stake_value_cents".to_string(),
                    )
                })?;
                let target_value = i128::from(stake)
                    .checked_mul(i128::from(multiplier_bps))
                    .map(|value| value / 10_000)
                    .ok_or_else(|| {
                        WorldError::InvalidGameRequest(
                            "preset target arithmetic overflow".to_string(),
                        )
                    })?;
                candidates.sort_by(|left, right| {
                    let left_distance =
                        (i128::from(left.expected_value_cents) - target_value).abs();
                    let right_distance =
                        (i128::from(right.expected_value_cents) - target_value).abs();
                    left_distance
                        .cmp(&right_distance)
                        .then_with(|| left.expected_value_cents.cmp(&right.expected_value_cents))
                        .then_with(|| left.sku.cmp(&right.sku))
                });
            }
        }

        let total = candidates.len();
        let limit_usize = limit as usize;
        let items: Vec<UpgraderTargetView> = candidates
            .into_iter()
            .skip(offset)
            .take(limit_usize)
            .collect();
        let next_offset = offset.saturating_add(items.len());
        let next_cursor = (next_offset < total).then(|| format!("o:{next_offset}"));
        Ok(UpgraderTargetPage {
            items,
            total,
            next_cursor,
        })
    }
}
