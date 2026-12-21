//! Curated catalog selection and category definitions.
//!
//! The curated set targets 350–550 real CS2 base items while keeping images
//! and JSON compact. Weapon skin and item names are referenced by their exact
//! ByMykel/CSGO-API English names (or ids for phased/ambiguous skins); the
//! importer fails loudly if a name becomes ambiguous or disappears upstream.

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

/// 295 weapon/knife/glove skins: launch picks, ten added cases, knives, gloves and standalones.
pub const SELECTED_SKINS: &[&str] = &[
    "USP-S | PC-GRN",
    "XM1014 | Mockingbird",
    "Desert Eagle | Serpent Strike",
    "Galil AR | Control",
    "AK-47 | Searing Rage",
    "Glock-18 | Shinobu",
    "AWP | Printstream",
    "MP9 | Featherweight",
    "P250 | Re.built",
    "M4A1-S | Emphorosaur-S",
    "MAC-10 | Sakkaku",
    "AWP | Duality",
    "UMP-45 | Wild Child",
    "M4A4 | Temukau",
    "SSG 08 | Mainframe 001",
    "P250 | Cassette",
    "MAC-10 | Allure",
    "Galil AR | Connexion",
    "M4A4 | Tooth Fairy",
    "Glock-18 | Vogue",
    "AK-47 | Legion of Anubis",
    "MAC-10 | Light Box",
    "XM1014 | Irezumi",
    "Glock-18 | Block-18",
    "Sawed-Off | Analog Input",
    "M4A1-S | Black Lotus",
    "USP-S | Jawbreaker",
    "AK-47 | Inheritance",
    "USP-S | 27",
    "MP5-SD | Statics",
    "M4A4 | Turbine",
    "MAC-10 | Saibā Oni",
    "AK-47 | The Outsiders",
    "UMP-45 | Neo-Noir",
    "M4A1-S | Vaporwave",
    "MAC-10 | Classic Crate",
    "FAMAS | Decommissioned",
    "M249 | Aztec",
    "UMP-45 | Plastique",
    "MP9 | Hydra",
    "P90 | Nostalgia",
    "AWP | Wildfire",
    "MAC-10 | Ensnared",
    "Sawed-Off | Spirit Board",
    "M4A1-S | Night Terror",
    "XM1014 | Zombie Offensive",
    "FAMAS | Rapid Eye Movement",
    "MP7 | Abyssal Apparition",
    "AK-47 | Nightwish",
    "FAMAS | Meow 36",
    "Negev | Drop Me",
    "SG 553 | Dragon Tech",
    "P90 | Vent Rush",
    "AK-47 | Ice Coaled",
    "P250 | Visions",
    "USP-S | Printstream",
    "MAG-7 | Sand Dune",
    "Nova | Walnut",
    "P250 | Gunsmoke",
    "M4A4 | Tornado",
    "Dual Berettas | Anodized Navy",
    "Tec-9 | Brass",
    "MAC-10 | Urban DDPAT",
    "XM1014 | Urban Perforated",
    "PP-Bizon | Carbon Fiber",
    "P90 | Glacier Mesh",
    "AK-47 | Black Laminate",
    "Dual Berettas | Demolition",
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
    "★ Driver Gloves | King Snake",
    "★ Hand Wraps | Cobalt Skulls",
    "★ Hydra Gloves | Emerald",
    "★ Driver Gloves | Snow Leopard",
    "★ Hand Wraps | CAUTION!",
    "★ Broken Fang Gloves | Jade",
    "★ Sport Gloves | Vice",
    "★ Specialist Gloves | Crimson Kimono",
    "Glock-18 | Catacombs",
    "M249 | System Lock",
    "MP9 | Deadly Poison",
    "SCAR-20 | Grotto",
    "XM1014 | Quicksilver",
    "Dual Berettas | Urban Shock",
    "Desert Eagle | Naga",
    "MAC-10 | Malachite",
    "Sawed-Off | Serenity",
    "AK-47 | Cartel",
    "M4A4 | 龍王 (Dragon King)",
    "P250 | Muertos",
    "AWP | Man-o'-war",
    "Galil AR | Chatterbox",
    "Five-SeveN | Violent Daimyo",
    "MAC-10 | Carnivore",
    "Nova | Exo",
    "P250 | Iron Clad",
    "PP-Bizon | Harvester",
    "SG 553 | Aerial",
    "Tec-9 | Ice Cap",
    "AUG | Aristocrat",
    "AWP | Phobos",
    "P90 | Chopper",
    "R8 Revolver | Reboot",
    "Sawed-Off | Limelight",
    "M4A4 | Desolate Space",
    "P2000 | Imperial Dragon",
    "SCAR-20 | Bloodsport",
    "Glock-18 | Wasteland Rebel",
    "M4A1-S | Mecha Industries",
    "CZ75-Auto | Polymer",
    "Glock-18 | Ironwork",
    "MP7 | Cirrus",
    "Galil AR | Black Sand",
    "MP9 | Sand Scale",
    "MAG-7 | Sonar",
    "P2000 | Turf",
    "Dual Berettas | Royal Consorts",
    "G3SG1 | Stinger",
    "M4A1-S | Flashback",
    "Nova | Gila",
    "USP-S | Cyrex",
    "FAMAS | Mecha Industries",
    "P90 | Shallow Grave",
    "Sawed-Off | Wasteland Princess",
    "SSG 08 | Dragonfire",
    "M4A4 | Buzz Kill",
    "FAMAS | Crypsis",
    "AK-47 | Uncharted",
    "MAC-10 | Whitefish",
    "Galil AR | Akoben",
    "MP7 | Mischief",
    "P250 | Verdigris",
    "P90 | Off World",
    "AWP | Atheris",
    "Tec-9 | Bamboozle",
    "Desert Eagle | Light Rail",
    "MP5-SD | Gauss",
    "UMP-45 | Moonrise",
    "R8 Revolver | Skull Crusher",
    "AUG | Momentum",
    "XM1014 | Incinegator",
    "Five-SeveN | Angry Mob",
    "M4A4 | The Emperor",
    "SG 553 | Heavy Metal",
    "Glock-18 | Clear Polymer",
    "M249 | O.S.I.P.R.",
    "CZ75-Auto | Circaetus",
    "UMP-45 | Oscillator",
    "R8 Revolver | Junk Yard",
    "Nova | Windblown",
    "P250 | Cyber Shell",
    "Negev | dev_texture",
    "MAC-10 | Button Masher",
    "Desert Eagle | Trigger Discipline",
    "AK-47 | Slate",
    "MP9 | Food Chain",
    "XM1014 | XOXO",
    "Galil AR | Chromatic Aberration",
    "USP-S | The Traitor",
    "M4A4 | In Living Color",
    "PP-Bizon | Photic Zone",
    "Dual Berettas | Cartel",
    "MAC-10 | Lapis Gator",
    "SSG 08 | Necropos",
    "Tec-9 | Jambiya",
    "USP-S | Lead Conduit",
    "FAMAS | Valence",
    "Five-SeveN | Triumvirate",
    "Glock-18 | Royal Legion",
    "MAG-7 | Praetorian",
    "MP7 | Impire",
    "AWP | Elite Build",
    "Desert Eagle | Kumicho Dragon",
    "Nova | Hyper Beast",
    "AK-47 | Fuel Injector",
    "M4A4 | The Battlestar",
    "PP-Bizon | Jungle Slipstream",
    "SCAR-20 | Blueprint",
    "Desert Eagle | Oxide Blaze",
    "Five-SeveN | Capillary",
    "MP7 | Akoben",
    "P250 | Ripple",
    "Sawed-Off | Zander",
    "Galil AR | Crimson Tsunami",
    "M249 | Emerald Poison Dart",
    "MAC-10 | Last Dive",
    "UMP-45 | Scaffold",
    "XM1014 | Seasons",
    "AWP | Fever Dream",
    "CZ75-Auto | Xiangliu",
    "M4A1-S | Decimator",
    "AK-47 | Bloodsport",
    "USP-S | Neo-Noir",
    "PP-Bizon | Night Riot",
    "Five-SeveN | Flame Test",
    "MP9 | Black Sand",
    "P2000 | Urban Hazard",
    "R8 Revolver | Grip",
    "SG 553 | Aloha",
    "XM1014 | Oxide Blaze",
    "Glock-18 | Moonrise",
    "Negev | Lionfish",
    "Nova | Wild Six",
    "MAG-7 | SWAG-7",
    "UMP-45 | Arctic Wolf",
    "AUG | Stymphalian",
    "AWP | Mortis",
    "USP-S | Cortex",
    "MP7 | Bloodsport",
    "MP9 | Modest Threat",
    "Glock-18 | Oxide Blaze",
    "Nova | Wood Fired",
    "M4A4 | Magnesium",
    "Sawed-Off | Black Sand",
    "SG 553 | Danger Close",
    "Tec-9 | Fubar",
    "G3SG1 | Scavenger",
    "Galil AR | Signal",
    "MAC-10 | Pipe Down",
    "P250 | Nevermore",
    "USP-S | Flashback",
    "UMP-45 | Momentum",
    "Desert Eagle | Mecha Industries",
    "MP5-SD | Phosphor",
    "AK-47 | Asiimov",
    "AWP | Neo-Noir",
    "AUG | Amber Slipstream",
    "Dual Berettas | Shred",
    "Glock-18 | Warhawk",
    "MP9 | Capillary",
    "P90 | Traction",
    "R8 Revolver | Survivalist",
    "Tec-9 | Snek-9",
    "CZ75-Auto | Eco",
    "G3SG1 | High Seas",
    "Nova | Toy Soldier",
    "AWP | PAW",
    "MP7 | Powercore",
    "M4A1-S | Nightmare",
    "Sawed-Off | Devourer",
    "FAMAS | Eye of Athena",
    "AK-47 | Neon Rider",
    "Desert Eagle | Code Red",
    "★ Bayonet | Marble Fade",
    "★ Flip Knife | Marble Fade",
    "★ Bayonet | Lore",
    "★ Flip Knife | Lore",
    "★ Karambit | Lore",
    "★ M9 Bayonet | Lore",
    "★ Stiletto Knife | Tiger Tooth",
    "★ Navaja Knife | Fade",
    "★ Ursus Knife | Fade",
    "★ Bowie Knife | Fade",
    "★ Falchion Knife | Marble Fade",
    "★ Butterfly Knife | Slaughter",
    "AK-47 | Jaguar",
    "M4A1-S | Hyper Beast",
    "AWP | Containment Breach",
    "SSG 08 | Blood in the Water",
    "Desert Eagle | Printstream",
    "Glock-18 | Water Elemental",
    "USP-S | Orion",
    "P90 | Asiimov",
    "MP7 | Nemesis",
    "XM1014 | Tranquility",
    "★ Sport Gloves | Pandora's Box",
    "★ Sport Gloves | Superconductor",
    "★ Specialist Gloves | Emerald Web",
    "★ Specialist Gloves | Fade",
    "★ Driver Gloves | Crimson Weave",
    "★ Driver Gloves | Black Tie",
    "★ Moto Gloves | Spearmint",
    "★ Hand Wraps | Slaughter",
];

