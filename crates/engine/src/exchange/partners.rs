//! Exchange partner abstraction: Trade Desk, contacts, bot partners and
//! local profiles, with deterministic valuation models and finite books.

use domain::enums::{ContactId, Wallet};
use serde::{Deserialize, Serialize};

use super::state::{PartnerModel, PartnerRef};
use crate::error::WorldError;
use crate::venues::{
    BOT_PREFIX, CONTACT_PREFIX, PROFILE_PREFIX, TRADE_DESK_PARTNER_ID, bot_actor, contact_actor,
    trade_desk_actor,
};

/// Global cap (bps of FVM) for what any non-profile partner pays when
/// receiving an item from the profile. Kept strictly below the Trade Desk
/// give-side multiplier (9,000 bps) so buying from the desk and selling to
/// another partner can never be a guaranteed riskless profit.
pub const PARTNER_RECEIVE_CAP_BPS: i64 = 8_500;

/// Direction of an item relative to the partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartnerItemSide {
    /// Profile gives the item to the partner (partner receives).
    PartnerReceives,
    /// Partner gives the item to the profile (partner gives).
    PartnerGives,
}

/// One item available in a partner book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerInventoryItem {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units available.
    pub qty: u64,
    /// Float in micro-units for unique instances.
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Wear code for unique instances.
    #[serde(default)]
    pub wear: Option<String>,
    /// Edition for unique instances.
    #[serde(default)]
    pub edition: Option<String>,
    /// Pattern tier/label for unique instances.
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Number of applied stickers.
    #[serde(default)]
    pub sticker_count: usize,
    /// Fair value per unit (instance FVM for unique, SKU FVM for stacks).
    pub fvm_cents: i64,
    /// What the partner values this item at when giving it to the profile.
    pub partner_value_cents: i64,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Base item name.
    #[serde(default)]
    pub base_name: String,
    /// Catalog image filename.
    #[serde(default)]
    pub image: String,
    /// Category id.
    #[serde(default)]
    pub category: String,
    /// Category display name.
    #[serde(default)]
    pub category_name: String,
    /// Rarity id.
    #[serde(default)]
    pub rarity: String,
    /// Rarity display name.
    #[serde(default)]
    pub rarity_name: String,
    /// Rarity display color.
    #[serde(default)]
    pub rarity_color: String,
    /// Collection id when applicable.
    #[serde(default)]
    pub collection: Option<String>,
    /// Collection display name when applicable.
    #[serde(default)]
    pub collection_name: Option<String>,
    /// Wear display name for unique instances.
    #[serde(default)]
    pub wear_name: Option<String>,
    /// Applied sticker previews (instances only).
    #[serde(default)]
    pub stickers: Vec<crate::items::stickers::StickerPreview>,
    /// Simulated Steam reference price per unit in cents.
    #[serde(default)]
    pub reference_price_cents: i64,
    /// Discount versus reference in bps (positive = below reference).
    #[serde(default)]
    pub discount_vs_reference_bps: i64,
    /// Trade lock unlock timestamp when locked (partner stock is unlocked).
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
}

