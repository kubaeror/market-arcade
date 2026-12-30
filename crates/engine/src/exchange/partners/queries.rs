//! Partner descriptor queries and available inventory projections.

use domain::enums::{ContactId, LockKind, LockScope, TradePlatform, Wallet};

use super::super::state::PartnerRef;
use super::resolve::{partner_name, resolve_partner};
use super::types::{
    PARTNER_INVENTORY_MAX_ITEMS, PARTNER_PAGE_DEFAULT_LIMIT, PARTNER_PAGE_MAX_LIMIT, PartnerInfo,
    PartnerInventoryItem, PartnerItemSide, PartnerPage,
};
use super::valuation::partner_line_value_cents;
use crate::venues::{PROFILE_PREFIX, TRADE_DESK_PARTNER_ID, contact_actor, legacy_venue_bot_label};

/// Builds partner info and optional contact unlock state for a viewer.
#[must_use]
pub fn partner_info(
    world: &crate::world::World,
    partner: PartnerRef,
    viewer: Option<&str>,
) -> PartnerInfo {
    let name = partner_name(world, &partner);
    let model = partner.model;
    let inventory = partner_inventory(world, &partner);
    let unlocked = if let Some(contact) = partner.contact {
        viewer.is_none_or(|profile| world.contact_level(profile, contact).1)
    } else {
        partner.unlocked
    };
    let mut partner = partner;
    partner.unlocked = unlocked;
    PartnerInfo {
        margin_bps: model.margin_bps(),
        counter_max_shortfall_bps: model.counter_max_shortfall_bps(),
        vault_balance_cents: world.venue_balance(&partner.actor_id, Wallet::Vault),
        inventory_positions: inventory.len(),
        partner,
        name,
    }
}

/// Lists bounded partners visible to a viewer (Trade Desk, contacts, bot
/// partners and other local profiles). Defaults to the bounded first page.
#[must_use]
pub fn list_partners(world: &crate::world::World, viewer: Option<&str>) -> Vec<PartnerInfo> {
    list_partners_page(world, viewer, None, Some(PARTNER_PAGE_DEFAULT_LIMIT), None).items
}

/// Lightweight partner list for autonomous incoming offers: exactly the
/// non-profile, unlocked, non-trade-desk partners from [`list_partners`]'s
/// default page that have at least one available inventory position, without
/// building full [`PartnerInfo`] / [`partner_inventory`] metadata.
#[must_use]
pub(crate) fn list_partners_for_offers(
    world: &crate::world::World,
    viewer: Option<&str>,
) -> Vec<PartnerRef> {
    partner_candidates(world, viewer)
        .into_iter()
        .map(|(id, _)| id)
        .take(PARTNER_PAGE_DEFAULT_LIMIT)
        .filter_map(|id| resolve_partner(world, &id, viewer).ok())
        .filter(|partner| partner.unlocked)
        .filter(|partner| {
            !partner.is_profile()
                && partner.id != TRADE_DESK_PARTNER_ID
                && has_available_partner_inventory(world, partner)
        })
        .collect()
}

