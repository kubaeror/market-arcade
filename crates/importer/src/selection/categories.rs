//! Catalog category metadata and curated selection lookup.

use super::{
    SELECTED_AGENTS, SELECTED_CASES, SELECTED_CHARMS, SELECTED_COLLECTIBLES, SELECTED_GRAFFITI,
    SELECTED_KEYS, SELECTED_MUSIC_KITS, SELECTED_PATCHES, SELECTED_PINS, SELECTED_PINS_CAPSULES,
    SELECTED_SKIN_IDS, SELECTED_SKINS, SELECTED_SOUVENIR_PACKAGES, SELECTED_STICKER_CAPSULES,
    SELECTED_STICKERS,
};

/// Catalog category metadata for the curated set (CS.MONEY-style rail order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategorySpec {
    /// Stable category id.
    pub id: &'static str,
    /// English display name.
    pub name: &'static str,
    /// URL-safe slug.
    pub slug: &'static str,
    /// Display order starting at 1.
    pub order: u32,
}

/// Category definitions in display order.
pub const CATEGORIES: [CategorySpec; 16] = [
    CategorySpec {
        id: "knives",
        name: "Knives",
        slug: "knives",
        order: 1,
    },
    CategorySpec {
        id: "gloves",
        name: "Gloves",
        slug: "gloves",
        order: 2,
    },
    CategorySpec {
        id: "rifles",
        name: "Rifles",
        slug: "rifles",
        order: 3,
    },
    CategorySpec {
        id: "pistols",
        name: "Pistols",
        slug: "pistols",
        order: 4,
    },
    CategorySpec {
        id: "smgs",
        name: "SMGs",
        slug: "smgs",
        order: 5,
    },
    CategorySpec {
        id: "heavy",
        name: "Heavy",
        slug: "heavy",
        order: 6,
    },
    CategorySpec {
        id: "stickers",
        name: "Stickers",
        slug: "stickers",
        order: 7,
    },
    CategorySpec {
        id: "cases_capsules",
        name: "Cases & Capsules",
        slug: "cases-capsules",
        order: 8,
    },
    CategorySpec {
        id: "keys",
        name: "Keys",
        slug: "keys",
        order: 9,
    },
    CategorySpec {
        id: "collectibles",
        name: "Collectibles",
        slug: "collectibles",
        order: 10,
    },
    CategorySpec {
        id: "charms",
        name: "Charms",
        slug: "charms",
        order: 11,
    },
    CategorySpec {
        id: "agents",
        name: "Agents",
        slug: "agents",
        order: 12,
    },
    CategorySpec {
        id: "music_kits",
        name: "Music Kits",
        slug: "music-kits",
        order: 13,
    },
    CategorySpec {
        id: "pins",
        name: "Pins",
        slug: "pins",
        order: 14,
    },
    CategorySpec {
        id: "patches",
        name: "Patches",
        slug: "patches",
        order: 15,
    },
    CategorySpec {
        id: "graffiti",
        name: "Graffiti",
        slug: "graffiti",
        order: 16,
    },
];

/// Extra category used only by the full-catalog build (`--full`).
pub const EQUIPMENT_CATEGORY: CategorySpec = CategorySpec {
    id: "equipment",
    name: "Equipment",
    slug: "equipment",
    order: 17,
};

/// Curated source item names grouped by catalog role.
#[derive(Debug, Clone, Copy)]
pub struct Selection {
    /// Weapon/knife/glove skin bases (exact `skins.json` names).
    pub skin_names: &'static [&'static str],
    /// Skin bases selected by source id (required for phased/ambiguous names).
    pub skin_ids: &'static [&'static str],
    /// Weapon cases (exact `crates.json` names).
    pub case_names: &'static [&'static str],
    /// Sticker capsules.
    pub sticker_capsule_names: &'static [&'static str],
    /// Souvenir packages.
    pub souvenir_package_names: &'static [&'static str],
    /// Collectible pins capsules.
    pub pins_capsule_names: &'static [&'static str],
    /// Sticker bases (exact `stickers.json` names).
    pub sticker_names: &'static [&'static str],
    /// Key names (exact `keys.json` names).
    pub key_names: &'static [&'static str],
    /// Collectible names (exact `collectibles.json` names).
    pub collectible_names: &'static [&'static str],
    /// Charm bases (exact `keychains.json` names).
    pub charm_names: &'static [&'static str],
    /// Agent bases (exact `agents.json` names).
    pub agent_names: &'static [&'static str],
    /// Music kit bases (exact `music_kits.json` names).
    pub music_kit_names: &'static [&'static str],
    /// Pin bases from `collectibles.json` (exact names, `type = Pin`).
    pub pin_names: &'static [&'static str],
    /// Patch bases (exact `patches.json` names).
    pub patch_names: &'static [&'static str],
    /// Sealed graffiti bases (exact `graffiti.json` names).
    pub graffiti_names: &'static [&'static str],
}

/// Curated selection used by `import-catalog`.
#[must_use]
pub fn curated_selection() -> Selection {
    Selection {
        skin_names: SELECTED_SKINS,
        skin_ids: SELECTED_SKIN_IDS,
        case_names: SELECTED_CASES,
        sticker_capsule_names: SELECTED_STICKER_CAPSULES,
        souvenir_package_names: SELECTED_SOUVENIR_PACKAGES,
        pins_capsule_names: SELECTED_PINS_CAPSULES,
        sticker_names: SELECTED_STICKERS,
        key_names: SELECTED_KEYS,
        collectible_names: SELECTED_COLLECTIBLES,
        charm_names: SELECTED_CHARMS,
        agent_names: SELECTED_AGENTS,
        music_kit_names: SELECTED_MUSIC_KITS,
        pin_names: SELECTED_PINS,
        patch_names: SELECTED_PATCHES,
        graffiti_names: SELECTED_GRAFFITI,
    }
}
