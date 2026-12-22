//! Partner descriptor queries and available inventory projections.

use domain::enums::{ContactId, Wallet};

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
    for bot in ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"] {
        ids.push(bot.to_string());
    }
    for profile in &world.profiles {
        if !profile.retired && viewer.is_none_or(|viewer| viewer != profile.id) {
            ids.push(format!("{PROFILE_PREFIX}{}", profile.id));
        }
    }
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
            || instance.is_locked(now)
        {
            continue;
        }
        let fvm = world.venue_unit_fvm_cents(&instance.sku, Some(&instance.id));
        let meta = crate::exchange::trade::trade_item_base(
            world,
            partner,
            None,
            &instance.sku,
            Some(&instance.id),
        );
        items.push(PartnerInventoryItem {
            kind: "instance".to_string(),
            instance_id: Some(instance.id.clone()),
            sku: instance.sku.clone(),
            qty: 1,
            float_micro: Some(instance.float_micro),
            wear: instance.wear.clone(),
            edition: instance.edition.clone(),
            pattern_tier: instance.pattern_tier.clone(),
            sticker_count: instance.stickers.len(),
            fvm_cents: fvm,
            partner_value_cents: partner_line_value_cents(
                world,
                partner.model,
                &instance.sku,
                Some(&instance.id),
                1,
                PartnerItemSide::PartnerGives,
            ),
            name: meta.as_ref().map(|m| m.name.clone()).unwrap_or_default(),
            base_name: meta
                .as_ref()
                .map(|m| m.base_name.clone())
                .unwrap_or_default(),
            image: meta.as_ref().map(|m| m.image.clone()).unwrap_or_default(),
            category: meta
                .as_ref()
                .map(|m| m.category.clone())
                .unwrap_or_default(),
            category_name: meta
                .as_ref()
                .map(|m| m.category_name.clone())
                .unwrap_or_default(),
            rarity: meta.as_ref().map(|m| m.rarity.clone()).unwrap_or_default(),
            rarity_name: meta
                .as_ref()
                .map(|m| m.rarity_name.clone())
                .unwrap_or_default(),
            rarity_color: meta
                .as_ref()
                .map_or_else(|| "#8b8b8b".to_string(), |m| m.rarity_color.clone()),
            collection: meta.as_ref().and_then(|m| m.collection.clone()),
            collection_name: meta.as_ref().and_then(|m| m.collection_name.clone()),
            wear_name: meta.as_ref().and_then(|m| m.wear_name.clone()),
            stickers: crate::items::stickers::sticker_previews_for_instance(
                world,
                &instance.stickers,
            ),
            reference_price_cents: meta.as_ref().map_or(0, |m| m.reference_price_cents),
            discount_vs_reference_bps: meta.as_ref().map_or(0, |m| m.discount_vs_reference_bps),
            unlock_at_ms: None,
        });
    }
    let mut stacks = std::collections::BTreeMap::<String, u64>::new();
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == partner.actor_id
            && stack.qty > 0
            && !stack.is_locked(now)
            && !stack.is_collateral()
        {
            *stacks.entry(stack.sku.clone()).or_insert(0) += stack.qty;
        }
    }
    for (sku, qty) in stacks {
        let fvm = world.venue_unit_fvm_cents(&sku, None);
        let meta = crate::exchange::trade::trade_item_base(world, partner, None, &sku, None);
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
            fvm_cents: fvm,
            partner_value_cents: partner_line_value_cents(
                world,
                partner.model,
                &sku,
                None,
                qty,
                PartnerItemSide::PartnerGives,
            ),
            name: meta.as_ref().map(|m| m.name.clone()).unwrap_or_default(),
            base_name: meta
                .as_ref()
                .map(|m| m.base_name.clone())
                .unwrap_or_default(),
            image: meta.as_ref().map(|m| m.image.clone()).unwrap_or_default(),
            category: meta
                .as_ref()
                .map(|m| m.category.clone())
                .unwrap_or_default(),
            category_name: meta
                .as_ref()
                .map(|m| m.category_name.clone())
                .unwrap_or_default(),
            rarity: meta.as_ref().map(|m| m.rarity.clone()).unwrap_or_default(),
            rarity_name: meta
                .as_ref()
                .map(|m| m.rarity_name.clone())
                .unwrap_or_default(),
            rarity_color: meta
                .as_ref()
                .map_or_else(|| "#8b8b8b".to_string(), |m| m.rarity_color.clone()),
            collection: meta.as_ref().and_then(|m| m.collection.clone()),
            collection_name: meta.as_ref().and_then(|m| m.collection_name.clone()),
            wear_name: None,
            stickers: Vec::new(),
            reference_price_cents: meta.as_ref().map_or(0, |m| m.reference_price_cents),
            discount_vs_reference_bps: meta.as_ref().map_or(0, |m| m.discount_vs_reference_bps),
            unlock_at_ms: None,
        });
    }
    items.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.sku.cmp(&b.sku)));
    items
}
