//! `data/content/office.json` — cosmetic office catalog: themes, furniture,
//! decor, slot layout, the default set and guestbook templates.
//!
//! The office is pure cosmetic flavor: no economic, MIB, league or valuation
//! effects (asserted by the `economic_effect` field and validated by docs).

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

mod catalog;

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
            themes: catalog::themes(),
            furniture: catalog::furniture(),
            decor: catalog::decor(),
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