/// Phased skins selected by source id (source names repeat across phases).
pub const SELECTED_SKIN_IDS: &[&str] = &[
    "skin-e9fb2b0e49e8",
    "skin-6e3025b02bdd",
    "skin-c5c8a3b9df72",
    "skin-ae7ba223bf1f",
];

/// 18 weapon cases selected for key-required container drops.
pub const SELECTED_CASES: &[&str] = &[
    "Fever Case",
    "Revolution Case",
    "Fracture Case",
    "Kilowatt Case",
    "Gallery Case",
    "CS20 Case",
    "Dreams & Nightmares Case",
    "Recoil Case",
    "Chroma Case",
    "Gamma Case",
    "Glove Case",
    "Prisma Case",
    "Snakebite Case",
    "Operation Wildfire Case",
    "Spectrum Case",
    "Clutch Case",
    "Danger Zone Case",
    "Horizon Case",
];

/// Six sticker capsules selected for sticker drops.
pub const SELECTED_STICKER_CAPSULES: &[&str] = &[
    "Sticker Capsule 2",
    "Slid3 Capsule",
    "Enfu Sticker Capsule",
    "Sticker Capsule",
    "Perfect World Sticker Capsule 1",
    "Bestiary Capsule",
];

/// Keyless souvenir packages selected for souvenir skin drops.
pub const SELECTED_SOUVENIR_PACKAGES: &[&str] = &[
    "ESL One Cologne 2014 Inferno Souvenir Package",
    "Berlin 2019 Vertigo Souvenir Package",
];