/// Partner descriptor returned by the partners endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerInfo {
    /// Partner descriptor.
    #[serde(flatten)]
    pub partner: PartnerRef,
    /// Display name.
    pub name: String,
    /// Required margin bps.
    pub margin_bps: i64,
    /// Maximum counteroffer shortfall bps.
    pub counter_max_shortfall_bps: i64,
    /// Partner available Vault Balance.
    pub vault_balance_cents: i64,
    /// Number of available inventory positions.
    pub inventory_positions: usize,
}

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
        // Named simulation bot firms share the same actor ids/accounts as
        // Exchange partner hooks (R12).
        let firm = world
            .bots
            .bots
            .values()
            .find(|firm| firm.actor_id == trimmed)
            .ok_or_else(|| WorldError::PartnerNotFound(partner_id.to_string()))?;
        let model = match firm.archetype.as_str() {
            "collector_fund" => PartnerModel::Collector,
            "flipper" => PartnerModel::Flipper,
            "whale" => PartnerModel::Whale,
            "sniper" => PartnerModel::Sniper,
            "market_maker" => PartnerModel::TradeDesk,
            _ => PartnerModel::Generic,
        };
        if viewer.is_some_and(|viewer| viewer == trimmed) {
            return Err(WorldError::InvalidOffer(
                "cannot trade with your own actor".to_string(),
            ));
        }
        return Ok(PartnerRef {
            id: trimmed.to_string(),
            actor_id: trimmed.to_string(),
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
        && let Some(firm) = world
            .bots
            .bots
            .values()
            .find(|firm| firm.actor_id == partner.actor_id)
    {
        return firm.name.clone();
    }
    match partner.id.as_str() {
        "bot_collector" => "Collector Fund Bot".to_string(),
        "bot_flipper" => "Flipper Bot".to_string(),
        "bot_whale" => "Whale Bot".to_string(),
        "bot_sniper" => "Sniper Bot".to_string(),
        other => other.to_string(),
    }
}

fn attribute_bonus_bps(
    world: &crate::world::World,
    sku: &str,
    instance_id: Option<&str>,
    model: PartnerModel,
) -> i64 {
    if !matches!(model, PartnerModel::Collector) {
        return 0;
    }
    let mut bonus = 0i64;
    let rarity_tier = world
        .catalog
        .sku(sku)
        .and_then(|meta| world.catalog.rarity_tier(&meta.rarity))
        .unwrap_or(0);
    if rarity_tier >= 5 {
        bonus += 500;
    }
    if rarity_tier >= 6 {
        bonus += 500;
    }
    if let Some(id) = instance_id
        && let Some(instance) = world.inventory.instances.get(id)
    {
        if instance.pattern_tier.is_some() {
            bonus += 600;
        }
        let sticker_bonus = i64::try_from(instance.stickers.len())
            .unwrap_or(0)
            .saturating_mul(250)
            .min(1_000);
        bonus += sticker_bonus;
        if instance.provenance.certificate.is_some() {
            bonus += 400;
        }
        if instance
            .provenance
            .entries
            .iter()
            .any(|entry| entry.kind == "crafted")
        {
            bonus += 800;
        }
    }
    bonus.min(3_500)
}

/// Multiplier (bps of FVM) a model applies to an item on one side.
#[must_use]
#[allow(clippy::match_same_arms)]
pub fn model_multiplier_bps(
    world: &crate::world::World,
    model: PartnerModel,
    sku: &str,
    instance_id: Option<&str>,
    side: PartnerItemSide,
) -> i64 {
    let bonus = attribute_bonus_bps(world, sku, instance_id, model);
    match (model, side) {
        (PartnerModel::TradeDesk, PartnerItemSide::PartnerReceives) => 8_300,
        (PartnerModel::TradeDesk, PartnerItemSide::PartnerGives) => 9_000,
        (PartnerModel::Collector, PartnerItemSide::PartnerReceives) => 10_000 + bonus,
        (PartnerModel::Collector, PartnerItemSide::PartnerGives) => 11_000 + bonus,
        (PartnerModel::Flipper, PartnerItemSide::PartnerReceives) => 8_500,
        (PartnerModel::Sniper, PartnerItemSide::PartnerReceives) => 8_000,
        (PartnerModel::Flipper | PartnerModel::Sniper, PartnerItemSide::PartnerGives) => 10_000,
        (PartnerModel::Whale, PartnerItemSide::PartnerReceives) => 9_500,
        (PartnerModel::FairValue, PartnerItemSide::PartnerReceives) => 9_700,
        (PartnerModel::FairValue, PartnerItemSide::PartnerGives) => 10_200,
        (PartnerModel::Generic, PartnerItemSide::PartnerReceives) => 9_400,
        (PartnerModel::Whale | PartnerModel::Generic, PartnerItemSide::PartnerGives) => 10_300,
        (PartnerModel::Profile, _) => 10_000,
    }
}

/// Partner valuation of one line total in cents (rounded half-up).
#[must_use]
pub fn partner_line_value_cents(
    world: &crate::world::World,
    model: PartnerModel,
    sku: &str,
    instance_id: Option<&str>,
    qty: u64,
    side: PartnerItemSide,
) -> i64 {
    let unit_fvm = world.venue_unit_fvm_cents(sku, instance_id).max(1);
    let multiplier = model_multiplier_bps(world, model, sku, instance_id, side);
    let mut unit_value = crate::valuation::mul_div_sat(unit_fvm, multiplier, 10_000).max(1);
    if side == PartnerItemSide::PartnerReceives && model != PartnerModel::Profile {
        let cap = crate::valuation::mul_div_sat(unit_fvm, PARTNER_RECEIVE_CAP_BPS, 10_000).max(1);
        unit_value = unit_value.min(cap).max(1);
        unit_value = world.promo_aware_max_buy_price(sku, unit_value);
    }
    unit_value.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX))
}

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
        let meta =
            super::trade::trade_item_base(world, partner, None, &instance.sku, Some(&instance.id));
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
                .map(|m| m.rarity_color.clone())
                .unwrap_or_else(|| "#8b8b8b".to_string()),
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
        let meta = super::trade::trade_item_base(world, partner, None, &sku, None);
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
                .map(|m| m.rarity_color.clone())
                .unwrap_or_else(|| "#8b8b8b".to_string()),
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
