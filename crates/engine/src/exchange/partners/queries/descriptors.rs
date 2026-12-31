use domain::enums::{ContactId, TradePlatform, Wallet};

use super::super::super::state::PartnerRef;
use super::super::resolve::{partner_name, resolve_partner};
use super::super::types::{PARTNER_PAGE_DEFAULT_LIMIT, PartnerInfo};
use super::inventory::partner_inventory;
use super::views::list_partners_page;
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
pub(super) fn partner_candidates(
    world: &crate::world::World,
    viewer: Option<&str>,
) -> Vec<(String, String)> {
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
