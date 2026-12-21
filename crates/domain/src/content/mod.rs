//! Runtime view of the content data pack under `data/content/`.
//!
//! Parsers decode the six JSON documents supplied by the caller (never
//! touching the filesystem). Typed models exist for the parts Task 4 consumes
//! (config anchors, contacts, titles); the full documents stay available as
//! raw [`serde_json::Value`] in [`ContentBundle::raw`] so later tasks can add
//! typed sections without re-reading files.

pub mod config;
pub mod contacts;
pub mod crafting_config;
pub mod provenance_config;
pub mod quests;
pub mod special_config;
pub mod vault_config;
pub mod venue_config;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::DomainError;

pub use config::{
    ArmoryConfig, BotsConfig, CapitalTierConfig, ClockConfig, DifficultyProfile, FeeRules, FeeTier,
    FvmValuation, GameConfig, LeagueDivisionConfig, LeaguesConfig, LockerRules, LockerTemplate,
    LocksConfig, MarketConfig, ReferenceValuation, RiskCapsConfig, SessionConfig,
    TapeImpactValuation, ValuationConfig,
};
pub use contacts::{Contact, ContactAvatar, ContactsDoc, TrustLevel, UnlockCondition, UnlockRule};
pub use crafting_config::{
    ContainerCraftConfig, CraftingConfig, StickerCraftConfig, TradeUpConfig, UniquePricingConfig,
};
pub use provenance_config::ProvenanceConfig;
pub use quests::{
    ActMeta, CampaignMeta, ChapterMeta, ChoiceDef, ChoiceEffectDef, FlagDef, LootSpec,
    ObjectiveDef, ObjectiveFilters, PathDef, Prerequisites, QuestDef, QuestsDoc, RewardDef,
    TrustPrerequisite,
};
pub use special_config::{CreditConfig, PredictionsConfig};
pub use vault_config::{
    BoomsConfig, BuybackStepDownConfig, CategoryCapConfig, HouseTreasuryConfig, InitialStockConfig,
    IntakeQuotaConfig, IntakeStatesConfig, PromoConfig, VaultConfig, VaultIntakeConfig,
    VaultPricingConfig,
};
pub use venue_config::{
    LotHouseConfig, QuietDepthConfig, QuietDeskConfig, QuietExposureConfig, QuietLeakConfig,
    VenueFeesConfig,
};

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
    /// Typed quests, paths, flags and campaign metadata (Task 8).
    pub quests: QuestsDoc,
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

    /// Looks up a quest definition by id.
    #[must_use]
    pub fn quest(&self, id: &str) -> Option<&QuestDef> {
        self.quests.quest(id)
    }
}

/// Parses all six content documents from raw JSON text keyed by file stem
/// (`config`, `contacts`, `quests`, `events`, `office`, `firms`), without
/// performing any I/O.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when a document is missing, malformed
/// or does not match its schema.
pub fn parse_content(
    json_by_stem: &BTreeMap<String, String>,
) -> Result<ContentBundle, DomainError> {
    let mut raw = BTreeMap::new();
    for stem in CONTENT_FILES {
        let text = json_by_stem.get(stem).ok_or_else(|| {
            DomainError::Validation(format!("missing content document `{stem}.json`"))
        })?;
        let value: Value = serde_json::from_str(text).map_err(|source| {
            DomainError::Validation(format!("invalid `{stem}.json`: {source}"))
        })?;
        raw.insert(stem.to_string(), value);
    }
    content_from_raw(raw)
}

/// Parses all six content documents from decoded JSON values keyed by file
/// stem (`config`, `contacts`, `quests`, `events`, `office`, `firms`), without
/// performing any I/O.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when a document is missing or does not
/// match its schema.
pub fn parse_content_values(
    values: &BTreeMap<String, Value>,
) -> Result<ContentBundle, DomainError> {
    let mut raw = BTreeMap::new();
    for stem in CONTENT_FILES {
        let value = values.get(stem).cloned().ok_or_else(|| {
            DomainError::Validation(format!("missing content document `{stem}.json`"))
        })?;
        raw.insert(stem.to_string(), value);
    }
    content_from_raw(raw)
}

fn content_from_raw(raw: BTreeMap<String, Value>) -> Result<ContentBundle, DomainError> {
    let config_value = raw
        .get("config")
        .cloned()
        .ok_or_else(|| DomainError::Validation("missing content document `config.json`".into()))?;
    let config: GameConfig = serde_json::from_value(config_value)
        .map_err(|source| DomainError::Validation(format!("invalid `config.json`: {source}")))?;
    config.validate()?;

    let contacts_value = raw.get("contacts").cloned().ok_or_else(|| {
        DomainError::Validation("missing content document `contacts.json`".into())
    })?;
    let contacts_doc: ContactsDoc = serde_json::from_value(contacts_value)
        .map_err(|source| DomainError::Validation(format!("invalid `contacts.json`: {source}")))?;
    for contact in &contacts_doc.contacts {
        contact.contact_id()?;
    }

    let quests_value = raw
        .get("quests")
        .cloned()
        .ok_or_else(|| DomainError::Validation("missing content document `quests.json`".into()))?;
    let quests: QuestsDoc = serde_json::from_value(quests_value)
        .map_err(|source| DomainError::Validation(format!("invalid `quests.json`: {source}")))?;

    let events = raw.get("events");
    let titles: Vec<Title> = match events.and_then(|doc| doc.get("titles")) {
        Some(value) => serde_json::from_value(value.clone()).map_err(|source| {
            DomainError::Validation(format!("invalid `events.json` titles: {source}"))
        })?,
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
        quests,
        schema_version: contacts_doc.schema_version,
        content_version: contacts_doc.content_version,
        counts,
        raw,
    })
}

fn array_len(doc: Option<&Value>, key: &str) -> usize {
    doc.and_then(|value| value.get(key))
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}
