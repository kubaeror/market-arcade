//! `data/content/office.json` — cosmetic office catalog: themes, furniture,
//! decor, slot layout, the default set and guestbook templates.
//!
//! The office is pure cosmetic flavor: no economic, MIB, league or valuation
//! effects (asserted by the `economic_effect` field and validated by docs).

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

/// Office payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Office {
    pub note: String,
    /// Explicit contract: the office never affects the economy.
    pub economic_effect: String,
    pub slots: OfficeSlots,
    pub themes: Vec<OfficeTheme>,
    pub furniture: Vec<OfficeItem>,
    pub decor: Vec<OfficeItem>,
    pub default_office: DefaultOffice,
    pub guestbook: Guestbook,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeSlots {
    pub display: u8,
    pub wall: u8,
    pub desk_floor: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeTheme {
    pub id: String,
    pub name: String,
    pub description: String,
    pub wall: WallSpec,
    pub floor: FloorSpec,
    pub unlocked_by: UnlockRule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallSpec {
    pub style: String,
    pub primary: String,
    pub accent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorSpec {
    pub style: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeItem {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Furniture slots: `desk`, `chair`, `shelf`, `rug`, `window`, `lighting`;
    /// decor slots: `wall`, `floor`, `display`.
    pub slot: String,
    pub color: String,
    pub unlocked_by: UnlockRule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnlockRule {
    /// Unlock kind: one of `default`, `path`, `achievement`, `division`,
    /// `award`, `campaign_chapter`, `contact_trust`.
    pub kind: String,
    /// Path id, title id, division id or contact id depending on kind;
    /// for `campaign_chapter` the chapter number is stored as a string.
    pub reference: Option<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultOffice {
    pub theme: String,
    pub furniture: Vec<String>,
    pub decor: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guestbook {
    pub comment_templates: Vec<CommentTemplate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommentTemplate {
    pub id: String,
    pub template: String,
    pub tone: String,
}

/// Builds the committed office content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Office> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Office {
            note: "Cosmetic HQ personalization. Items placed in the office remain your inventory; selling an exhibited item empties its slot. Unlocks are cosmetic-only and never gate mechanics.".to_owned(),
            economic_effect: "none".to_owned(),
            slots: OfficeSlots {
                display: 12,
                wall: 4,
                desk_floor: 4,
            },
            themes: themes(),
            furniture: furniture(),
            decor: decor(),
            default_office: DefaultOffice {
                theme: "theme_default".to_owned(),
                furniture: vec![
                    "desk_steel".to_owned(),
                    "chair_leather".to_owned(),
                    "shelf_pine".to_owned(),
                    "rug_charcoal".to_owned(),
                    "window_city".to_owned(),
                    "light_amber".to_owned(),
                ],
                decor: vec!["wall_first_print".to_owned(), "floor_plant".to_owned()],
            },
            guestbook: Guestbook {
                comment_templates: vec![
                    comment("guest_wall", "Nice {category} wall. The {item} is doing the talking.", "friendly"),
                    comment("guest_vault", "That {item} belongs in a vault. Oh wait.", "dry"),
                    comment("guest_craft", "Four slots of {sticker}. Respect.", "collector"),
                    comment("guest_lot", "I saw the lot this came from. Smart buy.", "rival"),
                    comment("guest_masterwork", "A Masterwork on the wall and you still trade like that?", "rival"),
                    comment("guest_cozy", "Cozy desk. Needs more {category}.", "friendly"),
                    comment("guest_league", "Your division badge looks better here than mine does.", "rival"),
                    comment("guest_hype", "The chat would love this office. Can I clip it?", "streamer"),
                ],
            },
        },
    }
}

fn comment(id: &str, template: &str, tone: &str) -> CommentTemplate {
    CommentTemplate {
        id: id.to_owned(),
        template: template.to_owned(),
        tone: tone.to_owned(),
    }
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn themes() -> Vec<OfficeTheme> {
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
fn furniture() -> Vec<OfficeItem> {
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
fn decor() -> Vec<OfficeItem> {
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

fn item(
    id: &str,
    name: &str,
    description: &str,
    slot: &str,
    color: &str,
    unlocked_by: UnlockRule,
) -> OfficeItem {
    OfficeItem {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        slot: slot.to_owned(),
        color: color.to_owned(),
        unlocked_by,
    }
}

fn default_unlock() -> UnlockRule {
    UnlockRule {
        kind: "default".to_owned(),
        reference: None,
        description: "Available to every profile from the start.".to_owned(),
    }
}

fn path_unlock(path: &str, description: &str) -> UnlockRule {
    UnlockRule {
        kind: "path".to_owned(),
        reference: Some(path.to_owned()),
        description: description.to_owned(),
    }
}

fn achievement_unlock(title_id: &str, description: &str) -> UnlockRule {
    UnlockRule {
        kind: "achievement".to_owned(),
        reference: Some(title_id.to_owned()),
        description: description.to_owned(),
    }
}

fn division_unlock(division: &str, description: &str) -> UnlockRule {
    UnlockRule {
        kind: "division".to_owned(),
        reference: Some(division.to_owned()),
        description: description.to_owned(),
    }
}

fn campaign_unlock(chapter: u8, description: &str) -> UnlockRule {
    UnlockRule {
        kind: "campaign_chapter".to_owned(),
        reference: Some(chapter.to_string()),
        description: description.to_owned(),
    }
}

fn contact_unlock(contact: &str, trust: u8, description: &str) -> UnlockRule {
    UnlockRule {
        kind: "contact_trust".to_owned(),
        reference: Some(format!("{contact}:{trust}")),
        description: description.to_owned(),
    }
}

/// Serializes the office envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("office serialize")
}
