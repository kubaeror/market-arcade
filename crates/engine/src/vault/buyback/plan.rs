//! Buyback validation and planning with typed intake, quota, reserve, lock
//! and ownership checks.

use domain::enums::TradePlatform;
use std::collections::{BTreeMap, BTreeSet};

use super::BuybackRequest;
use crate::error::WorldError;
use crate::vault::intake::QuotaSummary;
use crate::vault::offers::{VaultBuybackSelection, validate_offer_generation};
use crate::vault::pricing::{instance_quote, sku_quote};
use crate::vault::state::IntakeState;

pub(super) struct PlannedBuybackLine {
    pub(super) kind: String,
    pub(super) instance_id: Option<String>,
    pub(super) stack_id: Option<String>,
    pub(super) sku: String,
    pub(super) qty: u64,
    pub(super) unit_price_cents: i64,
    pub(super) line_total_cents: i64,
    pub(super) retail_sale_cents: i64,
    pub(super) intake_state: IntakeState,
    pub(super) category_state: IntakeState,
    pub(super) selected_offer_id: Option<u32>,
}

fn validate_selection_line(
    world: &crate::world::World,
    profile_id: &str,
    sku: &str,
    index: usize,
    selection: &VaultBuybackSelection,
    qty: u64,
    unit_price_cents: i64,
) -> Result<Option<u32>, WorldError> {
    let Some(line) = selection.line(index) else {
        return Ok(None);
    };
    let book = world.vault_offer_book(sku, Some(profile_id))?;
    let requested = line.offer_id.unwrap_or(0);
    validate_offer_generation(book.generation, line.expected_generation, requested)?;
    if let Some(offer_id) = line.offer_id {
        let Some(level) = book
            .bid_levels
            .iter()
            .find(|level| level.offer_id == offer_id)
        else {
            return Err(WorldError::VaultOfferStale {
                offer_id,
                reason: "unknown_offer".to_string(),
            });
        };
        if qty > level.qty {
            return Err(WorldError::VaultOfferStale {
                offer_id,
                reason: "insufficient_level_qty".to_string(),
            });
        }
        if line
            .min_price_cents
            .is_some_and(|min| unit_price_cents < min)
        {
            return Err(WorldError::VaultOfferStale {
                offer_id,
                reason: "price_below_limit".to_string(),
            });
        }
        return Ok(Some(offer_id));
    }
    if line
        .min_price_cents
        .is_some_and(|min| unit_price_cents < min)
    {
        return Err(WorldError::VaultOfferStale {
            offer_id: book.bid_levels.first().map_or(0, |level| level.offer_id),
            reason: "price_below_limit".to_string(),
        });
    }
    Ok(None)
}

pub(super) struct BuybackPlan {
    pub(super) lines: Vec<PlannedBuybackLine>,
    pub(super) total_cents: i64,
    pub(super) item_count: u64,
    pub(super) quota_before: QuotaSummary,
    pub(super) first_bid_depth_units: u64,
}

