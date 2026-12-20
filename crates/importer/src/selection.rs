//! Curated launch selection and catalog category definitions.
//!
//! The curated set targets 120–160 real CS2 base items while keeping images
//! and JSON compact. Every item is referenced by its exact ByMykel/CSGO-API
//! English name; the importer fails loudly if a name becomes ambiguous or
//! disappears upstream.

/// Catalog category metadata for the curated launch set.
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
pub const CATEGORIES: [CategorySpec; 10] = [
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
];

/// Curated source item names grouped by catalog role.
#[derive(Debug, Clone, Copy)]
pub struct Selection {
    /// Weapon/knife/glove skin bases (exact `skins.json` names).
    pub skin_names: &'static [&'static str],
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
}

/// Launch curated selection used by `import-catalog`.
#[must_use]
pub fn curated_selection() -> Selection {
    Selection {
        skin_names: SELECTED_SKINS,
        case_names: SELECTED_CASES,
        sticker_capsule_names: SELECTED_STICKER_CAPSULES,
        souvenir_package_names: SELECTED_SOUVENIR_PACKAGES,
        pins_capsule_names: SELECTED_PINS_CAPSULES,
        sticker_names: SELECTED_STICKERS,
        key_names: SELECTED_KEYS,
        collectible_names: SELECTED_COLLECTIBLES,
    }
}

/// 100 skins: case picks, souvenir package contents, iconic standalones, knives and gloves.
pub const SELECTED_SKINS: &[&str] = &[
    // Fever Case
    "USP-S | PC-GRN",
    "XM1014 | Mockingbird",
    "Desert Eagle | Serpent Strike",
    "Galil AR | Control",
    "AK-47 | Searing Rage",
    "Glock-18 | Shinobu",
    "AWP | Printstream",
    // Revolution Case
    "MP9 | Featherweight",
    "P250 | Re.built",
    "M4A1-S | Emphorosaur-S",
    "MAC-10 | Sakkaku",
    "AWP | Duality",
    "UMP-45 | Wild Child",
    "M4A4 | Temukau",
    // Fracture Case
    "SSG 08 | Mainframe 001",
    "P250 | Cassette",
    "MAC-10 | Allure",
    "Galil AR | Connexion",
    "M4A4 | Tooth Fairy",
    "Glock-18 | Vogue",
    "AK-47 | Legion of Anubis",
    // Kilowatt Case
    "MAC-10 | Light Box",
    "XM1014 | Irezumi",
    "Glock-18 | Block-18",
    "Sawed-Off | Analog Input",
    "M4A1-S | Black Lotus",
    "USP-S | Jawbreaker",
    "AK-47 | Inheritance",
    // Gallery Case
    "USP-S | 27",
    "MP5-SD | Statics",
    "M4A4 | Turbine",
    "MAC-10 | Saibā Oni",
    "AK-47 | The Outsiders",
    "UMP-45 | Neo-Noir",
    "M4A1-S | Vaporwave",
    // CS20 Case
    "MAC-10 | Classic Crate",
    "FAMAS | Decommissioned",
    "M249 | Aztec",
    "UMP-45 | Plastique",
    "MP9 | Hydra",
    "P90 | Nostalgia",
    "AWP | Wildfire",
    // Dreams & Nightmares Case
    "MAC-10 | Ensnared",
    "Sawed-Off | Spirit Board",
    "M4A1-S | Night Terror",
    "XM1014 | Zombie Offensive",
    "FAMAS | Rapid Eye Movement",
    "MP7 | Abyssal Apparition",
    "AK-47 | Nightwish",
    // Recoil Case
    "FAMAS | Meow 36",
    "Negev | Drop Me",
    "SG 553 | Dragon Tech",
    "P90 | Vent Rush",
    "AK-47 | Ice Coaled",
    "P250 | Visions",
    "USP-S | Printstream",
    // ESL One Cologne 2014 Inferno Souvenir Package
    "MAG-7 | Sand Dune",
    "Nova | Walnut",
    "P250 | Gunsmoke",
    "M4A4 | Tornado",
    "Dual Berettas | Anodized Navy",
    "Tec-9 | Brass",
    // Berlin 2019 Vertigo Souvenir Package
    "MAC-10 | Urban DDPAT",
    "XM1014 | Urban Perforated",
    "PP-Bizon | Carbon Fiber",
    "P90 | Glacier Mesh",
    "AK-47 | Black Laminate",
    "Dual Berettas | Demolition",
    // Iconic standalone skins
    "AK-47 | Redline",
    "AWP | Asiimov",
    "M4A4 | Howl",
    "M4A1-S | Printstream",
    "Desert Eagle | Blaze",
    "AWP | Dragon Lore",
    "AK-47 | Case Hardened",
    "USP-S | Kill Confirmed",
    "Glock-18 | Fade",
    "AWP | Lightning Strike",
    "AK-47 | Vulcan",
    "M4A4 | Neo-Noir",
    // Knives
    "★ Nomad Knife | Marble Fade",
    "★ Skeleton Knife | Fade",
    "★ Paracord Knife | Fade",
    "★ Survival Knife | Fade",
    "★ Kukri Knife | Fade",
    "★ Kukri Knife | Slaughter",
    "★ Classic Knife | Fade",
    "★ Classic Knife | Slaughter",
    "★ Butterfly Knife | Lore",
    "★ Butterfly Knife | Bright Water",
    "★ Bowie Knife | Lore",
    "★ Karambit | Fade",
    // Gloves
    "★ Driver Gloves | King Snake",
    "★ Hand Wraps | Cobalt Skulls",
    "★ Hydra Gloves | Emerald",
    "★ Driver Gloves | Snow Leopard",
    "★ Hand Wraps | CAUTION!",
    "★ Broken Fang Gloves | Jade",
    "★ Sport Gloves | Vice",
    "★ Specialist Gloves | Crimson Kimono",
];

