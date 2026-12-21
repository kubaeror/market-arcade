use super::{
    FloorSpec, OfficeItem, OfficeTheme, WallSpec, achievement_unlock, campaign_unlock,
    contact_unlock, default_unlock, division_unlock, item, path_unlock,
};

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn themes() -> Vec<OfficeTheme> {
    vec![
        OfficeTheme {
            id: "theme_default".to_owned(),
            name: "First Deposit Loft".to_owned(),
            description:
                "The loft every new trader starts in: warm brick, dark oak and the city outside."
                    .to_owned(),
            wall: WallSpec {
                style: "brick".to_owned(),
                primary: "#3d3229".to_owned(),
                accent: "#c9a227".to_owned(),
            },
            floor: FloorSpec {
                style: "oak_planks".to_owned(),
                color: "#5a4432".to_owned(),
            },
            unlocked_by: default_unlock(),
        },
        OfficeTheme {
            id: "theme_architect".to_owned(),
            name: "The Exchange Floor".to_owned(),
            description: "Polished marble and brass for the architect who built the spread."
                .to_owned(),
            wall: WallSpec {
                style: "marble".to_owned(),
                primary: "#8f9aa8".to_owned(),
                accent: "#c9a227".to_owned(),
            },
            floor: FloorSpec {
                style: "marble".to_owned(),
                color: "#6c7480".to_owned(),
            },
            unlocked_by: path_unlock("architect", "Market Architect path"),
        },
        OfficeTheme {
            id: "theme_curator".to_owned(),
            name: "The Gallery".to_owned(),
            description: "Museum walls and soft spots for the curator's collection.".to_owned(),
            wall: WallSpec {
                style: "gallery".to_owned(),
                primary: "#2e2b36".to_owned(),
                accent: "#7fc4b4".to_owned(),
            },
            floor: FloorSpec {
                style: "concrete".to_owned(),
                color: "#4a4653".to_owned(),
            },
            unlocked_by: path_unlock("curator", "The Curator path"),
        },
        OfficeTheme {
            id: "theme_syndicate".to_owned(),
            name: "The Back Room".to_owned(),
            description: "Dark wood, low light and a door that closes silently.".to_owned(),
            wall: WallSpec {
                style: "panelled".to_owned(),
                primary: "#241f1c".to_owned(),
                accent: "#7fb2e5".to_owned(),
            },
            floor: FloorSpec {
                style: "carpet".to_owned(),
                color: "#1e1a17".to_owned(),
            },
            unlocked_by: path_unlock("syndicate", "The Syndicate path"),
        },
        OfficeTheme {
            id: "theme_signal".to_owned(),
            name: "The Terminal Room".to_owned(),
            description: "Screens, cables and cyan light for the cycle caller.".to_owned(),
            wall: WallSpec {
                style: "terminal".to_owned(),
                primary: "#22303a".to_owned(),
                accent: "#5dd6c8".to_owned(),
            },
            floor: FloorSpec {
                style: "metal".to_owned(),
                color: "#2c3b45".to_owned(),
            },
            unlocked_by: path_unlock("signal", "The Signal path"),
        },
        OfficeTheme {
            id: "theme_champion".to_owned(),
            name: "Hall of Fame".to_owned(),
            description: "A gala backdrop for season champions and award winners.".to_owned(),
            wall: WallSpec {
                style: "gala".to_owned(),
                primary: "#4a3f7a".to_owned(),
                accent: "#f5cf7e".to_owned(),
            },
            floor: FloorSpec {
                style: "parquet".to_owned(),
                color: "#6b5a3a".to_owned(),
            },
            unlocked_by: achievement_unlock("title_vault_champion", "Vault Champion title"),
        },
        OfficeTheme {
            id: "theme_anniversary".to_owned(),
            name: "Anniversary Suite".to_owned(),
            description: "A limited suite celebrating the Vault's birthday season.".to_owned(),
            wall: WallSpec {
                style: "festive".to_owned(),
                primary: "#5a2e3a".to_owned(),
                accent: "#c9a227".to_owned(),
            },
            floor: FloorSpec {
                style: "oak_planks".to_owned(),
                color: "#4a3226".to_owned(),
            },
            unlocked_by: achievement_unlock("title_vault_award", "Vault Awards participation"),
        },
    ]
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn furniture() -> Vec<OfficeItem> {
    vec![
        item(
            "desk_steel",
            "Steel Trader Desk",
            "A heavy steel desk with a built-in ticker rail.",
            "desk",
            "#6c7480",
            default_unlock(),
        ),
        item(
            "desk_oak",
            "Merchant Oak Desk",
            "Warm oak with brass inlays, the classic choice.",
            "desk",
            "#8b5a2b",
            default_unlock(),
        ),
        item(
            "desk_glass",
            "Terminal Glass Desk",
            "Glass and aluminum, built for three screens.",
            "desk",
            "#7fb2e5",
            path_unlock("signal", "The Signal path"),
        ),
        item(
            "chair_leather",
            "Leather Wingback",
            "A chair that tells the market to wait.",
            "chair",
            "#3d3229",
            default_unlock(),
        ),
        item(
            "chair_racing",
            "Sniper's Racing Chair",
            "Low, fast and always tilted toward the ticker.",
            "chair",
            "#c2703d",
            contact_unlock("snipe_hale", 3, "Snipe Hale, Trust 3"),
        ),
        item(
            "shelf_pine",
            "Pine Shelf",
            "Plain pine shelving for a growing collection.",
            "shelf",
            "#5a4432",
            default_unlock(),
        ),
        item(
            "shelf_glass",
            "Curator's Glass Cabinet",
            "Museum glass with soft lighting.",
            "shelf",
            "#7fc4b4",
            path_unlock("curator", "The Curator path"),
        ),
        item(
            "shelf_vault",
            "Vault Rack",
            "A steel rack that once held house stock.",
            "shelf",
            "#4a6fa5",
            campaign_unlock(9, "Campaign chapter 9"),
        ),
        item(
            "rug_charcoal",
            "Charcoal Rug",
            "A plain charcoal rug. Keeps the numbers warm.",
            "rug",
            "#3b3b40",
            default_unlock(),
        ),
        item(
            "rug_marbled",
            "Marble Runner",
            "A runner for the architect's floor.",
            "rug",
            "#8f9aa8",
            path_unlock("architect", "The Architect path"),
        ),
        item(
            "window_city",
            "City Window",
            "The skyline, always five minutes from closing.",
            "window",
            "#2e5d8f",
            default_unlock(),
        ),
        item(
            "window_blinds",
            "Shuttered Window",
            "Heavy blinds for the quiet desk.",
            "window",
            "#241f1c",
            contact_unlock("cipher_nowak", 3, "Cipher, Trust 3"),
        ),
        item(
            "light_amber",
            "Amber Desk Lamp",
            "Warm light for late sessions.",
            "lighting",
            "#c9a227",
            default_unlock(),
        ),
        item(
            "light_cyan",
            "Terminal Light",
            "Cyan strips that flicker with the feed.",
            "lighting",
            "#5dd6c8",
            path_unlock("signal", "The Signal path"),
        ),
    ]
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn decor() -> Vec<OfficeItem> {
    vec![
        item(
            "wall_first_print",
            "First Print Frame",
            "A framed copy of your first tape print.",
            "wall",
            "#c9a227",
            campaign_unlock(1, "Campaign chapter 1"),
        ),
        item(
            "wall_gazette_front",
            "Gazette Front Page",
            "A front page from your best week.",
            "wall",
            "#b9b9c4",
            achievement_unlock("title_vault_award", "Vault Awards week"),
        ),
        item(
            "wall_path_banner",
            "Path Banner",
            "The banner of your active skill path.",
            "wall",
            "#c9a227",
            path_unlock("architect", "Any path declared"),
        ),
        item(
            "wall_league_badge",
            "Division Badge",
            "Your current league division, framed.",
            "wall",
            "#c9a227",
            division_unlock("silver", "Reach Silver division or higher"),
        ),
        item(
            "floor_plant",
            "Office Fern",
            "A fern that survives even Hardcore markets.",
            "floor",
            "#3aa17e",
            default_unlock(),
        ),
        item(
            "floor_globe",
            "Market Globe",
            "A globe marked with every venue's opening hours.",
            "floor",
            "#2e5d8f",
            default_unlock(),
        ),
        item(
            "floor_case_stack",
            "Case Stack",
            "A stack of empty cases. Badges of past opens.",
            "floor",
            "#5a4432",
            campaign_unlock(3, "Campaign chapter 3"),
        ),
        item(
            "display_knife_stand",
            "Knife Stand",
            "A stand for the pull you never sold.",
            "display",
            "#2e5d8f",
            achievement_unlock("title_knife_night", "Knife Night achievement"),
        ),
        item(
            "display_trophy_flip",
            "First Flip Trophy",
            "A small trophy from the first dollar banked.",
            "display",
            "#c9a227",
            achievement_unlock("title_first_flip", "First Flip achievement"),
        ),
        item(
            "display_craft_case",
            "Craft Display Case",
            "Glass case for the four-of-a-kind.",
            "display",
            "#7fc4b4",
            achievement_unlock("title_sticker_artisan", "Sticker Artisan achievement"),
        ),
        item(
            "display_liquidation_plaque",
            "Liquidator Plaque",
            "A plaque from the first lot you picked.",
            "display",
            "#8b5a2b",
            achievement_unlock("title_liquidator", "Liquidator achievement"),
        ),
        item(
            "display_armory_medal",
            "Armory Medal",
            "A medal for a completed rotation.",
            "display",
            "#5dd6c8",
            achievement_unlock("title_armory_regular", "Armory Regular achievement"),
        ),
        item(
            "display_champion_cup",
            "Champion Cup",
            "The season cup. It gleams in any light.",
            "display",
            "#f5cf7e",
            achievement_unlock("title_vault_champion", "Vault Champion title"),
        ),
        item(
            "display_legacy_pedestal",
            "Legacy Pedestal",
            "A pedestal for your Legacy title.",
            "display",
            "#4a3f7a",
            achievement_unlock("title_vault_legend", "Vault Legend title"),
        ),
    ]
}
