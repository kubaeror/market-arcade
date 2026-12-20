//! Runtime view of the content data pack under `data/content/`.
//!
//! The loader reads the six JSON files once at startup. Typed models exist
//! for the parts Task 4 consumes (config anchors, contacts, titles); the full
//! documents stay available as raw [`serde_json::Value`] in
//! [`ContentBundle::raw`] so later tasks can add typed sections without
//! re-reading files.

pub mod config;
pub mod contacts;

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::DomainError;

pub use config::{
    ClockConfig, DifficultyProfile, FeeRules, FeeTier, GameConfig, LockerRules, LockerTemplate,
    LocksConfig, SessionConfig,
};
pub use contacts::{Contact, ContactAvatar, ContactsDoc, TrustLevel, UnlockCondition, UnlockRule};

/// File stems of the six content documents.
pub const CONTENT_FILES: [&str; 6] = ["config", "contacts", "quests", "events", "office", "firms"];

/// One title/achievement definition from `events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    /// Stable title id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Description shown in the UI.
    #[serde(default)]
    pub description: String,
    /// Title kind (`achievement`, `path_title`, `campaign`, `league`, …).
    #[serde(default)]
    pub kind: String,
}

/// Counts of content entities exposed by `/api/bootstrap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ContentCounts {
    /// Number of contacts.
    pub contacts: usize,
    /// Number of quest definitions.
    pub quests: usize,
    /// Number of title/achievement definitions.
    pub titles: usize,
    /// Number of world event templates.
    pub world_events: usize,
    /// Number of flash event templates.
    pub flash_events: usize,
    /// Number of macro event templates.
    pub macro_events: usize,
    /// Number of prediction market templates.
    pub predictions: usize,
    /// Number of rival challenge templates.
    pub rival_challenges: usize,
    /// Number of named firms.
    pub firms: usize,
    /// Number of cosmetic office items (furniture + decor).
    pub office_items: usize,
}

/// Loaded content data pack.
#[derive(Debug, Clone)]
pub struct ContentBundle {
    /// Typed config anchors used by Task 4.
    pub config: GameConfig,
    /// Typed contacts.
    pub contacts: Vec<Contact>,
    /// Title/achievement definitions.
    pub titles: Vec<Title>,
    /// Content schema version (shared envelope).
    pub schema_version: u32,
    /// Content semantic version (shared envelope).
    pub content_version: String,
    /// Entity counts for bootstrap.
    pub counts: ContentCounts,
    raw: BTreeMap<String, Value>,
}

impl ContentBundle {
    /// Raw JSON document for one content file stem (`config`, `contacts`,
    /// `quests`, `events`, `office`, `firms`).
    #[must_use]
    pub fn raw(&self, stem: &str) -> Option<&Value> {
        self.raw.get(stem)
    }

    /// Looks up a contact by id.
    #[must_use]
    pub fn contact(&self, id: &str) -> Option<&Contact> {
        self.contacts.iter().find(|contact| contact.id == id)
    }

    /// Looks up a title definition by id.
    #[must_use]
    pub fn title(&self, id: &str) -> Option<&Title> {
        self.titles.iter().find(|title| title.id == id)
    }
}

/// Loads all six content documents from `dir` (`data/content/`).
///
/// # Errors
///
/// Returns [`DomainError::Load`] when a file is missing or malformed, or when
/// a typed section does not match its schema.
pub fn load_content(dir: &Path) -> Result<ContentBundle, DomainError> {
    let mut raw = BTreeMap::new();
    for stem in CONTENT_FILES {
        let path = dir.join(format!("{stem}.json"));
        let value = read_json(&path)?;
        raw.insert(stem.to_string(), value);
    }

    let config_value = raw
        .get("config")
        .cloned()
        .ok_or_else(|| DomainError::Load {
            path: dir.join("config.json").display().to_string(),
            message: "missing config document".to_string(),
        })?;
    let config: GameConfig =
        serde_json::from_value(config_value).map_err(|source| DomainError::Load {
            path: dir.join("config.json").display().to_string(),
            message: source.to_string(),
        })?;
    config.validate()?;

    let contacts_value = raw
        .get("contacts")
        .cloned()
        .ok_or_else(|| DomainError::Load {
            path: dir.join("contacts.json").display().to_string(),
            message: "missing contacts document".to_string(),
        })?;
    let contacts_doc: ContactsDoc =
        serde_json::from_value(contacts_value).map_err(|source| DomainError::Load {
            path: dir.join("contacts.json").display().to_string(),
            message: source.to_string(),
        })?;
    for contact in &contacts_doc.contacts {
        contact.contact_id()?;
    }

    let events = raw.get("events");
    let titles: Vec<Title> = match events.and_then(|doc| doc.get("titles")) {
        Some(value) => {
            serde_json::from_value(value.clone()).map_err(|source| DomainError::Load {
                path: dir.join("events.json").display().to_string(),
                message: source.to_string(),
            })?
        }
        None => Vec::new(),
    };

    let counts = ContentCounts {
        contacts: contacts_doc.contacts.len(),
        quests: array_len(raw.get("quests"), "quests"),
        titles: titles.len(),
        world_events: array_len(events, "world_events"),
        flash_events: array_len(events, "flash_events"),
        macro_events: array_len(events, "macro_events"),
        predictions: array_len(events, "predictions"),
        rival_challenges: array_len(events, "rival_challenges"),
        firms: array_len(raw.get("firms"), "firms"),
        office_items: array_len(raw.get("office"), "furniture")
            + array_len(raw.get("office"), "decor"),
    };

    Ok(ContentBundle {
        config,
        contacts: contacts_doc.contacts,
        titles,
        schema_version: contacts_doc.schema_version,
        content_version: contacts_doc.content_version,
        counts,
        raw,
    })
}

fn read_json(path: &Path) -> Result<Value, DomainError> {
    let text = std::fs::read_to_string(path).map_err(|source| DomainError::Load {
        path: path.display().to_string(),
        message: source.to_string(),
    })?;
    serde_json::from_str(&text).map_err(|source| DomainError::Load {
        path: path.display().to_string(),
        message: source.to_string(),
    })
}

fn array_len(doc: Option<&Value>, key: &str) -> usize {
    doc.and_then(|value| value.get(key))
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}