/// Weapon cases selected for key-required container drops.
pub const SELECTED_CASES: &[&str] = &[
    "Fever Case",
    "Revolution Case",
    "Fracture Case",
    "Kilowatt Case",
    "Gallery Case",
    "CS20 Case",
    "Dreams & Nightmares Case",
    "Recoil Case",
];

/// Sticker capsules selected for sticker drops.
pub const SELECTED_STICKER_CAPSULES: &[&str] =
    &["Sticker Capsule 2", "Slid3 Capsule", "Enfu Sticker Capsule"];

/// Keyless souvenir packages selected for souvenir skin drops.
pub const SELECTED_SOUVENIR_PACKAGES: &[&str] = &[
    "ESL One Cologne 2014 Inferno Souvenir Package",
    "Berlin 2019 Vertigo Souvenir Package",
];

/// Keyless collectible pins capsule.
pub const SELECTED_PINS_CAPSULES: &[&str] = &["Collectible Pins Capsule Series 1"];

/// 22 stickers spanning capsule drops and iconic tournament stickers.
pub const SELECTED_STICKERS: &[&str] = &[
    // Sticker Capsule 2
    "Sticker | Banana",
    "Sticker | Chicken Lover",
    "Sticker | Let's Roll-oll (Holo)",
    "Sticker | Bish (Holo)",
    "Sticker | Crown (Foil)",
    "Sticker | Stupid Banana (Foil)",
    // Slid3 Capsule
    "Sticker | Boom",
    "Sticker | Countdown",
    "Sticker | Hard Cluck Life",
    "Sticker | Move It",
    "Sticker | Boom (Holo)",
    "Sticker | Boom (Foil)",
    // Enfu Sticker Capsule
    "Sticker | Chabo",
    "Sticker | Bombsquad",
    "Sticker | Skulltorgeist",
    "Sticker | Unicorn (Holo)",
    "Sticker | Bombsquad (Foil)",
    // Iconic tournament stickers
    "Sticker | Titan (Holo) | Katowice 2014",
    "Sticker | Natus Vincere (Holo) | Katowice 2014",
    "Sticker | iBUYPOWER (Holo) | Katowice 2014",
    "Sticker | Fnatic (Holo) | Katowice 2014",
    "Sticker | Howling Dawn",
];

/// Nine keys matching the eight selected cases plus the legacy sticker capsule key.
pub const SELECTED_KEYS: &[&str] = &[
    "Fever Case Key",
    "Revolution Case Key",
    "Fracture Case Key",
    "Kilowatt Case Key",
    "Gallery Case Key",
    "CS20 Case Key",
    "Dreams & Nightmares Case Key",
    "Recoil Case Key",
    "CS:GO Capsule Key",
];

