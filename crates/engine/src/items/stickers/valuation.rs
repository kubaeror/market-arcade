//! Sticker display previews and deterministic collector uplift valuation.

use crate::inventory::{AppliedSticker, ItemInstance};
use crate::valuation::mul_div_sat;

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

/// Inputs for the pure sticker collector uplift calculation.
///
/// `sticker_sum_cents` is the sum of per-sticker reference values; the combo
/// bonus applies when all `sticker_count` stickers share one SKU and fill at
/// least the configured slot count. The result is capped by
/// `uplift_cap_bps` of `base_reference_cents`.
pub(super) struct UpliftInput {
    pub sticker_sum_cents: i64,
    pub sticker_count: usize,
    pub all_same: bool,
    pub max_slots: u8,
    pub apply_rate_bps: u64,
    pub combo_bonus_bps: u64,
    pub uplift_cap_bps: u64,
    pub base_reference_cents: i64,
}

/// Pure collector uplift calculation for a sticker set.
#[must_use]
pub(super) fn sticker_uplift_from_values(input: &UpliftInput) -> i64 {
    let apply_rate = i64::try_from(input.apply_rate_bps)
        .unwrap_or(3_000)
        .clamp(0, 9_999);
    let mut uplift = mul_div_sat(input.sticker_sum_cents, apply_rate, 10_000);
    let slots = input.max_slots;
    if input.all_same && input.sticker_count >= usize::from(slots.max(1)) && input.sticker_count > 0
    {
        let combo = i64::try_from(input.combo_bonus_bps)
            .unwrap_or(1_000)
            .clamp(0, 5_000);
        uplift = uplift.saturating_add(mul_div_sat(input.sticker_sum_cents, combo, 10_000));
    }
    let cap_bps = i64::try_from(input.uplift_cap_bps)
        .unwrap_or(5_000)
        .clamp(0, 9_999);
    let cap_cents = mul_div_sat(input.base_reference_cents.max(1), cap_bps, 10_000).max(1);
    uplift.clamp(0, cap_cents)
}

/// Deterministic collector uplift in cents for the stickers currently on an
/// instance: `Σ(sticker reference × apply_rate) + combo bonus`, capped by
/// `uplift_cap_bps` of the base skin reference (no free loops).
#[must_use]
pub fn sticker_uplift_cents(
    world: &crate::world::World,
    instance: &ItemInstance,
    base_reference_cents: i64,
) -> i64 {
    if instance.stickers.is_empty() {
        return 0;
    }
    let cfg = &world.rules.crafting.stickers;
    let mut sticker_sum = 0i64;
    for sticker in &instance.stickers {
        sticker_sum = sticker_sum.saturating_add(world.sku_fvm_cents(&sticker.sticker_sku).max(1));
    }
    let first = instance.stickers.first().map(|s| s.sticker_sku.as_str());
    let all_same = first.is_some()
        && instance
            .stickers
            .iter()
            .all(|sticker| Some(sticker.sticker_sku.as_str()) == first);
    sticker_uplift_from_values(&UpliftInput {
        sticker_sum_cents: sticker_sum,
        sticker_count: instance.stickers.len(),
        all_same,
        max_slots: cfg.max_slots,
        apply_rate_bps: cfg.apply_rate_bps,
        combo_bonus_bps: cfg.combo_bonus_bps,
        uplift_cap_bps: cfg.uplift_cap_bps,
        base_reference_cents,
    })
}

#[cfg(test)]
mod tests {
    use super::{UpliftInput, sticker_uplift_from_values};

    fn input(
        sticker_sum_cents: i64,
        sticker_count: usize,
        all_same: bool,
        base_reference_cents: i64,
    ) -> UpliftInput {
        UpliftInput {
            sticker_sum_cents,
            sticker_count,
            all_same,
            max_slots: 4,
            apply_rate_bps: 3_000,
            combo_bonus_bps: 1_000,
            uplift_cap_bps: 5_000,
            base_reference_cents,
        }
    }

    #[test]
    fn uplift_applies_rate_combo_cap_and_template_fallbacks() {
        // Single sticker: 12_000 * 3_000 / 10_000 = 3_600, below the 50% cap.
        assert_eq!(
            sticker_uplift_from_values(&input(12_000, 1, true, 1_000_000)),
            3_600
        );
        // Four identical stickers add the 10% combo bonus: 48_000 * 40%.
        assert_eq!(
            sticker_uplift_from_values(&input(48_000, 4, true, 1_000_000)),
            19_200
        );
        // Mixed stickers skip the combo bonus even when all slots are filled.
        assert_eq!(
            sticker_uplift_from_values(&input(48_000, 4, false, 1_000_000)),
            14_400
        );
        // Cap clamps at 5_000 bps of the base reference (10_000 cents).
        assert_eq!(
            sticker_uplift_from_values(&input(48_000, 4, true, 20_000)),
            10_000
        );
        // Out-of-range configured inputs use the documented fallbacks/clamps.
        let mut high_rate = input(12_000, 1, true, 1_000_000);
        high_rate.apply_rate_bps = 12_345;
        assert_eq!(sticker_uplift_from_values(&high_rate), 11_999);
        let mut high_cap = input(12_000, 1, true, 1_000_000);
        high_cap.uplift_cap_bps = 12_345;
        assert_eq!(sticker_uplift_from_values(&high_cap), 3_600);
        // Zero base reference is floored to 1, cap floor is 1 cent.
        assert_eq!(sticker_uplift_from_values(&input(12_000, 1, true, 0)), 1);
    }
}
