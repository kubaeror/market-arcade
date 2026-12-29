//! Sticker display previews and deterministic collector uplift valuation.

use crate::inventory::{AppliedSticker, ItemInstance};

use super::eligibility::{legal_stickers, sticker_slots_for_instance};
use super::types::StickerPreview;

/// Builds a display preview for one applied sticker from the world catalog.
#[must_use]
pub fn sticker_preview_for(
    world: &crate::world::World,
    slot: u8,
    sticker_sku: &str,
) -> StickerPreview {
    let meta = world.catalog.sku(sticker_sku);
    let base = meta.and_then(|meta| world.catalog.base(&meta.base_id));
    let name = meta
        .map(|meta| meta.display_name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| base.map(|base| base.name.clone()))
        .unwrap_or_else(|| sticker_sku.to_string());
    let image = meta.map(|meta| meta.image.clone()).unwrap_or_default();
    let value_cents = if meta.is_some() {
        world.venue_unit_fvm_cents(sticker_sku, None).max(1)
    } else {
        0
    };
    StickerPreview {
        slot,
        sticker_sku: sticker_sku.to_string(),
        name,
        image,
        value_cents,
    }
}

/// Builds previews for every applied sticker on an instance, ordered by slot.
#[must_use]
pub fn sticker_previews_for_instance(
    world: &crate::world::World,
    stickers: &[AppliedSticker],
) -> Vec<StickerPreview> {
    let mut previews: Vec<StickerPreview> = stickers
        .iter()
        .map(|sticker| sticker_preview_for(world, sticker.slot, &sticker.sticker_sku))
        .collect();
    previews.sort_by_key(|preview| preview.slot);
    previews
}

/// Builds previews for the legal applied stickers of an instance (ignoring
/// legacy illegal entries on ineligible targets or out-of-range/duplicate
/// slots), ordered by slot.
#[must_use]
pub fn sticker_previews_for_legal_instance(
    world: &crate::world::World,
    instance: &ItemInstance,
) -> Vec<StickerPreview> {
    let legal = legal_stickers(world, instance);
    let mut previews: Vec<StickerPreview> = legal
        .iter()
        .map(|sticker| sticker_preview_for(world, sticker.slot, &sticker.sticker_sku))
        .collect();
    previews.sort_by_key(|preview| preview.slot);
    previews
}

/// Slot weights in bps applied to a sticker's reference value by slot index
/// (slot 0 is best). Weighting by stored slot keeps scrapes monotonic: removing
/// a sticker never promotes another sticker's weight. Five identical elite
/// stickers fill every slot (sum 350% before the tier rate), and the final
/// uplift is always capped below sticker cost.
pub const SLOT_WEIGHTS_BPS: [i64; 5] = [10_000, 8_500, 7_000, 5_500, 4_000];
/// Maximum display uplift as a fraction of the stickers' current reference sum
/// (90%, strictly below replacement cost after fees/spread).
pub const DISPLAY_UPLIFT_CAP_BPS: i64 = 9_000;
/// Maximum cash-out/collateral sticker uplift as a fraction of actual sticker
/// cost basis (90%), preventing buy-apply-buyback/credit loops.
pub const CASHOUT_UPLIFT_CAP_BPS: i64 = 9_000;
/// Five identical stickers filling all eligible slots add 10% of the sticker
/// sum before the hard display cap.
pub const FULL_SET_BONUS_BPS: i64 = 1_000;

/// Authored tier rate (bps) for one sticker reference value.
///
/// Elite foil/holo/gold finishes receive 75–90%; ordinary stickers receive
/// 25–50% based on rarity tier. Unknown SKUs get the conservative bottom rate.
#[must_use]
pub fn sticker_tier_rate_bps(world: &crate::world::World, sticker_sku: &str) -> i64 {
    let name = world
        .catalog
        .sku(sticker_sku)
        .and_then(|meta| world.catalog.base(&meta.base_id))
        .map(|base| (base.name.to_ascii_lowercase(), base.rarity.clone()));
    let Some((name, rarity)) = name else {
        return 2_500;
    };
    if name.contains("(holo") || name.contains("(foil") || name.contains("(gold") {
        return 9_000;
    }
    if name.contains("(glitter") || name.contains("(lenticular") || name.contains("(ruby") {
        return 7_500;
    }
    match domain::catalog::rarity_tier(&rarity) {
        Some(tier) if tier >= 5 => 5_000,
        Some(tier) if tier >= 4 => 4_000,
        Some(tier) if tier >= 3 => 3_000,
        _ => 2_500,
    }
}

/// Weighted contribution of one applied sticker for a slot index.
fn sticker_slot_part(value_cents: i64, rate_bps: i64, slot: usize) -> i64 {
    let slot_weight = SLOT_WEIGHTS_BPS
        .get(slot)
        .copied()
        .unwrap_or(SLOT_WEIGHTS_BPS[SLOT_WEIGHTS_BPS.len() - 1]);
    let weighted = crate::valuation::mul_div_sat(value_cents, rate_bps, 10_000);
    crate::valuation::mul_div_sat(weighted, slot_weight, 10_000)
}

