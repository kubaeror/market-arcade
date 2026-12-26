//! Validation and deterministic slot/stack planning for sticker craft.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::TradePlatform;

use crate::error::WorldError;
use crate::inventory::ItemInstance;

use super::eligibility::{WEAPON_STICKER_SLOTS, sticker_slots_for_instance};
use super::types::{StickerCraftRequest, StickerPlanItem};

pub(super) fn validate_instance(
    world: &crate::world::World,
    profile_id: &str,
    instance_id: &str,
) -> Result<ItemInstance, WorldError> {
    let instance =
        world
            .inventory
            .instances
            .get(instance_id)
            .ok_or_else(|| WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            })?;
    if instance.owner_id != profile_id {
        return Err(WorldError::InstanceNotFound {
            instance_id: instance_id.to_string(),
        });
    }
    let meta = world
        .catalog
        .sku(&instance.sku)
        .ok_or_else(|| WorldError::InvalidSku(instance.sku.clone()))?;
    if meta.stackable {
        return Err(WorldError::InvalidStickerCraft(
            "stickers can only be applied to unique skin instances".to_string(),
        ));
    }
    if instance.is_collateral() {
        return Err(WorldError::CollateralLocked {
            item_id: instance.id.clone(),
        });
    }
    if instance.is_escrowed() {
        return Err(WorldError::InvalidStickerCraft(
            "instance is escrowed in an order".to_string(),
        ));
    }
    if instance.is_locked_for(world.world_time_ms, TradePlatform::NonMarket) {
        return Err(WorldError::ItemLocked {
            item_id: instance.id.clone(),
            unlock_at_ms: instance.unlock_at_ms.unwrap_or(world.world_time_ms),
            lock_scope: instance.lock_scope,
        });
    }
    Ok(instance.clone())
}

pub(super) fn validate_craft_instance(
    world: &crate::world::World,
    profile_id: &str,
    instance_id: &str,
) -> Result<(ItemInstance, u8), WorldError> {
    let instance = validate_instance(world, profile_id, instance_id)?;
    let slots = sticker_slots_for_instance(world, &instance);
    if slots == 0 {
        return Err(WorldError::InvalidStickerCraft(
            "knives, gloves and agents cannot hold stickers".to_string(),
        ));
    }
    Ok((instance, slots))
}

pub(super) fn collect_requested(
    world: &crate::world::World,
    request: &StickerCraftRequest,
) -> Result<Vec<(String, u64)>, WorldError> {
    let slots = WEAPON_STICKER_SLOTS;
    let mut total = 0u64;
    let mut aggregated: BTreeMap<String, u64> = BTreeMap::new();
    let mut order = Vec::new();
    for line in &request.stickers {
        if line.qty == 0 {
            return Err(WorldError::InvalidStickerCraft(
                "sticker quantity must be positive".to_string(),
            ));
        }
        let Some(meta) = world.catalog.sku(&line.sku) else {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        };
        let Some(base) = world.catalog.base(&meta.base_id) else {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        };
        if !meta.stackable || base.item_type != "sticker" {
            return Err(WorldError::InvalidStickerCraft(format!(
                "`{}` is not a sticker SKU",
                line.sku
            )));
        }
        if !aggregated.contains_key(&line.sku) {
            order.push(line.sku.clone());
        }
        *aggregated.entry(line.sku.clone()).or_insert(0) += line.qty;
        total = total.saturating_add(line.qty);
    }
    if total == 0 || total > u64::from(slots) {
        return Err(WorldError::InvalidStickerCraft(format!(
            "apply between 1 and {slots} stickers per action"
        )));
    }
    Ok(order
        .into_iter()
        .filter_map(|sku| aggregated.remove(&sku).map(|qty| (sku, qty)))
        .collect())
}

pub(super) fn plan_slots(
    instance: &ItemInstance,
    max_slots: u8,
    requested: &[(String, u64)],
    world: &crate::world::World,
    profile_id: &str,
) -> Result<Vec<StickerPlanItem>, WorldError> {
    let used: BTreeSet<u8> = instance
        .stickers
        .iter()
        .filter(|sticker| sticker.slot < max_slots)
        .map(|sticker| sticker.slot)
        .collect();
    let free: Vec<u8> = (0..max_slots).filter(|slot| !used.contains(slot)).collect();
    let total: u64 = requested.iter().map(|(_, qty)| *qty).sum();
    if total > free.len() as u64 {
        return Err(WorldError::InvalidStickerCraft(format!(
            "not enough empty sticker slots (free {}, requested {total})",
            free.len()
        )));
    }
    let mut planned = Vec::new();
    let mut slot_iter = free.into_iter();
    for (sku, qty) in requested {
        let plan =
            world.plan_sell_for(TradePlatform::NonMarket, profile_id, sku, true, *qty, None)?;
        let basis = match plan {
            crate::inventory::SellPlan::Stacks(takes) => takes
                .iter()
                .map(|take| take.cost_basis_cents)
                .fold(0i64, i64::saturating_add),
            crate::inventory::SellPlan::Instances(_) => 0,
        };
        let mut left_basis = basis;
        for idx in 0..*qty {
            let remaining_units = qty - idx;
            let share = if remaining_units == 1 {
                left_basis
            } else {
                left_basis / i64::try_from(remaining_units).unwrap_or(1).max(1)
            };
            left_basis = left_basis.saturating_sub(share);
            let Some(slot) = slot_iter.next() else {
                return Err(WorldError::InvalidStickerCraft(
                    "not enough empty sticker slots".to_string(),
                ));
            };
            planned.push(StickerPlanItem {
                slot,
                sticker_sku: sku.clone(),
                cost_basis_cents: share.max(0),
            });
        }
    }
    Ok(planned)
}
