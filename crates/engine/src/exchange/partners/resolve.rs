//! Partner id resolution and deterministic display names.

use domain::enums::ContactId;

use super::super::state::{PartnerModel, PartnerRef};
use crate::error::WorldError;
use crate::venues::{
    BOT_PREFIX, CONTACT_PREFIX, PROFILE_PREFIX, TRADE_DESK_PARTNER_ID, bot_actor, contact_actor,
    trade_desk_actor,
};

/// Resolves a partner id for a viewer profile.
///
/// # Errors
///
/// Returns [`WorldError::PartnerNotFound`] for unknown ids.
#[allow(clippy::too_many_lines)]
pub fn resolve_partner(
    world: &crate::world::World,
    partner_id: &str,
    viewer: Option<&str>,
) -> Result<PartnerRef, WorldError> {
    let trimmed = partner_id.trim();
    if trimmed == TRADE_DESK_PARTNER_ID {
        return Ok(PartnerRef {
            id: trimmed.to_string(),
            actor_id: trade_desk_actor().to_string(),
            kind: "trade_desk".to_string(),
            model: PartnerModel::TradeDesk,
            contact: None,
            profile_id: None,
            unlocked: true,
        });
    }
    if let Some(raw) = trimmed.strip_prefix(CONTACT_PREFIX) {
        let contact = ContactId::parse(raw)
            .map_err(|_| WorldError::PartnerNotFound(partner_id.to_string()))?;
        let unlocked = viewer.is_none_or(|profile| world.contact_level(profile, contact).1);
        let model = match contact {
            ContactId::SnipeHale => PartnerModel::Sniper,
            ContactId::IrisChen | ContactId::MiraOkafor => PartnerModel::Collector,
            ContactId::ViktorOrlov => PartnerModel::Whale,
            ContactId::MaraVoss => PartnerModel::FairValue,
            _ => PartnerModel::Generic,
        };
        return Ok(PartnerRef {
            id: trimmed.to_string(),
            actor_id: contact_actor(contact),
            kind: "contact".to_string(),
            model,
            contact: Some(contact),
            profile_id: None,
            unlocked,
        });
    }
    if let Some(name) = trimmed.strip_prefix(BOT_PREFIX) {
        let legacy_model = match name {
            "collector" => Some(PartnerModel::Collector),
            "flipper" => Some(PartnerModel::Flipper),
            "whale" => Some(PartnerModel::Whale),
            "sniper" => Some(PartnerModel::Sniper),
            _ => None,
        };
        if let Some(model) = legacy_model {
            return Ok(PartnerRef {
                id: trimmed.to_string(),
                actor_id: bot_actor(name),
                kind: "bot".to_string(),
                model,
                contact: None,
                profile_id: None,
                unlocked: true,
            });
        }
    }
    if let Some(firm_id) = world.firm_id_for_actor_alias(trimmed) {
        let firm = world
            .bots
            .bots
            .get(&firm_id)
            .ok_or_else(|| WorldError::PartnerNotFound(partner_id.to_string()))?;
        if !firm.agent_status().is_active() {
            return Err(WorldError::PartnerNotFound(partner_id.to_string()));
        }
        let actor_id = world
            .firm_actor_id(&firm_id)
            .ok_or_else(|| WorldError::PartnerNotFound(partner_id.to_string()))?;
        let model = match firm.archetype.as_str() {
            "collector_fund" => PartnerModel::Collector,
            "flipper" => PartnerModel::Flipper,
            "whale" => PartnerModel::Whale,
            "sniper" => PartnerModel::Sniper,
            "market_maker" => PartnerModel::TradeDesk,
            _ => PartnerModel::Generic,
        };
        if viewer.is_some_and(|viewer| viewer == actor_id) {
            return Err(WorldError::InvalidOffer(
                "cannot trade with your own actor".to_string(),
            ));
        }
        return Ok(PartnerRef {
            id: actor_id.clone(),
            actor_id,
            kind: "bot".to_string(),
            model,
            contact: None,
            profile_id: None,
            unlocked: true,
        });
    }
    if let Some(id) = trimmed.strip_prefix(PROFILE_PREFIX) {
        let profile = world
            .profile(id)
            .filter(|profile| !profile.retired)
            .ok_or_else(|| WorldError::PartnerNotFound(partner_id.to_string()))?;
        if viewer.is_some_and(|viewer| viewer == id) {
            return Err(WorldError::InvalidOffer(
                "cannot trade with your own profile".to_string(),
            ));
        }
        return Ok(PartnerRef {
            id: trimmed.to_string(),
            actor_id: profile.id.clone(),
            kind: "profile".to_string(),
            model: PartnerModel::Profile,
            contact: None,
            profile_id: Some(profile.id.clone()),
            unlocked: true,
        });
    }
    Err(WorldError::PartnerNotFound(partner_id.to_string()))
}

/// Displays a partner name (used when a profile-side offer is rendered).
#[must_use]
pub fn partner_name(world: &crate::world::World, partner: &PartnerRef) -> String {
    if partner.id == TRADE_DESK_PARTNER_ID {
        return "VAULT730 Trade Desk".to_string();
    }
    if let Some(contact) = partner.contact {
        return world.contacts.get(&contact).map_or_else(
            || partner.id.clone(),
            |definition| format!("{} — {}", definition.name, definition.nickname),
        );
    }
    if let Some(profile_id) = &partner.profile_id {
        return world
            .profile(profile_id)
            .map_or_else(|| profile_id.clone(), |profile| profile.name.clone());
    }
    if partner.kind == "bot"
        && let Some(firm_id) = world.firm_id_for_actor_alias(&partner.actor_id)
        && let Some(firm) = world.firm_profile(&firm_id)
        && !firm.name.trim().is_empty()
    {
        return firm.name;
    }
    match partner.id.as_str() {
        "bot_collector" => "Collector Fund Bot".to_string(),
        "bot_flipper" => "Flipper Bot".to_string(),
        "bot_whale" => "Whale Bot".to_string(),
        "bot_sniper" => "Sniper Bot".to_string(),
        other => other.to_string(),
    }
}
