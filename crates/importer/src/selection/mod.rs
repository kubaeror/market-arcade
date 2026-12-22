//! Curated catalog selection and category definitions.
//!
//! The curated set targets 350–550 real CS2 base items while keeping images
//! and JSON compact. Weapon skin and item names are referenced by their exact
//! ByMykel/CSGO-API English names (or ids for phased/ambiguous skins); the
//! importer fails loudly if a name becomes ambiguous or disappears upstream.
//!
//! Category metadata lives in [`categories`], the source vocabulary mappings
//! in [`mappings`], and the curated pools are grouped in `pools_*` modules.

mod categories;
mod mappings;
mod pools_containers;
mod pools_items;
mod pools_skins;
mod pools_stickers;

pub use categories::{CATEGORIES, CategorySpec, EQUIPMENT_CATEGORY, Selection, curated_selection};
pub use mappings::{container_kind, weapon_category, wear_code, wear_display_name};
pub use pools_containers::{
    SELECTED_CASES, SELECTED_KEYS, SELECTED_PINS_CAPSULES, SELECTED_SOUVENIR_PACKAGES,
    SELECTED_STICKER_CAPSULES,
};
pub use pools_items::{
    SELECTED_AGENTS, SELECTED_CHARMS, SELECTED_COLLECTIBLES, SELECTED_MUSIC_KITS, SELECTED_PINS,
};
pub use pools_skins::{SELECTED_SKIN_IDS, SELECTED_SKINS};
pub use pools_stickers::{SELECTED_GRAFFITI, SELECTED_PATCHES, SELECTED_STICKERS};

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        CATEGORIES, SELECTED_AGENTS, SELECTED_CASES, SELECTED_CHARMS, SELECTED_COLLECTIBLES,
        SELECTED_GRAFFITI, SELECTED_KEYS, SELECTED_MUSIC_KITS, SELECTED_PATCHES, SELECTED_PINS,
        SELECTED_PINS_CAPSULES, SELECTED_SKIN_IDS, SELECTED_SKINS, SELECTED_SOUVENIR_PACKAGES,
        SELECTED_STICKER_CAPSULES, SELECTED_STICKERS, container_kind, curated_selection,
        weapon_category, wear_code, wear_display_name,
    };

    #[test]
    fn curated_selection_has_expected_counts_and_unique_names() {
        let selection = curated_selection();
        assert_eq!(selection.skin_names.len(), 295);
        assert_eq!(selection.skin_ids.len(), 4);
        assert_eq!(selection.case_names.len(), 18);
        assert_eq!(selection.sticker_capsule_names.len(), 6);
        assert_eq!(selection.souvenir_package_names.len(), 2);
        assert_eq!(selection.pins_capsule_names.len(), 3);
        assert_eq!(selection.sticker_names.len(), 82);
        assert_eq!(selection.key_names.len(), 19);
        assert_eq!(selection.collectible_names.len(), 8);
        assert_eq!(selection.charm_names.len(), 20);
        assert_eq!(selection.agent_names.len(), 16);
        assert_eq!(selection.music_kit_names.len(), 20);
        assert_eq!(selection.pin_names.len(), 22);
        assert_eq!(selection.patch_names.len(), 18);
        assert_eq!(selection.graffiti_names.len(), 17);
        let total = SELECTED_SKINS.len()
            + SELECTED_SKIN_IDS.len()
            + SELECTED_STICKERS.len()
            + SELECTED_CASES.len()
            + SELECTED_STICKER_CAPSULES.len()
            + SELECTED_SOUVENIR_PACKAGES.len()
            + SELECTED_PINS_CAPSULES.len()
            + SELECTED_KEYS.len()
            + SELECTED_COLLECTIBLES.len()
            + SELECTED_CHARMS.len()
            + SELECTED_AGENTS.len()
            + SELECTED_MUSIC_KITS.len()
            + SELECTED_PINS.len()
            + SELECTED_PATCHES.len()
            + SELECTED_GRAFFITI.len();
        assert_eq!(total, 550);
        let all: Vec<&str> = SELECTED_SKINS
            .iter()
            .chain(SELECTED_STICKERS)
            .chain(SELECTED_CASES)
            .chain(SELECTED_STICKER_CAPSULES)
            .chain(SELECTED_SOUVENIR_PACKAGES)
            .chain(SELECTED_PINS_CAPSULES)
            .chain(SELECTED_KEYS)
            .chain(SELECTED_COLLECTIBLES)
            .chain(SELECTED_CHARMS)
            .chain(SELECTED_AGENTS)
            .chain(SELECTED_MUSIC_KITS)
            .chain(SELECTED_PINS)
            .chain(SELECTED_PATCHES)
            .chain(SELECTED_GRAFFITI)
            .copied()
            .collect();
        let unique: BTreeSet<&str> = all.iter().copied().collect();
        assert_eq!(unique.len(), all.len(), "curated names must be unique");
    }

    #[test]
    fn categories_and_wear_mappings_are_consistent() {
        let ids: BTreeSet<&str> = CATEGORIES.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), CATEGORIES.len());
        assert_eq!(CATEGORIES.len(), 16);
        for (idx, category) in CATEGORIES.iter().enumerate() {
            assert_eq!(category.order, u32::try_from(idx + 1).unwrap());
        }
        for code in ["fn", "mw", "ft", "ww", "bs"] {
            let name = wear_display_name(code).unwrap();
            assert_eq!(wear_code(name), Some(code));
        }
        assert_eq!(wear_code("Unknown"), None);
        assert_eq!(weapon_category("Rifles"), Some("rifles"));
        assert_eq!(weapon_category("Equipment"), Some("equipment"));
        assert_eq!(container_kind(Some("Case")), Some("case"));
        assert_eq!(container_kind(Some("Pins")), Some("pins_capsule"));
        assert_eq!(
            container_kind(Some("Autograph Capsule")),
            Some("autograph_capsule")
        );
        assert_eq!(container_kind(Some("Music Kit Box")), Some("music_kit_box"));
        assert_eq!(container_kind(None), Some("source_pack"));
    }
}
