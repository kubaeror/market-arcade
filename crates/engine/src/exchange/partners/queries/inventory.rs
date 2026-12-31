use domain::enums::{LockKind, LockScope, TradePlatform};

use super::super::super::state::PartnerRef;
use super::super::types::{PARTNER_INVENTORY_MAX_ITEMS, PartnerInventoryItem, PartnerItemSide};
use super::super::valuation::partner_line_value_cents;

/// Lightweight first stack candidates matching the stack subset and ordering
/// of [`partner_inventory`] (including the global item cap), for bot offers
/// that only need stack SKU/qty pairs.
#[must_use]
pub(crate) fn partner_stack_candidates(
    world: &crate::world::World,
    partner: &PartnerRef,
    limit: usize,
) -> Vec<(String, u64)> {
    if limit == 0 {
        return Vec::new();
    }
    let now = world.world_time_ms;
    let mut instance_count = 0usize;
    if let Some(ids) = world.indexed_owned_instance_ids(&partner.actor_id) {
        for id in ids {
            if instance_count >= PARTNER_INVENTORY_MAX_ITEMS {
                break;
            }
            let Some(instance) = world.inventory.instances.get(id) else {
                continue;
            };
            if instance.is_escrowed()
                || instance.is_locked_for(now, TradePlatform::NonMarket)
                || !world.is_sku_tradable(&instance.sku)
            {
                continue;
            }
            instance_count += 1;
        }
    } else {
        for instance in world.inventory.instances.values() {
            if instance_count >= PARTNER_INVENTORY_MAX_ITEMS {
                break;
            }
            if instance.owner_id != partner.actor_id
                || instance.is_escrowed()
                || instance.is_locked_for(now, TradePlatform::NonMarket)
                || !world.is_sku_tradable(&instance.sku)
            {
                continue;
            }
            instance_count += 1;
        }
    }
    let slots = PARTNER_INVENTORY_MAX_ITEMS
        .saturating_sub(instance_count)
        .min(limit);
    if slots == 0 {
        return Vec::new();
    }
    let mut stacks: std::collections::BTreeMap<String, u64> = std::collections::BTreeMap::new();
    if let Some(ids) = world.indexed_owned_stack_ids(&partner.actor_id) {
        for id in ids {
            let Some(stack) = world.inventory.stacks.get(id) else {
                continue;
            };
            if stack.qty == 0
                || stack.is_locked_for(now, TradePlatform::NonMarket)
                || stack.is_collateral()
            {
                continue;
            }
            if let Some(entry) = stacks.get_mut(&stack.sku) {
                *entry = entry.saturating_add(stack.qty);
            } else {
                stacks.insert(stack.sku.clone(), stack.qty);
            }
        }
    } else {
        for stack in world.inventory.stacks.values() {
            if stack.owner_id != partner.actor_id
                || stack.qty == 0
                || stack.is_locked_for(now, TradePlatform::NonMarket)
                || stack.is_collateral()
            {
                continue;
            }
            if let Some(entry) = stacks.get_mut(&stack.sku) {
                *entry = entry.saturating_add(stack.qty);
            } else {
                stacks.insert(stack.sku.clone(), stack.qty);
            }
        }
    }
    stacks
        .into_iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .take(slots)
        .collect()
}