fn has_available_partner_inventory(world: &crate::world::World, partner: &PartnerRef) -> bool {
    let now = world.world_time_ms;
    let sku_available = |sku: &str| world.is_sku_tradable(sku) && world.catalog.sku(sku).is_some();
    if let Some(ids) = world.indexed_owned_instance_ids(&partner.actor_id) {
        for id in ids {
            let Some(instance) = world.inventory.instances.get(id) else {
                continue;
            };
            if !instance.is_escrowed()
                && !instance.is_locked_for(now, TradePlatform::NonMarket)
                && sku_available(&instance.sku)
            {
                return true;
            }
        }
    } else {
        for instance in world.inventory.instances.values() {
            if instance.owner_id == partner.actor_id
                && !instance.is_escrowed()
                && !instance.is_locked_for(now, TradePlatform::NonMarket)
                && sku_available(&instance.sku)
            {
                return true;
            }
        }
    }
    if let Some(ids) = world.indexed_owned_stack_ids(&partner.actor_id) {
        for id in ids {
            let Some(stack) = world.inventory.stacks.get(id) else {
                continue;
            };
            if stack.qty > 0
                && !stack.is_locked_for(now, TradePlatform::NonMarket)
                && !stack.is_collateral()
                && sku_available(&stack.sku)
            {
                return true;
            }
        }
    } else {
        for stack in world.inventory.stacks.values() {
            if stack.owner_id == partner.actor_id
                && stack.qty > 0
                && !stack.is_locked_for(now, TradePlatform::NonMarket)
                && !stack.is_collateral()
                && sku_available(&stack.sku)
            {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_lines)]
fn partner_candidates(world: &crate::world::World, viewer: Option<&str>) -> Vec<(String, String)> {
    let mut candidates: Vec<(String, String)> = Vec::new();
    candidates.push((
        TRADE_DESK_PARTNER_ID.to_string(),
        "trade_desk vault730 trade desk".to_string(),
    ));
    for contact in ContactId::ALL {
        let id = contact_actor(contact);
        let mut haystack = id.clone();
        if let Some(definition) = world.contacts.get(&contact) {
            haystack.push(' ');
            haystack.push_str(&definition.name);
            haystack.push(' ');
            haystack.push_str(&definition.nickname);
        }
        candidates.push((id, haystack));
    }
    for bot in crate::venues::LEGACY_VENUE_BOT_ACTORS {
        let label = legacy_venue_bot_label(bot).unwrap_or(bot);
        candidates.push((bot.to_string(), format!("{bot} {label}")));
    }
    // Active named/generated firms are first-class partners on their own
    // canonical actor accounts; archived/inactive firms are not tradable.
    for bot in world.bots.bots.values() {
        if !bot.agent_status().is_active() {
            continue;
        }
        if viewer.is_some_and(|viewer| viewer == bot.actor_id) {
            continue;
        }
        let Some(actor_id) = world.firm_actor_id(&bot.id) else {
            continue;
        };
        let haystack = [
            actor_id.as_str(),
            bot.id.as_str(),
            bot.name.as_str(),
            bot.slug.as_str(),
            bot.archetype.as_str(),
            bot.tagline.as_str(),
        ]
        .join(" ");
        candidates.push((actor_id, haystack));
    }
    for profile in &world.profiles {
        if !profile.retired && viewer.is_none_or(|viewer| viewer != profile.id) {
            let id = format!("{PROFILE_PREFIX}{}", profile.id);
            candidates.push((id.clone(), format!("{id} {} {}", profile.id, profile.name)));
        }
    }
    // House trade desk, contacts, legacy venue bots and local profiles must
    // stay visible in the default bounded page even with a 1,000-agent roster;
    // generated/founder agents follow deterministically by id.
    candidates.sort_by(|a, b| {
        partner_priority(&a.0)
            .cmp(&partner_priority(&b.0))
            .then_with(|| a.0.cmp(&b.0))
    });
    candidates.dedup_by(|a, b| a.0 == b.0);
    candidates
}

fn partner_priority(id: &str) -> u8 {
    if id == TRADE_DESK_PARTNER_ID {
        0
    } else if id.starts_with("contact_") {
        1
    } else if crate::venues::LEGACY_VENUE_BOT_ACTORS.contains(&id) {
        2
    } else if id.starts_with(PROFILE_PREFIX) {
        3
    } else {
        4
    }
}

/// Deterministic bounded partner page with optional case-insensitive search
/// and exclusive id cursor (stable id tie-break).
#[must_use]
pub fn list_partners_page(
    world: &crate::world::World,
    viewer: Option<&str>,
    query: Option<&str>,
    limit: Option<usize>,
    cursor: Option<&str>,
) -> PartnerPage {
    let limit = limit
        .unwrap_or(PARTNER_PAGE_DEFAULT_LIMIT)
        .clamp(1, PARTNER_PAGE_MAX_LIMIT);
    let needle = query
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    let cursor = cursor.map(str::trim).filter(|value| !value.is_empty());
    let filtered: Vec<String> = partner_candidates(world, viewer)
        .into_iter()
        .filter(|(_, haystack)| {
            needle
                .as_deref()
                .is_none_or(|needle| haystack.to_ascii_lowercase().contains(needle))
        })
        .map(|(id, _)| id)
        .collect();
    let total = filtered.len();
    let remaining: Vec<String> = match cursor {
        Some(cursor) => {
            if let Some(position) = filtered.iter().position(|id| id == cursor) {
                filtered.into_iter().skip(position + 1).collect()
            } else {
                filtered
                    .into_iter()
                    .filter(|id| id.as_str() > cursor)
                    .collect()
            }
        }
        None => filtered,
    };
    let has_more = remaining.len() > limit;
    let page_ids: Vec<String> = remaining.into_iter().take(limit).collect();
    let next_cursor = if has_more {
        page_ids.last().cloned()
    } else {
        None
    };
    let items = page_ids
        .into_iter()
        .filter_map(|id| resolve_partner(world, &id, viewer).ok())
        .filter(|partner| partner.unlocked || partner.contact.is_some())
        .map(|partner| partner_info(world, partner, viewer))
        .collect();
    PartnerPage {
        items,
        total,
        limit,
        next_cursor,
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exchange::PartnerModel;
    use crate::inventory::{ItemInstance, ItemStack};
    use crate::items::provenance::InstanceProvenance;
    use crate::world::{World, initialize_new_world};
    use domain::enums::{ContactId, Difficulty, LockKind, LockScope};

    const T0: i64 = 1_700_006_400_000;

    fn test_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    fn test_partner(actor_id: &str, model: PartnerModel) -> PartnerRef {
        PartnerRef {
            id: format!("partner_{actor_id}"),
            actor_id: actor_id.to_string(),
            kind: "bot".to_string(),
            model,
            contact: None,
            profile_id: None,
            unlocked: true,
        }
    }

    fn make_stack(id: &str, owner_id: &str, sku: &str, qty: u64) -> ItemStack {
        ItemStack {
            id: id.to_string(),
            owner_id: owner_id.to_string(),
            sku: sku.to_string(),
            qty,
            cost_basis_total_cents: 0,
            acquired_at_ms: 0,
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: LockScope::Both,
            source: String::new(),
            origin_source: String::new(),
            locker_id: None,
            collateral_id: None,
            promo_purchase: false,
        }
    }

    fn make_instance(id: &str, owner_id: &str, sku: &str) -> ItemInstance {
        ItemInstance {
            id: id.to_string(),
            sku: sku.to_string(),
            owner_id: owner_id.to_string(),
            float_micro: 0,
            wear: None,
            edition: None,
            pattern_seed: None,
            acquired_at_ms: 0,
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: LockScope::Both,
            cost_basis_cents: 0,
            source: String::new(),
            origin_source: String::new(),
            escrow_order_id: None,
            collateral_id: None,
            pattern_label: None,
            pattern_tier: None,
            stickers: Vec::new(),
            locker_id: None,
            provenance: InstanceProvenance::default(),
            promo_purchase: false,
        }
    }

    fn expected_stack_values(world: &World, partner: &PartnerRef) -> Vec<(String, i64)> {
        partner_inventory(world, partner)
            .into_iter()
            .filter(|item| item.kind == "stack" && item.qty > 0)
            .map(|item| {
                let unit_value = partner_line_value_cents(
                    world,
                    partner.model,
                    &item.sku,
                    None,
                    1,
                    PartnerItemSide::PartnerGives,
                )
                .max(1);
                (item.sku, unit_value)
            })
            .collect()
    }

    #[test]
    fn partner_stack_offer_values_match_partner_inventory_filter() {
        let mut world = test_world();
        let actor = "actor_offer_parity";
        let partner = test_partner(actor, PartnerModel::Collector);
        let stack_skus: Vec<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .collect();
        assert!(stack_skus.len() >= 4, "needs representative stack SKUs");
        let unique_sku = world
            .catalog
            .skus
            .iter()
            .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .expect("tradable unique SKU");
        let now = world.world_time_ms;

        world.inventory.instances.insert(
            "inst_offer_ok".to_string(),
            make_instance("inst_offer_ok", actor, &unique_sku),
        );
        let mut escrowed = make_instance("inst_offer_escrow", actor, &unique_sku);
        escrowed.escrow_order_id = Some("ord_1".to_string());
        world
            .inventory
            .instances
            .insert(escrowed.id.clone(), escrowed);
        let mut collateral = make_instance("inst_offer_collateral", actor, &unique_sku);
        collateral.collateral_id = Some("loan_1".to_string());
        world
            .inventory
            .instances
            .insert(collateral.id.clone(), collateral);
        let mut locked = make_instance("inst_offer_locked", actor, &unique_sku);
        locked.unlock_at_ms = Some(now + 60_000);
        locked.lock_kind = Some(LockKind::Purchase);
        locked.lock_scope = LockScope::NonMarket;
        world.inventory.instances.insert(locked.id.clone(), locked);
        world.inventory.instances.insert(
            "inst_offer_unknown".to_string(),
            make_instance("inst_offer_unknown", actor, "unknown_sku"),
        );

        world.inventory.stacks.insert(
            "stk_offer_a1".to_string(),
            make_stack("stk_offer_a1", actor, &stack_skus[0], 3),
        );
        world.inventory.stacks.insert(
            "stk_offer_a2".to_string(),
            make_stack("stk_offer_a2", actor, &stack_skus[0], 2),
        );
        let mut market_locked = make_stack("stk_offer_b", actor, &stack_skus[1], 6);
        market_locked.unlock_at_ms = Some(now + 60_000);
        market_locked.lock_kind = Some(LockKind::Purchase);
        market_locked.lock_scope = LockScope::Market;
        world
            .inventory
            .stacks
            .insert(market_locked.id.clone(), market_locked);
        let mut non_market_locked = make_stack("stk_offer_locked", actor, &stack_skus[2], 4);
        non_market_locked.unlock_at_ms = Some(now + 60_000);
        non_market_locked.lock_kind = Some(LockKind::Purchase);
        non_market_locked.lock_scope = LockScope::NonMarket;
        world
            .inventory
            .stacks
            .insert(non_market_locked.id.clone(), non_market_locked);
        let mut collateral_stack = make_stack("stk_offer_collateral", actor, &stack_skus[3], 5);
        collateral_stack.collateral_id = Some("loan_2".to_string());
        world
            .inventory
            .stacks
            .insert(collateral_stack.id.clone(), collateral_stack);
        world.inventory.stacks.insert(
            "stk_offer_zero".to_string(),
            make_stack("stk_offer_zero", actor, &stack_skus[1], 0),
        );
        world.inventory.stacks.insert(
            "stk_offer_unknown".to_string(),
            make_stack("stk_offer_unknown", actor, "unknown_sku", 9),
        );

        world.inventory.owner_index = None;
        world.inventory.ensure_owner_index();
        let indexed = partner_stack_offer_values(&world, &partner);
        assert_eq!(indexed, expected_stack_values(&world, &partner));
        let expected_skus = vec![stack_skus[0].clone(), stack_skus[1].clone()];
        let mut indexed_skus: Vec<String> = indexed.into_iter().map(|(sku, _)| sku).collect();
        indexed_skus.sort();
        assert_eq!(indexed_skus, expected_skus);

        world.inventory.clear_owner_index_for_test();
        assert_eq!(
            partner_stack_offer_values(&world, &partner),
            expected_stack_values(&world, &partner)
        );
    }

    #[test]
    fn partner_stack_offer_values_match_item_cap_truncation() {
        let mut world = test_world();
        let actor = "actor_offer_cap";
        let partner = test_partner(actor, PartnerModel::TradeDesk);
        let unique_sku = world
            .catalog
            .skus
            .iter()
            .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .expect("tradable unique SKU");
        let stack_skus: Vec<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .take(3)
            .collect();
        assert_eq!(stack_skus.len(), 3, "needs representative stack SKUs");

        for index in 0..PARTNER_INVENTORY_MAX_ITEMS - 1 {
            let id = format!("inst_cap_{index:04}");
            world
                .inventory
                .instances
                .insert(id.clone(), make_instance(&id, actor, &unique_sku));
        }
        for (index, sku) in stack_skus.iter().enumerate() {
            let id = format!("stk_cap_{index}");
            world
                .inventory
                .stacks
                .insert(id.clone(), make_stack(&id, actor, sku, 1));
        }
        world.inventory.owner_index = None;
        world.inventory.ensure_owner_index();

        let values = partner_stack_offer_values(&world, &partner);
        assert_eq!(values, expected_stack_values(&world, &partner));
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].0, stack_skus[0]);
        world.inventory.clear_owner_index_for_test();
        assert_eq!(
            partner_stack_offer_values(&world, &partner),
            expected_stack_values(&world, &partner)
        );

        let extra_id = format!("inst_cap_{:04}", PARTNER_INVENTORY_MAX_ITEMS - 1);
        world.inventory.instances.insert(
            extra_id.clone(),
            make_instance(&extra_id, actor, &unique_sku),
        );
        world.inventory.owner_index = None;
        world.inventory.ensure_owner_index();
        assert!(partner_stack_offer_values(&world, &partner).is_empty());
        assert!(expected_stack_values(&world, &partner).is_empty());
    }

    fn expected_offer_partners(world: &World, viewer: Option<&str>) -> Vec<(String, PartnerModel)> {
        list_partners(world, viewer)
            .into_iter()
            .filter(|info| {
                !info.partner.is_profile()
                    && info.partner.unlocked
                    && info.partner.id != TRADE_DESK_PARTNER_ID
                    && info.inventory_positions > 0
            })
            .map(|info| (info.partner.id, info.partner.model))
            .collect()
    }

    fn actual_offer_partners(world: &World, viewer: Option<&str>) -> Vec<(String, PartnerModel)> {
        list_partners_for_offers(world, viewer)
            .into_iter()
            .map(|partner| (partner.id, partner.model))
            .collect()
    }

    fn unlock_test_contact(world: &mut World, profile_id: &str, contact: ContactId) {
        let state = world
            .profile_mut(profile_id)
            .expect("profile")
            .contacts
            .get_mut(&contact)
            .expect("contact");
        state.unlocked = true;
        state.level = state.level.max(1);
    }

    fn clear_owned_inventory(world: &mut World, actor_id: &str) {
        world
            .inventory
            .instances
            .retain(|_, instance| instance.owner_id != actor_id);
        world
            .inventory
            .stacks
            .retain(|_, stack| stack.owner_id != actor_id);
    }

    fn add_invalid_only_inventory(world: &mut World, actor_id: &str, skus: &[String]) {
        let untradable_sku = skus[0].as_str();
        let tradable_sku = skus[1].as_str();
        let now = world.world_time_ms;
        let escrow_id = format!("inst_invalid_escrow_{actor_id}");
        let mut escrowed = make_instance(&escrow_id, actor_id, tradable_sku);
        escrowed.escrow_order_id = Some("ord_invalid".to_string());
        world
            .inventory
            .instances
            .insert(escrowed.id.clone(), escrowed);
        let lock_id = format!("inst_invalid_lock_{actor_id}");
        let mut locked = make_instance(&lock_id, actor_id, tradable_sku);
        locked.unlock_at_ms = Some(now + 60_000);
        locked.lock_kind = Some(LockKind::Purchase);
        locked.lock_scope = LockScope::NonMarket;
        world.inventory.instances.insert(locked.id.clone(), locked);
        let sku_instance_id = format!("inst_invalid_sku_{actor_id}");
        world.inventory.instances.insert(
            sku_instance_id.clone(),
            make_instance(&sku_instance_id, actor_id, untradable_sku),
        );
        let lock_stack_id = format!("stk_invalid_lock_{actor_id}");
        let mut locked_stack = make_stack(&lock_stack_id, actor_id, tradable_sku, 4);
        locked_stack.unlock_at_ms = Some(now + 60_000);
        locked_stack.lock_kind = Some(LockKind::Purchase);
        locked_stack.lock_scope = LockScope::NonMarket;
        world
            .inventory
            .stacks
            .insert(locked_stack.id.clone(), locked_stack);
        let collateral_stack_id = format!("stk_invalid_collateral_{actor_id}");
        let mut collateral_stack = make_stack(&collateral_stack_id, actor_id, tradable_sku, 5);
        collateral_stack.collateral_id = Some("loan_invalid".to_string());
        world
            .inventory
            .stacks
            .insert(collateral_stack.id.clone(), collateral_stack);
        let sku_stack_id = format!("stk_invalid_sku_{actor_id}");
        world.inventory.stacks.insert(
            sku_stack_id.clone(),
            make_stack(&sku_stack_id, actor_id, untradable_sku, 6),
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn list_partners_for_offers_matches_filtered_partner_listing_with_page_limit() {
        let (catalog, mut content) = crate::test_support::load_curated_catalog_and_content();
        content.config.simulation.population.enabled = true;
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let viewer = world
            .create_profile("Offer Viewer", Difficulty::Standard, None, T0)
            .expect("viewer")
            .id;
        let valid_profile = world
            .create_profile("Offer Profile Valid", Difficulty::Standard, None, T0)
            .expect("valid profile")
            .id;
        let invalid_profile = world
            .create_profile("Offer Profile Invalid", Difficulty::Standard, None, T0)
            .expect("invalid profile")
            .id;
        let empty_profile = world
            .create_profile("Offer Profile Empty", Difficulty::Standard, None, T0)
            .expect("empty profile")
            .id;
        let tradable_stack_sku = world
            .catalog
            .skus
            .iter()
            .find(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .expect("tradable stack SKU");
        let tradable_unique_sku = world
            .catalog
            .skus
            .iter()
            .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .expect("tradable unique SKU");
        let untradable_sku = world
            .catalog
            .skus
            .iter()
            .find(|(sku, _)| !world.is_sku_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .expect("untradable SKU");
        let invalid_skus = vec![untradable_sku.clone(), tradable_unique_sku.clone()];

        let contact_valid = ContactId::ALL[0];
        let contact_invalid = ContactId::ALL[1];
        unlock_test_contact(&mut world, &viewer, contact_valid);
        unlock_test_contact(&mut world, &viewer, contact_invalid);
        let contact_valid_actor = contact_actor(contact_valid);
        let contact_invalid_actor = contact_actor(contact_invalid);
        clear_owned_inventory(&mut world, &contact_valid_actor);
        clear_owned_inventory(&mut world, &contact_invalid_actor);
        world.inventory.stacks.insert(
            "stk_contact_valid".to_string(),
            make_stack(
                "stk_contact_valid",
                &contact_valid_actor,
                &tradable_stack_sku,
                7,
            ),
        );
        add_invalid_only_inventory(&mut world, &contact_invalid_actor, &invalid_skus);

        let desk_actor = crate::venues::trade_desk_actor();
        world.inventory.stacks.insert(
            "stk_desk_offer".to_string(),
            make_stack("stk_desk_offer", desk_actor, &tradable_stack_sku, 3),
        );

        clear_owned_inventory(&mut world, &valid_profile);
        world.inventory.instances.insert(
            "inst_profile_valid".to_string(),
            make_instance("inst_profile_valid", &valid_profile, &tradable_unique_sku),
        );
        clear_owned_inventory(&mut world, &invalid_profile);
        add_invalid_only_inventory(&mut world, &invalid_profile, &invalid_skus);
        clear_owned_inventory(&mut world, &empty_profile);

        let all_candidates = partner_candidates(&world, Some(&viewer));
        let is_generated_bot = |id: &str| {
            id != TRADE_DESK_PARTNER_ID
                && !id.starts_with(crate::venues::CONTACT_PREFIX)
                && !id.starts_with(PROFILE_PREFIX)
                && !crate::venues::LEGACY_VENUE_BOT_ACTORS.contains(&id)
        };
        let generated_candidates: Vec<String> = all_candidates
            .iter()
            .map(|(id, _)| id.clone())
            .filter(|id| is_generated_bot(id))
            .collect();
        assert!(
            generated_candidates.len() >= 4,
            "needs generated bot candidates in the default page"
        );
        let generated_instance = generated_candidates[0].clone();
        clear_owned_inventory(&mut world, &generated_instance);
        world.inventory.instances.insert(
            "inst_generated_valid".to_string(),
            make_instance(
                "inst_generated_valid",
                &generated_instance,
                &tradable_unique_sku,
            ),
        );
        let generated_stack = generated_candidates[1].clone();
        clear_owned_inventory(&mut world, &generated_stack);
        world.inventory.stacks.insert(
            "stk_generated_valid".to_string(),
            make_stack(
                "stk_generated_valid",
                &generated_stack,
                &tradable_stack_sku,
                2,
            ),
        );
        let generated_invalid = generated_candidates[2].clone();
        clear_owned_inventory(&mut world, &generated_invalid);
        add_invalid_only_inventory(&mut world, &generated_invalid, &invalid_skus);
        let generated_empty = generated_candidates[3].clone();
        clear_owned_inventory(&mut world, &generated_empty);

        let beyond_page = all_candidates
            .iter()
            .skip(PARTNER_PAGE_DEFAULT_LIMIT)
            .map(|(id, _)| id.clone())
            .find(|id| is_generated_bot(id))
            .expect("generated candidate beyond default page");
        clear_owned_inventory(&mut world, &beyond_page);
        world.inventory.stacks.insert(
            "stk_beyond_page".to_string(),
            make_stack("stk_beyond_page", &beyond_page, &tradable_stack_sku, 8),
        );

        world.inventory.owner_index = None;
        world.inventory.ensure_owner_index();
        let mut expected = expected_offer_partners(&world, Some(&viewer));
        let actual = actual_offer_partners(&world, Some(&viewer));
        assert_eq!(actual, expected);
        assert_eq!(
            actual_offer_partners(&world, None),
            expected_offer_partners(&world, None)
        );
        let raw_partners = list_partners(&world, Some(&viewer));
        assert!(
            raw_partners.iter().any(
                |info| info.partner.id == TRADE_DESK_PARTNER_ID && info.inventory_positions > 0
            ),
            "trade desk must remain filtered by the offers selection"
        );
        effective_offers_subset_checks(
            &actual,
            &contact_valid_actor,
            &contact_invalid_actor,
            &generated_instance,
            &generated_stack,
            &generated_invalid,
            &generated_empty,
            &beyond_page,
        );

        world.inventory.clear_owner_index_for_test();
        expected = expected_offer_partners(&world, Some(&viewer));
        assert_eq!(actual_offer_partners(&world, Some(&viewer)), expected);
    }

    #[allow(clippy::too_many_arguments)]
    fn effective_offers_subset_checks(
        actual: &[(String, PartnerModel)],
        contact_valid: &str,
        contact_invalid: &str,
        generated_instance: &str,
        generated_stack: &str,
        generated_invalid: &str,
        generated_empty: &str,
        beyond_page: &str,
    ) {
        let ids: Vec<&str> = actual.iter().map(|(id, _)| id.as_str()).collect();
        assert!(ids.contains(&contact_valid));
        assert!(!ids.contains(&contact_invalid));
        assert!(ids.contains(&generated_instance));
        assert!(ids.contains(&generated_stack));
        assert!(!ids.contains(&generated_invalid));
        assert!(!ids.contains(&generated_empty));
        assert!(!ids.contains(&beyond_page));
        assert!(!ids.contains(&TRADE_DESK_PARTNER_ID));
    }
}