/// Keyless collectible pins capsules.
pub const SELECTED_PINS_CAPSULES: &[&str] = &[
    "Collectible Pins Capsule Series 1",
    "Collectible Pins Capsule Series 2",
    "Collectible Pins Capsule Series 3",
];

/// 82 stickers spanning capsule drops, holo/gold/foil and iconic tournament stickers.
pub const SELECTED_STICKERS: &[&str] = &[
    "Sticker | Banana",
    "Sticker | Chicken Lover",
    "Sticker | Let's Roll-oll (Holo)",
    "Sticker | Bish (Holo)",
    "Sticker | Crown (Foil)",
    "Sticker | Stupid Banana (Foil)",
    "Sticker | Boom",
    "Sticker | Countdown",
    "Sticker | Hard Cluck Life",
    "Sticker | Move It",
    "Sticker | Boom (Holo)",
    "Sticker | Boom (Foil)",
    "Sticker | Chabo",
    "Sticker | Bombsquad",
    "Sticker | Skulltorgeist",
    "Sticker | Unicorn (Holo)",
    "Sticker | Bombsquad (Foil)",
    "Sticker | Titan (Holo) | Katowice 2014",
    "Sticker | Natus Vincere (Holo) | Katowice 2014",
    "Sticker | iBUYPOWER (Holo) | Katowice 2014",
    "Sticker | Fnatic (Holo) | Katowice 2014",
    "Sticker | Howling Dawn",
    "Sticker | Lucky 13",
    "Sticker | Aces High",
    "Sticker | I Conquered",
    "Sticker | Seek & Destroy",
    "Sticker | Black Dog",
    "Sticker | Fearsome",
    "Sticker | Cerberus",
    "Sticker | Easy Peasy",
    "Sticker | Luck Skill",
    "Sticker | Vigilance",
    "Sticker | Aces High (Holo)",
    "Sticker | Fearsome (Holo)",
    "Sticker | Vigilance (Holo)",
    "Sticker | Lucky 13 (Foil)",
    "Sticker | Luck Skill (Foil)",
    "Sticker | Hotpot",
    "Sticker | Noodles",
    "Sticker | Rice Bomb",
    "Sticker | Terror Rice",
    "Sticker | Water Gun",
    "Sticker | Cheongsam",
    "Sticker | Fancy Koi",
    "Sticker | Guardian Dragon",
    "Sticker | Mahjong Fa",
    "Sticker | Mahjong Rooster",
    "Sticker | Mahjong Zhong",
    "Sticker | Toy Tiger",
    "Sticker | Cheongsam (Holo)",
    "Sticker | Guardian Dragon (Foil)",
    "Sticker | Fancy Koi (Foil)",
    "Sticker | Basilisk",
    "Sticker | Dragon",
    "Sticker | Hippocamp",
    "Sticker | Manticore",
    "Sticker | Pegasus",
    "Sticker | Phoenix Reborn",
    "Sticker | Sphinx",
    "Sticker | Hippocamp (Holo)",
    "Sticker | Manticore (Holo)",
    "Sticker | Pegasus (Holo)",
    "Sticker | Sphinx (Holo)",
    "Sticker | Basilisk (Foil)",
    "Sticker | Dragon (Foil)",
    "Sticker | Phoenix Reborn (Foil)",
    "Sticker | Cloud9 (Holo) | Cologne 2014",
    "Sticker | Team Liquid (Holo) | Cologne 2016",
    "Sticker | 3DMAX (Holo) | Katowice 2014",
    "Sticker | compLexity Gaming (Holo) | Katowice 2014",
    "Sticker | Team Dignitas (Holo) | Katowice 2014",
    "Sticker | HellRaisers (Holo) | Katowice 2014",
    "Sticker | LGB eSports (Holo) | Katowice 2014",
    "Sticker | mousesports (Holo) | Katowice 2014",
    "Sticker | Ninjas in Pyjamas (Holo) | Katowice 2014",
    "Sticker | Reason Gaming (Holo) | Katowice 2014",
    "Sticker | Team LDLC.com (Holo) | Katowice 2014",
    "Sticker | Vox Eminor (Holo) | Katowice 2014",
    "Sticker | Titan (Foil) | Katowice 2014",
    "Sticker | Natus Vincere (Foil) | Katowice 2014",
    "Sticker | iBUYPOWER (Foil) | Katowice 2014",
    "Sticker | Fnatic (Foil) | Katowice 2014",
];

