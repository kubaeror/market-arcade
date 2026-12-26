//! Shared sticker slot eligibility rules.
//!
//! CS2 weapon skins (pistols, rifles, SMGs, heavy and default weapons) hold up
//! to five stickers; knives, gloves and agents cannot hold any. The rule is
//! keyed on catalog metadata so engine validation, valuation, seeding, bots and
//! API read models all agree.

use std::collections::BTreeSet;

use crate::catalog_index::CatalogIndex;
use crate::inventory::{AppliedSticker, ItemInstance};
use crate::world::World;

/// Maximum sticker slots on an eligible weapon skin.
pub const WEAPON_STICKER_SLOTS: u8 = 5;

/// Sticker slots allowed on `sku`: five for weapon skins, zero for knives,
/// gloves, agents and every non-skin/unknown item.
#[must_use]
pub fn sticker_slots_for_sku(catalog: &CatalogIndex, sku: &str) -> u8 {
    let Some(meta) = catalog.sku(sku) else {
        return 0;
    };
    if meta.stackable {
        return 0;
    }
    let Some(base) = catalog.base(&meta.base_id) else {
        return 0;
    };
    if base.item_type != "skin" || base.stackable {
        return 0;
    }
    let excluded = |category: &str| matches!(category, "knives" | "gloves" | "agents");
    if excluded(&meta.category) || excluded(&base.category) {
        return 0;
    }
    WEAPON_STICKER_SLOTS
}

/// Sticker slots allowed on an inventory instance's SKU.
#[must_use]
pub fn sticker_slots_for_instance(world: &World, instance: &ItemInstance) -> u8 {
    sticker_slots_for_sku(&world.catalog, &instance.sku)
}

/// Legal applied stickers on `instance`, ordered by slot: the target SKU must
/// be sticker-eligible, the slot must be within its allowed range, and duplicate
/// slots keep only the first entry. Legacy illegal entries are ignored here so
/// valuation and read models never count them.
#[must_use]
pub fn legal_stickers<'a>(world: &World, instance: &'a ItemInstance) -> Vec<&'a AppliedSticker> {
    let slots = usize::from(sticker_slots_for_instance(world, instance));
    if slots == 0 {
        return Vec::new();
    }
    let mut sorted: Vec<&AppliedSticker> = instance.stickers.iter().collect();
    sorted.sort_by_key(|sticker| sticker.slot);
    let mut seen = BTreeSet::new();
    sorted
        .into_iter()
        .filter(|sticker| usize::from(sticker.slot) < slots && seen.insert(sticker.slot))
        .collect()
}

/// Number of legal applied stickers in `stickers` for a target with `slots`
/// allowed slots: ignores out-of-range and duplicate slots.
#[must_use]
pub fn sticker_slots_used_for(slots: u8, stickers: &[AppliedSticker]) -> u8 {
    if slots == 0 {
        return 0;
    }
    let used: BTreeSet<u8> = stickers
        .iter()
        .filter(|sticker| sticker.slot < slots)
        .map(|sticker| sticker.slot)
        .collect();
    u8::try_from(used.len()).unwrap_or(slots)
}

/// Number of legal stickers currently applied to `instance` (ignores legacy
/// out-of-range, duplicate or ineligible-target entries).
#[must_use]
pub fn sticker_slots_used(world: &World, instance: &ItemInstance) -> u8 {
    sticker_slots_used_for(
        sticker_slots_for_instance(world, instance),
        &instance.stickers,
    )
}
