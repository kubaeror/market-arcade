//! Deterministic partner valuation models and line value calculation.

use super::super::state::PartnerModel;
use super::types::{PARTNER_RECEIVE_CAP_BPS, PartnerItemSide};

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
        let legal_stickers_count = crate::items::stickers::legal_stickers(world, instance).len();
        let sticker_bonus = i64::try_from(legal_stickers_count)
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
        // A-1 permanent guard: promo-purchased instances can never fetch more
        // than their purchase cost-basis cap, regardless of promo/overhang
        // expiry.
        if let Some(id) = instance_id
            && let Some(instance) = world.inventory.instances.get(id)
            && instance.promo_purchase
        {
            unit_value = unit_value.min(world.promo_purchase_guard_cap(instance.cost_basis_cents));
        }
    }
    unit_value.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX))
}

/// Partner valuation of one line with an owner-aware permanent A-1 guard for
/// promo-purchased stack units on the partner-receives side.
#[must_use]
pub fn partner_line_value_cents_for_owner(
    world: &crate::world::World,
    model: PartnerModel,
    owner_id: &str,
    sku: &str,
    instance_id: Option<&str>,
    qty: u64,
    side: PartnerItemSide,
) -> i64 {
    let value = partner_line_value_cents(world, model, sku, instance_id, qty, side);
    if side == PartnerItemSide::PartnerReceives
        && model != PartnerModel::Profile
        && instance_id.is_none()
        && qty > 0
    {
        let unit_value = partner_line_value_cents(world, model, sku, None, 1, side);
        if let Some(line) = world.promo_purchase_stack_guard_line(owner_id, sku, qty, unit_value)
            && line.any_promo
        {
            return line.total_cents;
        }
    }
    value
}