/// 19 keys matching the eighteen selected cases plus the legacy sticker capsule key.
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
    "Chroma Case Key",
    "Gamma Case Key",
    "Glove Case Key",
    "Prisma Case Key",
    "Snakebite Case Key",
    "Operation Wildfire Case Key",
    "Spectrum Case Key",
    "Clutch Case Key",
    "Danger Zone Case Key",
    "Horizon Case Key",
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

/// 20 charms spanning all four charm collections.
pub const SELECTED_CHARMS: &[&str] = &[
    "Charm | 8 Ball IGL",
    "Charm | Big Brain",
    "Charm | Biomech",
    "Charm | Bomb Tag",
    "Charm | Butane Buddy",
    "Charm | Big Kev",
    "Charm | Chicken Lil'",
    "Charm | Diamond Dog",
    "Charm | Diner Dog",
    "Charm | Hot Howl",
    "Charm | Dead Weight",
    "Charm | Hang Loose",
    "Charm | Lil' Baller",
    "Charm | Lil' Boo",
    "Charm | Lil' Buns",
    "Charm | Baby Karat CT",
    "Charm | Baby Karat T",
    "Charm | Baby's AK",
    "Charm | Backsplash",
    "Charm | Die-cast AK",
];

/// 16 agents spanning both teams, all rarities and all three agent collections.
pub const SELECTED_AGENTS: &[&str] = &[
    "'Medium Rare' Crasswater | Guerrilla Warfare",
    "'The Doctor' Romanov | Sabre",
    "Chef d'Escadron Rouchard | Gendarmerie Nationale",
    "Cmdr. Davida 'Goggles' Fernandez | SEAL Frogman",
    "'Two Times' McCoy | TACP Cavalry",
    "'Two Times' McCoy | USAF TACP",
    "1st Lieutenant Farlow | SWAT",
    "Arno The Overgrown | Guerrilla Warfare",
    "'Blueberries' Buckshot | NSWC SEAL",
    "Buckshot | NSWC SEAL",
    "Col. Mangos Dabisi | Guerrilla Warfare",
    "Dragomir | Sabre",
    "3rd Commando Company | KSK",
    "Aspirant | Gendarmerie Nationale",
    "B Squadron Officer | SAS",
    "Bio-Haz Specialist | SWAT",
];