/// Eligible stack lines for partner offers as `(sku, unit_value_cents)` in
/// [`partner_inventory`] order. Filters, SKU aggregation, sorting and the
/// global [`PARTNER_INVENTORY_MAX_ITEMS`] truncation match the stack subset of
/// [`partner_inventory`] exactly, without building metadata for instances.
#[must_use]
pub(crate) fn partner_stack_offer_values(
    world: &crate::world::World,
    partner: &PartnerRef,
) -> Vec<(String, i64)> {
    let now = world.world_time_ms;
    let mut instance_count = 0usize;
    let instance_eligible = |instance: &crate::inventory::ItemInstance| {
        !instance.is_escrowed()
            && !instance.is_locked_for(now, TradePlatform::NonMarket)
            && world.is_sku_tradable(&instance.sku)
    };
    if let Some(ids) = world.indexed_owned_instance_ids(&partner.actor_id) {
        for id in ids {
            if instance_count >= PARTNER_INVENTORY_MAX_ITEMS {
                break;
            }
            if let Some(instance) = world.inventory.instances.get(id)
                && instance_eligible(instance)
            {
                instance_count += 1;
            }
        }
    } else {
        for instance in world.inventory.instances.values() {
            if instance_count >= PARTNER_INVENTORY_MAX_ITEMS {
                break;
            }
            if instance.owner_id == partner.actor_id && instance_eligible(instance) {
                instance_count += 1;
            }
        }
    }
    let slots = PARTNER_INVENTORY_MAX_ITEMS.saturating_sub(instance_count);
    if slots == 0 {
        return Vec::new();
    }
    let mut stacks: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    if let Some(ids) = world.indexed_owned_stack_ids(&partner.actor_id) {
        for id in ids {
            let Some(stack) = world.inventory.stacks.get(id) else {
                continue;
            };
            if stack.qty > 0
                && !stack.is_locked_for(now, TradePlatform::NonMarket)
                && !stack.is_collateral()
            {
                stacks.insert(stack.sku.clone());
            }
        }
    } else {
        for stack in world.inventory.stacks.values() {
            if stack.owner_id == partner.actor_id
                && stack.qty > 0
                && !stack.is_locked_for(now, TradePlatform::NonMarket)
                && !stack.is_collateral()
            {
                stacks.insert(stack.sku.clone());
            }
        }
    }
    stacks
        .into_iter()
        .filter(|sku| world.is_sku_tradable(sku))
        .take(slots)
        .map(|sku| {
            let unit_value = partner_line_value_cents(
                world,
                partner.model,
                &sku,
                None,
                1,
                PartnerItemSide::PartnerGives,
            )
            .max(1);
            (sku, unit_value)
        })
        .collect()
}