/// Deterministic single-slot sticker uplift in cents for a sticker SKU at a
/// given sticker value, reusing the same tier rate, slot weight and display
/// cap as [`sticker_uplift_cents`]. Used by the T42 fundamental anchor without
/// constructing an inventory instance.
#[must_use]
pub fn sticker_single_slot_uplift_cents(
    world: &crate::world::World,
    sticker_sku: &str,
    sticker_value_cents: i64,
) -> i64 {
    if world.catalog.sku(sticker_sku).is_none() {
        return 0;
    }
    let value = sticker_value_cents.max(1);
    let rate = sticker_tier_rate_bps(world, sticker_sku).clamp(2_500, 9_000);
    let raw = sticker_slot_part(value, rate, 0);
    let cap = crate::valuation::mul_div_sat(value, DISPLAY_UPLIFT_CAP_BPS, 10_000);
    raw.clamp(0, cap)
}

/// Deterministic display uplift for one instance's applied stickers.
///
/// Only legal stickers count: eligible weapon skins use slots `0..5`, knives,
/// gloves and agents always value at zero, and out-of-range or duplicate legacy
/// entries are ignored. Formula: `sum(v_i * tier_rate_i * slot_weight_i /
/// 1e8) + full_set_bonus`, where the full-set bonus applies when all five slots
/// hold the same sticker, capped at 90% of the legal sticker reference sum.
/// `v_i` is the sticker's current reference FVM.
#[must_use]
pub fn sticker_uplift_cents(
    world: &crate::world::World,
    instance: &ItemInstance,
    _base_reference_cents: i64,
) -> i64 {
    if instance.stickers.is_empty() {
        return 0;
    }
    let max_slots = usize::from(sticker_slots_for_instance(world, instance));
    if max_slots == 0 {
        return 0;
    }
    let stickers = legal_stickers(world, instance);
    if stickers.is_empty() {
        return 0;
    }
    let mut sticker_sum = 0_i64;
    let mut raw = 0_i64;
    let first_sku = stickers.first().map(|sticker| sticker.sticker_sku.as_str());
    let mut all_same = true;
    for sticker in &stickers {
        let value = world.sku_fvm_cents(&sticker.sticker_sku).max(1);
        sticker_sum = sticker_sum.saturating_add(value);
        if Some(sticker.sticker_sku.as_str()) != first_sku {
            all_same = false;
        }
        let rate = sticker_tier_rate_bps(world, &sticker.sticker_sku).clamp(2_500, 9_000);
        raw = raw.saturating_add(sticker_slot_part(value, rate, usize::from(sticker.slot)));
    }
    if all_same && stickers.len() == max_slots {
        raw = raw.saturating_add(crate::valuation::mul_div_sat(
            sticker_sum,
            FULL_SET_BONUS_BPS,
            10_000,
        ));
    }
    let cap = crate::valuation::mul_div_sat(sticker_sum, DISPLAY_UPLIFT_CAP_BPS, 10_000);
    raw.clamp(0, cap)
}

/// Cash-out / collateral uplift: capped at the sticker cost basis actually
/// paid, so self-applied stickers cannot create riskless buyback or credit
/// loops. Seeded/applied stickers with no recorded cost basis contribute zero.
#[must_use]
pub fn sticker_cashout_uplift_cents(
    world: &crate::world::World,
    instance: &ItemInstance,
    base_reference_cents: i64,
) -> i64 {
    if instance.stickers.is_empty() {
        return 0;
    }
    let legal = legal_stickers(world, instance);
    if legal.is_empty() {
        return 0;
    }
    let display = sticker_uplift_cents(world, instance, base_reference_cents);
    let basis: i64 = legal
        .iter()
        .map(|sticker| sticker.cost_basis_cents.max(0))
        .fold(0_i64, i64::saturating_add);
    let cap = crate::valuation::mul_div_sat(basis, CASHOUT_UPLIFT_CAP_BPS, 10_000);
    display.min(cap)
}

#[cfg(test)]
mod tests {
    use super::{CASHOUT_UPLIFT_CAP_BPS, DISPLAY_UPLIFT_CAP_BPS, SLOT_WEIGHTS_BPS};

    #[test]
    fn slot_and_cashout_caps_stay_strictly_below_sticker_cost() {
        const {
            assert!(
                SLOT_WEIGHTS_BPS[0]
                    + SLOT_WEIGHTS_BPS[1]
                    + SLOT_WEIGHTS_BPS[2]
                    + SLOT_WEIGHTS_BPS[3]
                    + SLOT_WEIGHTS_BPS[4]
                    == 35_000
            );
            assert!(DISPLAY_UPLIFT_CAP_BPS < 10_000);
            assert!(CASHOUT_UPLIFT_CAP_BPS < 10_000);
        }
    }
}