/// 20 music kits (normal and `StatTrak` variants).
pub const SELECTED_MUSIC_KITS: &[&str] = &[
    "Valve, Counter-Strike 2",
    "StatTrak™ Music Kit | Feed Me, High Noon",
    "Music Kit | Matt Lange, IsoRhythm",
    "StatTrak™ Music Kit | Proxy, Battlepack",
    "StatTrak™ Music Kit | Daniel Sadowski, The 8-Bit Kit",
    "Music Kit | Beartooth, Disgusting",
    "StatTrak™ Music Kit | Twin Atlantic, GLA",
    "StatTrak™ Music Kit | Dren, Gunman Taco Truck",
    "StatTrak™ Music Kit | Matt Levine, Drifter",
    "StatTrak™ Music Kit | Chipzel, ~Yellow Magic~",
    "Music Kit | The Verkkars & n0thing, Flashbang Dance",
    "StatTrak™ Music Kit | Meechy Darko, Gothic Luxury",
    "StatTrak™ Music Kit | ISOxo, inhuman",
    "Music Kit | Ben Bromfield, Rabbit Hole",
    "StatTrak™ Music Kit | Tim Huling, Devil's Paintbrush",
    "Music Kit | James and the Cold Gun, Chewing Glass",
    "Music Kit | Selective Response, No Love Only Pleasure",
    "StatTrak™ Music Kit | Pirapus, EVERYNITE",
    "Music Kit | DJ DIESEL & Hairitage, BANG YOUR HEAD",
    "StatTrak™ Music Kit | Vicetone & Cozi Zuehlsdorff, Nevada",
];

