use std::collections::BTreeSet;

use domain::games::ELIGIBLE_GAME_CATEGORIES;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::value::{
    expected_intrinsic_value_cents_from_premiums, unique_authored_bounds,
    world_usable_reference_price_cents,
};
use crate::world::World;

use super::UpgradePreset;

const TARGET_SEARCH_DEFAULT_LIMIT: u32 = 20;
const TARGET_SEARCH_MAX_LIMIT: u32 = 50;
const TARGET_SEARCH_QUERY_MAX_CHARS: usize = 64;
const FIFTY_FIFTY_CHANCE_BPS: i64 = 5_000;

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

pub(super) fn target_name(world: &World, meta: &crate::catalog_index::SkuMeta) -> String {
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
                let actor = self.resolve_game_actor(id)?;
                actor.is_profile().then_some(actor)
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
            .as_ref()
            .and_then(|actor| self.games.profile(&actor.id))
            .map_or_else(BTreeSet::new, |state| {
                state
                    .preferences
                    .favorite_target_skus
                    .iter()
                    .cloned()
                    .collect()
            });
        let favorites_only = request.favorites_only.unwrap_or(false);

        let mut candidates: Vec<UpgraderTargetView> = Vec::new();
        for (sku, meta) in &self.catalog.skus {
            if !ELIGIBLE_GAME_CATEGORIES.contains(&meta.category.as_str())
                || !self.is_sku_tradable(sku)
            {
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