/// Eight collectibles: six pins from the pins capsule plus two standalone items.
pub const SELECTED_COLLECTIBLES: &[&str] = &[
    "Guardian Pin",
    "Tactics Pin",
    "Nuke Pin",
    "Italy Pin",
    "Inferno Pin",
    "Guardian Elite Pin",
    "5 Year Veteran Coin",
    "Genuine Mirage Pin",
];

/// Maps a source wear display name to its SKU/API code.
#[must_use]
pub fn wear_code(name: &str) -> Option<&'static str> {
    match name {
        "Factory New" => Some("fn"),
        "Minimal Wear" => Some("mw"),
        "Field-Tested" => Some("ft"),
        "Well-Worn" => Some("ww"),
        "Battle-Scarred" => Some("bs"),
        _ => None,
    }
}

/// Maps a wear code back to its source display name.
#[must_use]
pub fn wear_display_name(code: &str) -> Option<&'static str> {
    match code {
        "fn" => Some("Factory New"),
        "mw" => Some("Minimal Wear"),
        "ft" => Some("Field-Tested"),
        "ww" => Some("Well-Worn"),
        "bs" => Some("Battle-Scarred"),
        _ => None,
    }
}

/// Maps source weapon category names to catalog category ids.
#[must_use]
pub fn weapon_category(source_category: &str) -> Option<&'static str> {
    match source_category {
        "Knives" => Some("knives"),
        "Gloves" => Some("gloves"),
        "Rifles" => Some("rifles"),
        "Pistols" => Some("pistols"),
        "SMGs" => Some("smgs"),
        "Heavy" => Some("heavy"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        CATEGORIES, SELECTED_CASES, SELECTED_COLLECTIBLES, SELECTED_KEYS, SELECTED_SKINS,
        SELECTED_SOUVENIR_PACKAGES, SELECTED_STICKER_CAPSULES, SELECTED_STICKERS,
        curated_selection, weapon_category, wear_code, wear_display_name,
    };

    #[test]
    fn curated_selection_has_expected_counts_and_unique_names() {
        let selection = curated_selection();
        assert_eq!(selection.skin_names.len(), 100);
        assert_eq!(selection.case_names.len(), 8);
        assert_eq!(selection.sticker_capsule_names.len(), 3);
        assert_eq!(selection.souvenir_package_names.len(), 2);
        assert_eq!(selection.pins_capsule_names.len(), 1);
        assert_eq!(selection.sticker_names.len(), 22);
        assert_eq!(selection.key_names.len(), 9);
        assert_eq!(selection.collectible_names.len(), 8);
        let total = SELECTED_SKINS.len()
            + SELECTED_STICKERS.len()
            + SELECTED_CASES.len()
            + SELECTED_STICKER_CAPSULES.len()
            + SELECTED_SOUVENIR_PACKAGES.len()
            + 1
            + SELECTED_KEYS.len()
            + SELECTED_COLLECTIBLES.len();
        assert_eq!(total, 153);
        let all: Vec<&str> = SELECTED_SKINS
            .iter()
            .chain(SELECTED_STICKERS)
            .chain(SELECTED_CASES)
            .chain(SELECTED_STICKER_CAPSULES)
            .chain(SELECTED_SOUVENIR_PACKAGES)
            .chain(SELECTED_KEYS)
            .chain(SELECTED_COLLECTIBLES)
            .copied()
            .collect();
        let unique: BTreeSet<&str> = all.iter().copied().collect();
        assert_eq!(unique.len(), all.len(), "curated names must be unique");
    }

    #[test]
    fn categories_and_wear_mappings_are_consistent() {
        let ids: BTreeSet<&str> = CATEGORIES.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), CATEGORIES.len());
        for (idx, category) in CATEGORIES.iter().enumerate() {
            assert_eq!(category.order, u32::try_from(idx + 1).unwrap());
        }
        for code in ["fn", "mw", "ft", "ww", "bs"] {
            let name = wear_display_name(code).unwrap();
            assert_eq!(wear_code(name), Some(code));
        }
        assert_eq!(wear_code("Unknown"), None);
        assert_eq!(weapon_category("Rifles"), Some("rifles"));
        assert_eq!(weapon_category("Equipment"), None);
    }
}