/// 22 collectible pins from Pins Capsules Series 2 and 3.
pub const SELECTED_PINS: &[&str] = &[
    "Guardian 2 Pin",
    "Bravo Pin",
    "Baggage Pin",
    "Phoenix Pin",
    "Office Pin",
    "Cobblestone Pin",
    "Overpass Pin",
    "Bloodhound Pin",
    "Cache Pin",
    "Chroma Pin",
    "Valeria Phoenix Pin",
    "Guardian 3 Pin",
    "Canals Pin",
    "Welcome to the Clutch Pin",
    "Death Sentence Pin",
    "Inferno 2 Pin",
    "Wildfire Pin",
    "Easy Peasy Pin",
    "Aces High Pin",
    "Hydra Pin",
    "Howl Pin",
    "Brigadier General Pin",
];

/// 18 patches spanning High Grade, Remarkable and Exotic rarities.
pub const SELECTED_PATCHES: &[&str] = &[
    "Patch | Crazy Banana",
    "Patch | The Boss",
    "Patch | Chicken Lover",
    "Patch | Welcome to the Clutch",
    "Patch | Dragon",
    "Patch | Easy Peasy",
    "Patch | Rage",
    "Patch | Howl",
    "Patch | Koi",
    "Patch | Longevity",
    "Patch | Wildfire",
    "Patch | Vigilance",
    "Patch | Bloodhound",
    "Patch | Bravo",
    "Patch | Breakout",
    "Patch | Danger Zone",
    "Patch | Hydra",
    "Patch | Payback",
];

/// 17 sealed graffiti patterns across all four source rarities.
pub const SELECTED_GRAFFITI: &[&str] = &[
    "Sealed Graffiti | Blood Boiler",
    "Sealed Graffiti | Drug War Veteran",
    "Sealed Graffiti | Rekt",
    "Sealed Graffiti | Clutch King",
    "Sealed Graffiti | Fire Serpent",
    "Sealed Graffiti | Hamster Hawk",
    "Sealed Graffiti | Kawaii Killer CT",
    "Sealed Graffiti | Kawaii Killer Terrorist",
    "Sealed Graffiti | Martha",
    "Sealed Graffiti | Chabo",
    "Sealed Graffiti | Flickshot",
    "Sealed Graffiti | Ivette",
    "Sealed Graffiti | Old School",
    "Sealed Graffiti | X-Axes (Brick Red)",
    "Sealed Graffiti | X-Axes (Blood Red)",
    "Sealed Graffiti | X-Axes (Tiger Orange)",
    "Sealed Graffiti | X-Axes (Dust Brown)",
];

/// Maps source crate type names to catalog container kinds.
#[must_use]
pub fn container_kind(source_type: Option<&str>) -> Option<&'static str> {
    match source_type? {
        "Case" => Some("case"),
        "Sticker Capsule" => Some("sticker_capsule"),
        "Souvenir" => Some("souvenir_package"),
        "Pins" => Some("pins_capsule"),
        _ => None,
    }
}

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
        assert_eq!(weapon_category("Equipment"), None);
        assert_eq!(container_kind(Some("Case")), Some("case"));
        assert_eq!(container_kind(Some("Pins")), Some("pins_capsule"));
    }
}
