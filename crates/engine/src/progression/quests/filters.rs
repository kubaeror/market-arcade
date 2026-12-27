//! Objective filter matching and acquire-item inventory queries.

use domain::content::ObjectiveFilters;

use super::super::events::ProgressEvent;
use crate::world::World;

/// Whether an event matches every present filter on an objective.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn filters_match(
    world: &World,
    event: &ProgressEvent,
    filters: Option<&ObjectiveFilters>,
) -> bool {
    let Some(filters) = filters else {
        return true;
    };
    if let Some(venues) = &filters.venue
        && !event
            .venue
            .as_deref()
            .is_some_and(|venue| venues.iter().any(|allowed| allowed == venue))
    {
        return false;
    }
    let meta = event.sku.as_deref().and_then(|sku| world.catalog.sku(sku));
    if let Some(category) = &filters.category {
        let value = event
            .category
            .as_deref()
            .or_else(|| meta.map(|meta| meta.category.as_str()));
        if value != Some(category.as_str()) {
            return false;
        }
    }
    if let Some(rarity) = &filters.rarity {
        let value = event
            .rarity
            .as_deref()
            .or_else(|| meta.map(|meta| meta.rarity.as_str()));
        if value != Some(rarity.as_str()) {
            return false;
        }
    }
    if let Some(base_id) = &filters.base_id {
        let value = event
            .base_id
            .as_deref()
            .or_else(|| meta.map(|meta| meta.base_id.as_str()));
        if value != Some(base_id.as_str()) {
            return false;
        }
    }
    if let Some(sku) = &filters.sku
        && event.sku.as_deref() != Some(sku.as_str())
    {
        return false;
    }
    if let Some(wear) = &filters.wear {
        let value = event
            .wear
            .as_deref()
            .or_else(|| meta.and_then(|meta| meta.wear.as_deref()));
        if value != Some(wear.as_str()) {
            return false;
        }
    }
    if let Some(edition) = &filters.edition {
        let value = event
            .edition
            .as_deref()
            .or_else(|| meta.and_then(|meta| meta.edition.as_deref()));
        if value != Some(edition.as_str()) {
            return false;
        }
    }
    if let Some(promo) = filters.promo
        && event.promo != promo
    {
        return false;
    }
    if let Some(contact) = &filters.contact
        && event.contact.as_deref() != Some(contact.as_str())
    {
        return false;
    }
    if let Some(kinds) = &filters.event_kinds {
        let matched = if event.kind == domain::enums::ObjectiveKind::WitnessEvent {
            event
                .event_kind
                .as_deref()
                .is_some_and(|kind| kinds.iter().any(|allowed| allowed == kind))
        } else {
            event
                .active_event_kinds
                .iter()
                .any(|active| kinds.iter().any(|allowed| allowed == active))
        };
        if !matched {
            return false;
        }
    }
    if let Some(source) = &filters.source {
        let matched = event.source.as_deref() == Some(source.as_str())
            || event
                .sources
                .iter()
                .any(|item_source| item_source == source);
        if !matched {
            return false;
        }
    }
    if let Some(quest_category) = &filters.quest_category
        && event.quest_category.as_deref() != Some(quest_category.as_str())
    {
        return false;
    }
    if let Some(min_stickers) = filters.min_sticker_count
        && event.sticker_count < min_stickers
    {
        return false;
    }
    if let Some(container_kind) = &filters.container_kind
        && event.container_kind.as_deref() != Some(container_kind.as_str())
    {
        return false;
    }
    if let Some(channel) = &filters.article_channel
        && event.article_channel.as_deref() != Some(channel.as_str())
    {
        return false;
    }
    if let Some(min_float) = filters.min_float_micro
        && event
            .float_micro
            .is_none_or(|value| value < i64::try_from(min_float).unwrap_or(i64::MAX))
    {
        return false;
    }
    if let Some(max_float) = filters.max_float_micro
        && event
            .float_micro
            .is_none_or(|value| value > i64::try_from(max_float).unwrap_or(i64::MAX))
    {
        return false;
    }
    true
}

/// Number of owned units matching `filters` for `acquire_item`.
pub(super) fn acquired_units_matching(
    world: &World,
    profile_id: &str,
    filters: Option<&ObjectiveFilters>,
) -> u64 {
    let mut total = 0u64;
    let owned_instances: Vec<&crate::inventory::ItemInstance> =
        if let Some(ids) = world.indexed_owned_instance_ids(profile_id) {
            ids.filter_map(|id| world.inventory.instances.get(id))
                .collect()
        } else {
            world
                .inventory
                .instances
                .values()
                .filter(|instance| instance.owner_id == profile_id)
                .collect()
        };
    for instance in owned_instances {
        let Some(meta) = world.catalog.sku(&instance.sku) else {
            continue;
        };
        if !meta_matches(meta, &instance.sku, filters) {
            continue;
        }
        if let Some(filters) = filters {
            if let Some(min) = filters.min_float_micro
                && instance.float_micro < i64::try_from(min).unwrap_or(i64::MAX)
            {
                continue;
            }
            if let Some(max) = filters.max_float_micro
                && instance.float_micro > i64::try_from(max).unwrap_or(i64::MAX)
            {
                continue;
            }
            if let Some(min_stickers) = filters.min_sticker_count
                && crate::items::stickers::legal_stickers(world, instance).len()
                    < usize::from(min_stickers)
            {
                continue;
            }
        }
        total = total.saturating_add(1);
    }
    let owned_stacks: Vec<&crate::inventory::ItemStack> =
        if let Some(ids) = world.indexed_owned_stack_ids(profile_id) {
            ids.filter_map(|id| world.inventory.stacks.get(id))
                .collect()
        } else {
            world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == profile_id)
                .collect()
        };
    for stack in owned_stacks {
        if stack.qty == 0 {
            continue;
        }
        let Some(meta) = world.catalog.sku(&stack.sku) else {
            continue;
        };
        if !meta_matches(meta, &stack.sku, filters) {
            continue;
        }
        if let Some(filters) = filters {
            if filters.min_float_micro.is_some() || filters.max_float_micro.is_some() {
                continue;
            }
            if filters.min_sticker_count.is_some_and(|min| min > 0) {
                continue;
            }
        }
        total = total.saturating_add(stack.qty);
    }
    total
}

pub(super) fn meta_matches(
    meta: &crate::catalog_index::SkuMeta,
    sku: &str,
    filters: Option<&ObjectiveFilters>,
) -> bool {
    let Some(filters) = filters else {
        return true;
    };
    if let Some(category) = &filters.category
        && meta.category != *category
    {
        return false;
    }
    if let Some(rarity) = &filters.rarity
        && meta.rarity != *rarity
    {
        return false;
    }
    if let Some(base_id) = &filters.base_id
        && meta.base_id != *base_id
    {
        return false;
    }
    if let Some(wanted_sku) = &filters.sku
        && sku != wanted_sku
    {
        return false;
    }
    if let Some(wear) = &filters.wear
        && meta.wear.as_deref() != Some(wear.as_str())
    {
        return false;
    }
    if let Some(edition) = &filters.edition
        && meta.edition.as_deref() != Some(edition.as_str())
    {
        return false;
    }
    true
}