#[allow(clippy::too_many_lines)]
pub(super) fn plan_buyback(
    world: &crate::world::World,
    profile_id: &str,
    request: &BuybackRequest,
    selection: &VaultBuybackSelection,
) -> Result<BuybackPlan, WorldError> {
    if request.items.is_empty() {
        return Err(WorldError::InvalidQty(
            "no items selected for buyback".to_string(),
        ));
    }
    let min_operating = world.rules.vault.house.reserve_min_operating_cents.max(0);
    let reserve = world.vault_reserve_cents();
    if reserve < min_operating {
        return Err(WorldError::VaultReserveLow);
    }
    let mut seen_instances = BTreeSet::new();
    let mut seen_stack_skus = BTreeSet::new();
    let mut seen_stack_ids = BTreeSet::new();
    let mut seen_exact_skus = BTreeSet::new();
    let mut planned_sku_units: BTreeMap<String, u64> = BTreeMap::new();
    let mut category_statuses: BTreeMap<String, crate::vault::CategoryCapStatus> = BTreeMap::new();
    let mut lines = Vec::new();
    let mut first_bid_depth_units = 0u64;
    let now = world.world_time_ms;
    let min_margin = i64::try_from(world.rules.vault.min_buyback_margin_bps)
        .unwrap_or(300)
        .clamp(0, 9_999);
    let min_buyback = world.rules.vault.pricing.min_buyback_cents.max(1);
    for (index, item) in request.items.iter().enumerate() {
        let has_instance = item.instance_id.is_some();
        let has_sku = item.sku.is_some();
        if has_instance == has_sku {
            return Err(WorldError::InvalidQty(
                "each buyback line needs exactly one of instance_id or sku".to_string(),
            ));
        }
        if has_instance && item.stack_id.is_some() {
            return Err(WorldError::InvalidQty(
                "stack_id is only valid on stack lines".to_string(),
            ));
        }
        if let Some(instance_id) = &item.instance_id {
            if !seen_instances.insert(instance_id.clone()) {
                return Err(WorldError::InvalidQty(format!(
                    "duplicate instance id `{instance_id}`"
                )));
            }
            let qty = item.qty.unwrap_or(1);
            if qty != 1 {
                return Err(WorldError::InvalidQty(
                    "unique instance line quantity must be 1".to_string(),
                ));
            }
            let instance = world.inventory.instances.get(instance_id).ok_or_else(|| {
                WorldError::InstanceNotFound {
                    instance_id: instance_id.clone(),
                }
            })?;
            if instance.owner_id != profile_id {
                return Err(WorldError::InstanceNotFound {
                    instance_id: instance_id.clone(),
                });
            }
            if instance.is_collateral() {
                return Err(WorldError::CollateralLocked {
                    item_id: instance_id.clone(),
                });
            }
            if instance.escrow_order_id.is_some() {
                return Err(WorldError::InvalidQty(format!(
                    "instance `{instance_id}` is escrowed in an order"
                )));
            }
            if instance.is_locked_for(now, TradePlatform::NonMarket) {
                return Err(WorldError::ItemLocked {
                    item_id: instance_id.clone(),
                    unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                    lock_scope: instance.lock_scope,
                });
            }
            world.ensure_sku_tradable(&instance.sku)?;
            let meta = world
                .catalog
                .sku(&instance.sku)
                .ok_or_else(|| WorldError::InvalidSku(instance.sku.clone()))?;
            if meta.stackable {
                return Err(WorldError::InvalidQty(format!(
                    "`{}` is stackable; use sku + qty",
                    instance.sku
                )));
            }
            if world.vault_discontinued_supply(&instance.sku) {
                return Err(WorldError::VaultBuybackSuspended {
                    sku: instance.sku.clone(),
                });
            }
            let quote = instance_quote(world, instance, Some(profile_id))?;
            let intake_state = world.vault_effective_intake_state(&instance.sku);
            let category_state = category_statuses
                .entry(meta.category.clone())
                .or_insert_with(|| world.vault_category_cap_status(&meta.category))
                .state;
            if !category_state.accepts_buyback() {
                return Err(WorldError::VaultIntakeFull {
                    sku: instance.sku.clone(),
                });
            }
            if !intake_state.accepts_buyback() {
                return Err(WorldError::VaultIntakeFull {
                    sku: instance.sku.clone(),
                });
            }
            let Some(quoted_price) = quote.buyback_cents else {
                if world.vault_reserve_cents()
                    < world.rules.vault.house.reserve_min_operating_cents.max(0)
                {
                    return Err(WorldError::VaultReserveLow);
                }
                return Err(WorldError::VaultBuybackSuspended {
                    sku: instance.sku.clone(),
                });
            };
            if index == 0 {
                first_bid_depth_units = crate::vault::offers::vault_buyback_depth_units(
                    world,
                    &instance.sku,
                    quoted_price,
                );
            }
            let unit_price = if instance.promo_purchase {
                let cap = crate::vault::buyback_guard_cap(instance.cost_basis_cents, min_margin);
                let capped = quoted_price.min(cap);
                if capped < min_buyback {
                    return Err(WorldError::VaultBuybackSuspended {
                        sku: instance.sku.clone(),
                    });
                }
                capped
            } else {
                quoted_price
            };
            let stock = world.vault_stock_units(&instance.sku);
            let planned_units = planned_sku_units.get(&instance.sku).copied().unwrap_or(0);
            if stock.saturating_add(planned_units).saturating_add(1)
                > world.vault_hard_cap_units(&instance.sku)
            {
                return Err(WorldError::VaultIntakeFull {
                    sku: instance.sku.clone(),
                });
            }
            let selected_offer_id = validate_selection_line(
                world,
                profile_id,
                &instance.sku,
                index,
                selection,
                1,
                unit_price,
            )?;
            *planned_sku_units.entry(instance.sku.clone()).or_insert(0) += 1;
            lines.push((
                index,
                PlannedBuybackLine {
                    kind: "instance".to_string(),
                    instance_id: item.instance_id.clone(),
                    stack_id: None,
                    sku: instance.sku.clone(),
                    qty: 1,
                    unit_price_cents: unit_price,
                    line_total_cents: unit_price,
                    retail_sale_cents: quote.sale_cents,
                    intake_state,
                    category_state,
                    selected_offer_id,
                },
            ));
        } else {
            let sku = item
                .sku
                .clone()
                .ok_or_else(|| WorldError::InvalidSku(String::new()))?;
            let meta = world
                .catalog
                .sku(&sku)
                .ok_or_else(|| WorldError::InvalidSku(sku.clone()))?;
            if !meta.stackable {
                return Err(WorldError::InvalidQty(format!(
                    "`{sku}` is a unique variant; use instance_id"
                )));
            }
            if world.vault_discontinued_supply(&sku) {
                return Err(WorldError::VaultBuybackSuspended { sku });
            }
            let qty = item.qty.unwrap_or(1);
            if qty == 0 {
                return Err(WorldError::InvalidQty(
                    "buyback quantity must be positive".to_string(),
                ));
            }
            let exact_stack_id = item.stack_id.as_ref();
            let takes = if let Some(stack_id) = exact_stack_id {
                if !seen_stack_ids.insert(stack_id.clone()) {
                    return Err(WorldError::InvalidQty(format!(
                        "duplicate stack id `{stack_id}`"
                    )));
                }
                if seen_stack_skus.contains(&sku) {
                    return Err(WorldError::InvalidQty(format!(
                        "combine `{sku}` exact stack lines or SKU quantity lines, not both"
                    )));
                }
                seen_exact_skus.insert(sku.clone());
                vec![world.plan_stack_take_exact_for(
                    TradePlatform::NonMarket,
                    profile_id,
                    &sku,
                    stack_id,
                    qty,
                )?]
            } else {
                if seen_exact_skus.contains(&sku) {
                    return Err(WorldError::InvalidQty(format!(
                        "combine `{sku}` exact stack lines or SKU quantity lines, not both"
                    )));
                }
                if !seen_stack_skus.insert(sku.clone()) {
                    return Err(WorldError::InvalidQty(format!(
                        "combine `{sku}` stack lines into one quantity"
                    )));
                }
                // Validates ownership, unlocks and availability of stack units. We
                // inspect the planned takes so promo-purchased units stay capped
                // to their purchase basis on Vault buyback.
                match world.plan_sell_for(
                    TradePlatform::NonMarket,
                    profile_id,
                    &sku,
                    true,
                    qty,
                    None,
                )? {
                    crate::inventory::SellPlan::Stacks(takes) => takes,
                    crate::inventory::SellPlan::Instances(_) => Vec::new(),
                }
            };
            let mut promo_cap_unit: Option<i64> = None;
            for take in &takes {
                if world
                    .inventory
                    .stacks
                    .get(&take.stack_id)
                    .is_some_and(|stack| stack.promo_purchase)
                {
                    let total_cap =
                        crate::vault::buyback_guard_cap(take.cost_basis_cents, min_margin);
                    let cap_unit = total_cap / i64::try_from(take.qty.max(1)).unwrap_or(1);
                    promo_cap_unit =
                        Some(promo_cap_unit.map_or(cap_unit, |current| current.min(cap_unit)));
                }
            }
            let quote = sku_quote(world, &sku, Some(profile_id))?;
            let intake_state = world.vault_effective_intake_state(&sku);
            let category_state = category_statuses
                .entry(meta.category.clone())
                .or_insert_with(|| world.vault_category_cap_status(&meta.category))
                .state;
            if !category_state.accepts_buyback() || !intake_state.accepts_buyback() {
                return Err(WorldError::VaultIntakeFull { sku: sku.clone() });
            }
            let Some(quoted_price) = quote.buyback_cents else {
                if quote.buyback_suspended {
                    return Err(WorldError::VaultBuybackSuspended { sku });
                }
                if world.vault_reserve_cents()
                    < world.rules.vault.house.reserve_min_operating_cents.max(0)
                {
                    return Err(WorldError::VaultReserveLow);
                }
                return Err(WorldError::VaultBuybackSuspended { sku });
            };
            if index == 0 {
                first_bid_depth_units =
                    crate::vault::offers::vault_buyback_depth_units(world, &sku, quoted_price);
            }
            let unit_price = if let Some(cap) = promo_cap_unit {
                let capped = quoted_price.min(cap);
                if capped < min_buyback {
                    return Err(WorldError::VaultBuybackSuspended { sku });
                }
                capped
            } else {
                quoted_price
            };
            let stock = world.vault_stock_units(&sku);
            let planned_units = planned_sku_units.get(&sku).copied().unwrap_or(0);
            if stock.saturating_add(planned_units).saturating_add(qty)
                > world.vault_hard_cap_units(&sku)
            {
                return Err(WorldError::VaultIntakeFull { sku });
            }
            let selected_offer_id = validate_selection_line(
                world, profile_id, &sku, index, selection, qty, unit_price,
            )?;
            *planned_sku_units.entry(sku.clone()).or_insert(0) += qty;
            lines.push((
                index,
                PlannedBuybackLine {
                    kind: "stack".to_string(),
                    instance_id: None,
                    stack_id: exact_stack_id.cloned(),
                    sku: sku.clone(),
                    qty,
                    unit_price_cents: unit_price,
                    line_total_cents: unit_price
                        .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
                    retail_sale_cents: quote.sale_cents,
                    intake_state,
                    category_state,
                    selected_offer_id,
                },
            ));
        }
    }
    lines.sort_by_key(|(index, _)| *index);
    let planned: Vec<PlannedBuybackLine> = lines.into_iter().map(|(_, line)| line).collect();
    // Category unit/value caps (explicit, including near-cap requests).
    let mut category_add: BTreeMap<String, (u64, i64)> = BTreeMap::new();
    for line in &planned {
        let category = world
            .catalog
            .sku(&line.sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let unit_fvm = world.sku_fvm_cents(&line.sku).max(1);
        let entry = category_add.entry(category).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(line.qty);
        entry.1 = entry.1.saturating_add(
            i64::try_from(line.qty)
                .unwrap_or(0)
                .saturating_mul(unit_fvm),
        );
    }
    for (category, (add_units, add_fvm)) in category_add {
        let status = category_statuses
            .get(&category)
            .cloned()
            .unwrap_or_else(|| world.vault_category_cap_status(&category));
        if status.units.saturating_add(add_units) > status.max_units.max(1)
            || status.fvm_cents.saturating_add(add_fvm) > status.max_fvm_cents.max(1)
        {
            let sku = planned
                .iter()
                .find(|line| {
                    world
                        .catalog
                        .sku(&line.sku)
                        .is_some_and(|meta| meta.category == category)
                })
                .map_or_else(String::new, |line| line.sku.clone());
            return Err(WorldError::VaultIntakeFull { sku });
        }
    }
    let total_cents = planned
        .iter()
        .map(|line| line.line_total_cents)
        .fold(0i64, i64::saturating_add);
    let item_count = planned
        .iter()
        .map(|line| line.qty)
        .fold(0u64, u64::saturating_add);
    if total_cents > reserve {
        return Err(WorldError::VaultReserveLow);
    }
    // Aggregated rolling quota checks.
    let quota_before = world.vault_quota_limits(profile_id);
    let remaining_units = quota_before
        .limit_units
        .saturating_sub(quota_before.used_units);
    if item_count > remaining_units {
        return Err(WorldError::VaultQuotaExceeded {
            scope: "units".to_string(),
            remaining: remaining_units,
        });
    }
    let remaining_value = quota_before
        .limit_value_cents
        .saturating_sub(quota_before.used_value_cents)
        .max(0);
    if total_cents > remaining_value {
        return Err(WorldError::VaultQuotaExceeded {
            scope: "value".to_string(),
            remaining: u64::try_from(remaining_value).unwrap_or(0),
        });
    }
    let mut sku_units: BTreeMap<String, u64> = BTreeMap::new();
    for line in &planned {
        *sku_units.entry(line.sku.clone()).or_insert(0) += line.qty;
    }
    for (sku, units) in sku_units {
        let limit = world.vault_sku_quota_limit(&quota_before, &sku);
        let used = quota_before.used_sku_units.get(&sku).copied().unwrap_or(0);
        let remaining = limit.saturating_sub(used);
        if units > remaining {
            return Err(WorldError::VaultQuotaExceeded {
                scope: "sku_units".to_string(),
                remaining,
            });
        }
    }
    Ok(BuybackPlan {
        lines: planned,
        total_cents,
        item_count,
        quota_before,
        first_bid_depth_units,
    })
}
