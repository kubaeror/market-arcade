//! Container preview: drop odds, key availability and EV using current FVM.

use serde::{Deserialize, Serialize};

use super::{
    ContainerOpenRequest, collateral_blocked, resolve_container, resolve_qty, reward_lock_until_ms,
    stack_qty,
};
use crate::error::WorldError;
use crate::valuation::mul_div_sat;

/// One drop-table row shown in the odds preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerOddsEntry {
    /// Target SKU id.
    pub target_sku: String,
    /// Target base item id.
    pub base_id: String,
    /// Human-readable target display name resolved from the catalog.
    #[serde(default)]
    pub target_name: String,
    /// Catalog image filename for the target.
    #[serde(default)]
    pub target_image: String,
    /// Target rarity id.
    pub rarity: String,
    /// Outcome group (`rare_special` or rarity id).
    pub group: String,
    /// Probability in bps.
    pub probability_bps: i64,
    /// Whether this is a rare knife/glove outcome.
    pub is_rare_special: bool,
    /// `StatTrak` upgrade chance in bps.
    pub stat_trak_chance_bps: i64,
    /// `StatTrak` SKU when upgraded.
    pub stat_trak_sku: Option<String>,
    /// Estimated FVM value of the normal outcome in cents.
    pub estimated_value_cents: i64,
    /// Estimated FVM value of the `StatTrak` outcome in cents when applicable.
    pub estimated_stat_trak_value_cents: Option<i64>,
}

/// Container opening preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerPreview {
    /// Container id / base id.
    pub container_id: String,
    /// Container SKU.
    pub sku: String,
    /// Container display name.
    pub name: String,
    /// Container kind.
    pub kind: String,
    /// Whether a key is required.
    pub requires_key: bool,
    /// Matching key SKU when required.
    pub key_sku: Option<String>,
    /// Matching key name when required.
    pub key_name: Option<String>,
    /// Owned containers.
    pub container_qty: u64,
    /// Owned matching keys.
    pub key_qty: u64,
    /// Maximum openable right now (bounded by bulk cap).
    pub max_opens: u64,
    /// Maximum openable ignoring bulk cap.
    pub possible_opens: u64,
    /// Effective requested quantity (`0` when none supplied).
    pub requested_qty: u64,
    /// Whether the requested/all-possible opening is currently valid.
    pub can_open: bool,
    /// Reason code when `can_open` is false.
    pub reason: Option<String>,
    /// Maximum bulk opens per request.
    pub max_bulk_open: u64,
    /// Estimated value of one opening in cents.
    pub ev_per_open_cents: i64,
    /// Estimated total value for `requested_qty` openings in cents.
    pub ev_total_cents: i64,
    /// Drop odds with current FVM estimates.
    pub odds: Vec<ContainerOddsEntry>,
    /// Reward lock applied to outcomes in milliseconds.
    pub lock_ms: i64,
    /// Platform scope of the reward lock (`market` blocks Market only).
    #[serde(default)]
    pub lock_scope: domain::enums::LockScope,
    /// BIG PULL threshold in cents.
    pub big_pull_threshold_cents: i64,
}

fn entry_estimated_value(
    world: &crate::world::World,
    row: &crate::catalog_index::DropRow,
) -> (i64, Option<i64>) {
    let normal = world.sku_fvm_cents(&row.target_sku).max(1);
    let stattrak = row
        .stat_trak_sku
        .as_deref()
        .map(|sku| world.sku_fvm_cents(sku).max(1));
    (normal, stattrak)
}

/// Shared single-row expected drop value in cents for a container drop row.
///
/// Applies the `StatTrak` upgrade chance (when a target SKU exists) and the
/// row probability using integer half-up scaling. Container preview and the
/// T42 fundamental anchor both call this helper so odds/EV stay one formula.
#[must_use]
fn container_drop_ev_cents(
    normal_value_cents: i64,
    stattrak_value_cents: Option<i64>,
    row: &crate::catalog_index::DropRow,
) -> i64 {
    let expected = match stattrak_value_cents {
        Some(st) if row.stat_trak_chance_bps > 0 => {
            let chance = row.stat_trak_chance_bps.clamp(0, 10_000);
            mul_div_sat(normal_value_cents, 10_000 - chance, 10_000)
                .saturating_add(mul_div_sat(st, chance, 10_000))
        }
        _ => normal_value_cents,
    };
    mul_div_sat(expected, row.probability_bps.clamp(0, 10_000), 10_000)
}

/// Shared container EV per open in cents using a caller-supplied price basis.
///
/// Filters the container drop table to tradable rows exactly like preview/open
/// and sums [`container_drop_ev_cents`]. Preview uses current FVM; the T42
/// fundamental anchor passes a non-recursive catalog seed/price basis.
#[must_use]
pub(crate) fn container_ev_per_open_with_price(
    world: &crate::world::World,
    container: &crate::catalog_index::ContainerMeta,
    mut price_of: impl FnMut(&str) -> i64,
) -> i64 {
    let mut total = 0i64;
    for row in &container.drop_table {
        if !world.is_sku_tradable(&row.target_sku) {
            continue;
        }
        let normal = price_of(&row.target_sku).max(1);
        let stattrak = row.stat_trak_sku.as_deref().map(|sku| price_of(sku).max(1));
        total = total.saturating_add(container_drop_ev_cents(normal, stattrak, row));
    }
    total
}

