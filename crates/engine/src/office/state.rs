//! Serializable office catalog and per-profile office state.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Maximum guestbook notes retained per office.
pub const MAX_OFFICE_NOTES: usize = 20;

/// Unlock rule copied from `office.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeUnlock {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub reference: Option<String>,
    #[serde(default)]
    pub description: String,
}

/// Office theme definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeTheme {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub wall: serde_json::Value,
    #[serde(default)]
    pub floor: serde_json::Value,
    #[serde(default, rename = "unlocked_by")]
    pub unlock: OfficeUnlock,
}

/// Furniture/decor catalog item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeItem {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub slot: String,
    #[serde(default)]
    pub color: String,
    #[serde(default, rename = "unlocked_by")]
    pub unlock: OfficeUnlock,
}

/// Guestbook template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeGuestTemplate {
    pub id: String,
    pub template: String,
    #[serde(default)]
    pub tone: String,
}

/// Office catalog parsed from `office.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeCatalog {
    #[serde(default)]
    pub slots: OfficeSlots,
    #[serde(default)]
    pub themes: Vec<OfficeTheme>,
    #[serde(default)]
    pub furniture: Vec<OfficeItem>,
    #[serde(default)]
    pub decor: Vec<OfficeItem>,
    #[serde(default)]
    pub default_theme: String,
    #[serde(default)]
    pub default_furniture: Vec<String>,
    #[serde(default)]
    pub default_decor: Vec<String>,
    #[serde(default)]
    pub guestbook_templates: Vec<OfficeGuestTemplate>,
}

/// Slot capacities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeSlots {
    #[serde(default = "default_display")]
    pub display: usize,
    #[serde(default = "default_wall")]
    pub wall: usize,
    #[serde(default = "default_floor")]
    pub desk_floor: usize,
}

const fn default_display() -> usize {
    12
}
const fn default_wall() -> usize {
    4
}
const fn default_floor() -> usize {
    4
}

impl Default for OfficeSlots {
    fn default() -> Self {
        Self {
            display: default_display(),
            wall: default_wall(),
            desk_floor: default_floor(),
        }
    }
}

/// One displayed inventory item (does not lock or alter ownership).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeDisplayItem {
    /// `instance` or `stack`.
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub sku: String,
}

/// Validated office layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeLayout {
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub furniture: BTreeMap<String, String>,
    #[serde(default)]
    pub wall: Vec<Option<String>>,
    #[serde(default)]
    pub floor: Vec<Option<String>>,
    #[serde(default)]
    pub trophies: Vec<Option<String>>,
    #[serde(default)]
    pub display: Vec<Option<OfficeDisplayItem>>,
}

/// One generated guestbook note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeGuestNote {
    pub id: u64,
    pub author_id: String,
    pub author_name: String,
    pub author_kind: String,
    pub tone: String,
    pub text: String,
    pub at_ms: i64,
    #[serde(default)]
    pub template_id: String,
}

/// Per-profile office persistence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProfileOffice {
    #[serde(default)]
    pub layout: OfficeLayout,
    #[serde(default)]
    pub guestbook: Vec<OfficeGuestNote>,
    #[serde(default)]
    pub visits: u64,
    #[serde(default)]
    pub last_refresh_ms: i64,
}

/// All office state stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeState {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub catalog: OfficeCatalog,
    #[serde(default)]
    pub offices: BTreeMap<String, ProfileOffice>,
    #[serde(default = "one")]
    pub next_note_serial: u64,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
}

const fn one() -> u64 {
    1
}

/// Layout update request (PUT `/api/office/layout`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfficeLayoutRequest {
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub furniture: BTreeMap<String, String>,
    #[serde(default)]
    pub wall: Vec<Option<String>>,
    #[serde(default)]
    pub floor: Vec<Option<String>>,
    #[serde(default)]
    pub trophies: Vec<Option<String>>,
    #[serde(default)]
    pub display: Vec<Option<OfficeDisplayItem>>,
}
