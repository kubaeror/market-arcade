//! Partner descriptor queries and available inventory projections.

use domain::enums::{ContactId, LockKind, LockScope, TradePlatform, Wallet};

use super::super::state::PartnerRef;
use super::resolve::{partner_name, resolve_partner};
use super::types::{PartnerInfo, PartnerInventoryItem, PartnerItemSide};
use super::valuation::partner_line_value_cents;
use crate::venues::{PROFILE_PREFIX, TRADE_DESK_PARTNER_ID, contact_actor};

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

/// Lists all partners visible to a viewer (Trade Desk, contacts, bot partners
/// and other local profiles).
#[must_use]
pub fn list_partners(world: &crate::world::World, viewer: Option<&str>) -> Vec<PartnerInfo> {
    let mut ids = vec![TRADE_DESK_PARTNER_ID.to_string()];
    for contact in ContactId::ALL {
        ids.push(contact_actor(contact));
    }
    for bot in crate::venues::LEGACY_VENUE_BOT_ACTORS {
        ids.push(bot.to_string());
    }
    // Active named firms are first-class partners on their own canonical
    // actor accounts; former/bankrupt firms are archived and not tradable.
    for bot in world.bots.bots.values() {
        if !bot.agent_status().is_active() {
            continue;
        }
        if viewer.is_some_and(|viewer| viewer == bot.actor_id) {
            continue;
        }
        if let Some(actor_id) = world.firm_actor_id(&bot.id) {
            ids.push(actor_id);
        }
    }
    for profile in &world.profiles {
        if !profile.retired && viewer.is_none_or(|viewer| viewer != profile.id) {
            ids.push(format!("{PROFILE_PREFIX}{}", profile.id));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    ids.into_iter()
        .filter_map(|id| resolve_partner(world, &id, viewer).ok())
        .filter(|partner| partner.unlocked || partner.contact.is_some())
        .map(|partner| partner_info(world, partner, viewer))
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
    for instance in world.inventory.instances.values() {
        if instance.owner_id != partner.actor_id
            || instance.is_escrowed()
            || instance.is_locked_for(now, TradePlatform::NonMarket)
        {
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
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == partner.actor_id
            && stack.qty > 0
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
    items
}