/// Current available partner inventory (unlocked, unescrowed).
#[allow(clippy::too_many_lines)]
#[must_use]
pub fn partner_inventory(
    world: &crate::world::World,
    partner: &PartnerRef,
) -> Vec<PartnerInventoryItem> {
    let now = world.world_time_ms;
    let mut items = Vec::new();
    let owned_instances: Vec<&crate::inventory::ItemInstance> =
        if world.inventory.visible_owner_index().is_some()
            && let Some(ids) = world.indexed_owned_instance_ids(&partner.actor_id)
        {
            ids.filter_map(|id| world.inventory.instances.get(id))
                .collect()
        } else {
            world
                .inventory
                .instances
                .values()
                .filter(|instance| instance.owner_id == partner.actor_id)
                .collect()
        };
    for instance in owned_instances {
        if instance.is_escrowed() || instance.is_locked_for(now, TradePlatform::NonMarket) {
            continue;
        }
        let fvm = world.venue_unit_fvm_cents(&instance.sku, Some(&instance.id));
        let Some(meta) = crate::exchange::trade::trade_item_base(
            world,
            partner,
            None,
            &instance.sku,
            Some(&instance.id),
        ) else {
            continue;
        };
        items.push(PartnerInventoryItem {
            kind: "instance".to_string(),
            instance_id: Some(instance.id.clone()),
            sku: instance.sku.clone(),
            qty: 1,
            float_micro: Some(instance.float_micro),
            wear: instance.wear.clone(),
            edition: instance.edition.clone(),
            pattern_tier: instance.pattern_tier.clone(),
            sticker_count: crate::items::stickers::sticker_slots_used(world, instance).into(),
            sticker_slots: crate::items::stickers::sticker_slots_for_instance(world, instance),
            sticker_slots_free: crate::items::stickers::sticker_slots_for_instance(world, instance)
                .saturating_sub(crate::items::stickers::sticker_slots_used(world, instance)),
            fvm_cents: fvm,
            partner_value_cents: partner_line_value_cents(
                world,
                partner.model,
                &instance.sku,
                Some(&instance.id),
                1,
                PartnerItemSide::PartnerGives,
            ),
            name: meta.name.clone(),
            base_name: meta.base_name.clone(),
            image: meta.image.clone(),
            category: meta.category.clone(),
            category_name: meta.category_name.clone(),
            rarity: meta.rarity.clone(),
            rarity_name: meta.rarity_name.clone(),
            rarity_color: meta.rarity_color.clone(),
            collection: meta.collection.clone(),
            collection_name: meta.collection_name.clone(),
            wear_name: meta.wear_name.clone(),
            stickers: crate::items::stickers::sticker_previews_for_legal_instance(world, instance),
            reference_price_cents: meta.reference_price_cents,
            discount_vs_reference_bps: meta.discount_vs_reference_bps,
            unlock_at_ms: instance.unlock_at_ms,
            lock_scope: instance.lock_scope,
            locked_market: instance.is_locked_for(now, TradePlatform::Market),
            locked_non_market: false,
            lock_kind: instance.lock_kind,
        });
    }
    let mut stacks = std::collections::BTreeMap::<
        String,
        (u64, bool, LockScope, Option<LockKind>, Option<i64>),
    >::new();
    let owned_stacks: Vec<&crate::inventory::ItemStack> =
        if world.inventory.visible_owner_index().is_some()
            && let Some(ids) = world.indexed_owned_stack_ids(&partner.actor_id)
        {
            ids.filter_map(|id| world.inventory.stacks.get(id))
                .collect()
        } else {
            world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == partner.actor_id)
                .collect()
        };
    for stack in owned_stacks {
        if stack.qty > 0
            && !stack.is_locked_for(now, TradePlatform::NonMarket)
            && !stack.is_collateral()
        {
            let market_locked = stack.is_locked_for(now, TradePlatform::Market);
            let entry =
                stacks
                    .entry(stack.sku.clone())
                    .or_insert((0, false, LockScope::Both, None, None));
            entry.0 += stack.qty;
            if market_locked && !entry.1 {
                entry.1 = true;
                entry.2 = stack.lock_scope;
                entry.3 = stack.lock_kind;
                entry.4 = stack.unlock_at_ms;
            }
        }
    }
    for (sku, (qty, locked_market, lock_scope, lock_kind, unlock_at_ms)) in stacks {
        let fvm = world.venue_unit_fvm_cents(&sku, None);
        let Some(meta) = crate::exchange::trade::trade_item_base(world, partner, None, &sku, None)
        else {
            continue;
        };
        items.push(PartnerInventoryItem {
            kind: "stack".to_string(),
            instance_id: None,
            sku: sku.clone(),
            qty,
            float_micro: None,
            wear: None,
            edition: None,
            pattern_tier: None,
            sticker_count: 0,
            sticker_slots: 0,
            sticker_slots_free: 0,
            fvm_cents: fvm,
            partner_value_cents: partner_line_value_cents(
                world,
                partner.model,
                &sku,
                None,
                qty,
                PartnerItemSide::PartnerGives,
            ),
            name: meta.name.clone(),
            base_name: meta.base_name.clone(),
            image: meta.image.clone(),
            category: meta.category.clone(),
            category_name: meta.category_name.clone(),
            rarity: meta.rarity.clone(),
            rarity_name: meta.rarity_name.clone(),
            rarity_color: meta.rarity_color.clone(),
            collection: meta.collection.clone(),
            collection_name: meta.collection_name.clone(),
            wear_name: None,
            stickers: Vec::new(),
            reference_price_cents: meta.reference_price_cents,
            discount_vs_reference_bps: meta.discount_vs_reference_bps,
            unlock_at_ms,
            lock_scope,
            locked_market,
            locked_non_market: false,
            lock_kind,
        });
    }
    items.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.sku.cmp(&b.sku)));
    items.truncate(PARTNER_INVENTORY_MAX_ITEMS);
    items
}