impl crate::world::World {
    /// Previews container odds, key availability and EV using current FVM.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ContainerNotOpenable`] for unknown containers.
    #[allow(clippy::too_many_lines)]
    pub fn preview_container_open(
        &self,
        profile_id: &str,
        request: &ContainerOpenRequest,
    ) -> Result<ContainerPreview, WorldError> {
        self.preview_container_open_inner(profile_id, request, true)
    }

    /// Same preview availability/EV fields as [`Self::preview_container_open`]
    /// without materializing the per-row odds list. Used by bot decision paths
    /// that only inspect EV/capacity, avoiding hundreds of string clones and
    /// duplicate FVM lookups for large containers.
    pub(crate) fn preview_container_open_ev(
        &self,
        profile_id: &str,
        request: &ContainerOpenRequest,
    ) -> Result<ContainerPreview, WorldError> {
        self.preview_container_open_inner(profile_id, request, false)
    }

    #[allow(clippy::too_many_lines)]
    fn preview_container_open_inner(
        &self,
        profile_id: &str,
        request: &ContainerOpenRequest,
        include_odds: bool,
    ) -> Result<ContainerPreview, WorldError> {
        let container = resolve_container(self, &request.sku)?;
        if !container
            .drop_table
            .iter()
            .any(|row| self.is_sku_tradable(&row.target_sku))
        {
            return Err(WorldError::ContainerNotOpenable(container.id.clone()));
        }
        let container_qty = stack_qty(self, profile_id, &container.sku);
        let key_qty = container
            .key_sku
            .as_deref()
            .map_or(0, |key| stack_qty(self, profile_id, key));
        let max_bulk = self.rules.crafting.containers.max_bulk_open.max(1);
        let possible_opens = if container.requires_key {
            container_qty.min(key_qty)
        } else {
            container_qty
        };
        let max_opens = possible_opens.min(max_bulk);
        let requested_probe = if request.all_possible.unwrap_or(false) {
            1
        } else {
            request.qty.unwrap_or(1)
        };
        let collateral_err = collateral_blocked(
            self,
            profile_id,
            &container.sku,
            container_qty,
            requested_probe,
        )
        .or_else(|| {
            container.key_sku.as_deref().and_then(|key_sku| {
                collateral_blocked(self, profile_id, key_sku, key_qty, requested_probe)
            })
        });
        let (requested_qty, _possible, can_open, reason) = if collateral_err.is_some() {
            (
                0,
                possible_opens,
                false,
                Some("collateral_locked".to_string()),
            )
        } else {
            match resolve_qty(
                request,
                container_qty,
                key_qty,
                container.requires_key,
                max_bulk,
                container.key_sku.as_deref(),
            ) {
                Ok((qty, possible, _, _)) => (qty, possible, true, None),
                Err(err) => (0, possible_opens, false, Some(err.code().to_string())),
            }
        };
        let mut odds = if include_odds {
            Vec::with_capacity(container.drop_table.len())
        } else {
            Vec::new()
        };
        let mut ev_per_open = 0i64;
        for row in &container.drop_table {
            if !self.is_sku_tradable(&row.target_sku) {
                continue;
            }
            let (normal, stattrak) = entry_estimated_value(self, row);
            ev_per_open =
                ev_per_open.saturating_add(container_drop_ev_cents(normal, stattrak, row));
            if !include_odds {
                continue;
            }
            let target_meta = self.catalog.sku(&row.target_sku);
            let target_base = self.catalog.base(&row.target_base_id);
            let target_name = target_meta
                .map(|meta| meta.display_name.clone())
                .filter(|name| !name.is_empty())
                .or_else(|| target_base.map(|base| base.name.clone()))
                .unwrap_or_else(|| row.target_sku.clone());
            let target_image = target_meta
                .map(|meta| meta.image.clone())
                .filter(|image| !image.is_empty())
                .unwrap_or_else(|| "placeholder-item.svg".to_string());
            odds.push(ContainerOddsEntry {
                target_sku: row.target_sku.clone(),
                base_id: row.target_base_id.clone(),
                target_name,
                target_image,
                rarity: row.rarity.clone(),
                group: row.group.clone(),
                probability_bps: row.probability_bps,
                is_rare_special: row.is_rare_special,
                stat_trak_chance_bps: row.stat_trak_chance_bps,
                stat_trak_sku: row.stat_trak_sku.clone(),
                estimated_value_cents: normal,
                estimated_stat_trak_value_cents: stattrak,
            });
        }
        Ok(ContainerPreview {
            container_id: container.id.clone(),
            sku: container.sku.clone(),
            name: container.name.clone(),
            kind: container.kind.clone(),
            requires_key: container.requires_key,
            key_sku: container.key_sku.clone(),
            key_name: container.key_name.clone(),
            container_qty,
            key_qty,
            max_opens,
            possible_opens,
            requested_qty,
            can_open,
            reason,
            max_bulk_open: max_bulk,
            ev_per_open_cents: ev_per_open,
            ev_total_cents: ev_per_open.saturating_mul(i64::try_from(requested_qty).unwrap_or(0)),
            odds,
            lock_ms: reward_lock_until_ms(self).saturating_sub(self.world_time_ms),
            lock_scope: domain::enums::LockScope::Market,
            big_pull_threshold_cents: self.rules.crafting.containers.big_pull_threshold_cents,
        })
    }
}
