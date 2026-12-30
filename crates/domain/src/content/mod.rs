//! Runtime view of the content data pack under `data/content/`.
//!
//! Parsers decode the seven JSON documents supplied by the caller (never
//! touching the filesystem). Typed models exist for the parts Task 4 consumes
//! (config anchors, contacts, titles); the full documents stay available as
//! raw [`serde_json::Value`] in [`ContentBundle::raw`] so later tasks can add
//! typed sections without re-reading files.

pub mod agent;
pub mod config;
pub mod contacts;
pub mod crafting_config;
pub mod provenance_config;
pub mod quests;
pub mod special_config;
pub mod vault_config;
pub mod venue_config;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::DomainError;

pub use agent::{
    AGENT_ARCHETYPES, AGENT_TEMPLATE_PLACEHOLDERS, AgentIdentityConfig, BANNED_IDENTITY_TOKENS,
    MIN_ARCHETYPE_LABELS, MIN_BIO_TEMPLATES, MIN_FIRST_NAME_PARTS, MIN_NAME_PREFIXES,
    MIN_NAME_SUFFIXES, MIN_SECOND_NAME_PARTS, MIN_TAGLINE_TEMPLATES, MIN_TRAIT_VOCABULARY,
};
pub use config::{
    ArmoryConfig, BotsConfig, CALENDAR_VENUE_IDS, CapitalTierConfig, ClockConfig,
    DEFAULT_POPULATION_BANDS, DifficultyProfile, FeeRules, FeeTier, FvmValuation, GameConfig,
    LeagueDivisionConfig, LeaguesConfig, LockerRules, LockerTemplate, LocksConfig,
    MAX_CALENDAR_MULTIPLIER_BPS, MAX_CALENDAR_MULTIPLIER_KEYS, MarketConfig,
    MarketMakerConfidencePenalty, MarketMakerConfig, ReferenceValuation, RiskCapsConfig,
    SessionConfig, SimulationAgentBusinessConfig, SimulationAgentModelsConfig,
    SimulationCalendarConfig, SimulationConfig, SimulationFundamentalsConfig,
    SimulationGameDemandConfig, SimulationLiquidityConfig, SimulationMarketEventsConfig,
    SimulationNewsDiffusionConfig, SimulationOrderProfileConfig, SimulationPopulationConfig,
    SimulationRealismConfig, SimulationRfqConfig, SimulationRivalryConfig,
    SimulationScenarioConfig, SimulationSchedulerConfig, SimulationStreamConfig,
    SimulationTelemetryConfig, SimulationVolatilityConfig, TRADE_HOLD_PROFILES,
    TapeImpactValuation, ValuationConfig, default_population_bands,
};
pub use contacts::{Contact, ContactAvatar, ContactsDoc, TrustLevel, UnlockCondition, UnlockRule};
pub use crafting_config::{
    ContainerCraftConfig, CraftingConfig, StickerCraftConfig, TradeUpConfig, UniquePricingConfig,
};
pub use provenance_config::ProvenanceConfig;
pub use quests::{
    ActMeta, CampaignMeta, ChapterMeta, ChoiceDef, ChoiceEffectDef, FlagDef,
    GENERIC_LOOT_MAX_EXPECTED_TOTAL_FVM_CENTS, GENERIC_LOOT_MAX_UNIT_FVM_CENTS,
    GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS, GENERIC_LOOT_MIN_UNIT_FVM_CENTS, LootSpec,
    ObjectiveDef, ObjectiveFilters, PathDef, Prerequisites, QuestDef, QuestsDoc, RewardDef,
    TrustPrerequisite,
};
pub use special_config::{CreditConfig, InsuranceConfig, InterbankConfig, PredictionsConfig};
pub use vault_config::{
    BoomsConfig, BuybackStepDownConfig, CategoryCapConfig, HouseTreasuryConfig, InitialStockConfig,
    IntakeQuotaConfig, IntakeStatesConfig, PromoConfig, VaultConfig, VaultIntakeConfig,
    VaultPricingConfig,
};
pub use venue_config::{
    LotHouseConfig, QuietDepthConfig, QuietDeskConfig, QuietExposureConfig, QuietLeakConfig,
    VenueFeesConfig,
};

/// File stems of the seven content documents.
pub const CONTENT_FILES: [&str; 7] = [
    "config",
    "contacts",
    "quests",
    "events",
    "office",
    "firms",
    "agent_identities",
];
/// Runtime content envelope schema version supported by this build.
pub const CONTENT_SCHEMA_VERSION: u32 = 1;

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
    /// Generated-agent name/brand/label/template/trait pools.
    pub agent_identities: AgentIdentityConfig,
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
    /// `quests`, `events`, `office`, `firms`, `agent_identities`).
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

/// Parses all seven content documents from raw JSON text keyed by file stem
/// (`config`, `contacts`, `quests`, `events`, `office`, `firms`,
/// `agent_identities`), without performing any I/O.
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

/// Parses all seven content documents from decoded JSON values keyed by file
/// stem (`config`, `contacts`, `quests`, `events`, `office`, `firms`,
/// `agent_identities`), without performing any I/O.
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
    let (schema_version, content_version) = validate_content_envelopes(&raw)?;
    validate_runtime_sections(&raw)?;

    let config_value = raw
        .get("config")
        .cloned()
        .ok_or_else(|| DomainError::Validation("missing content document `config.json`".into()))?;
    let config: GameConfig = serde_json::from_value(config_value)
        .map_err(|source| DomainError::Validation(format!("invalid `config.json`: {source}")))?;
    if config.schema_version != schema_version {
        return Err(DomainError::Validation(format!(
            "`config.json` schema_version {} does not match the content envelope version {schema_version}",
            config.schema_version
        )));
    }
    if config.content_version != content_version {
        return Err(DomainError::Validation(format!(
            "`config.json` content_version `{}` does not match the content envelope version `{content_version}`",
            config.content_version
        )));
    }
    config.validate()?;

    let agent_identities_value = raw.get("agent_identities").cloned().ok_or_else(|| {
        DomainError::Validation("missing content document `agent_identities.json`".into())
    })?;
    let agent_identities = agent::parse_agent_identities(&agent_identities_value)?;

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
    let mut quest_ids = BTreeSet::new();
    for quest in &quests.quests {
        if quest.id.trim().is_empty() {
            return Err(DomainError::Validation(
                "invalid `quests.json`: quest id must not be empty".to_string(),
            ));
        }
        if !quest_ids.insert(quest.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "invalid `quests.json`: duplicate quest id `{}`",
                quest.id
            )));
        }
    }

    let events = raw.get("events");
    let titles: Vec<Title> = match events.and_then(|doc| doc.get("titles")) {
        Some(value) => serde_json::from_value(value.clone()).map_err(|source| {
            DomainError::Validation(format!("invalid `events.json` titles: {source}"))
        })?,
        None => {
            return Err(DomainError::Validation(
                "invalid `events.json`: missing `titles` array".to_string(),
            ));
        }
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
        agent_identities,
        schema_version,
        content_version,
        counts,
        raw,
    })
}

fn validate_content_envelopes(raw: &BTreeMap<String, Value>) -> Result<(u32, String), DomainError> {
    let mut shared: Option<(u32, String)> = None;
    for stem in CONTENT_FILES {
        let Some(doc) = raw.get(stem).and_then(Value::as_object) else {
            return Err(DomainError::Validation(format!(
                "invalid `{stem}.json`: document must be a JSON object"
            )));
        };
        let schema_version = doc
            .get("schema_version")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "invalid `{stem}.json`: missing integer schema_version"
                ))
            })?;
        if schema_version != CONTENT_SCHEMA_VERSION {
            return Err(DomainError::Validation(format!(
                "invalid `{stem}.json`: unsupported content schema_version {schema_version} (expected {CONTENT_SCHEMA_VERSION})"
            )));
        }
        let content_version = doc
            .get("content_version")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "invalid `{stem}.json`: missing non-empty content_version"
                ))
            })?;
        if let Some((_, expected)) = &shared {
            if expected != content_version {
                return Err(DomainError::Validation(format!(
                    "invalid `{stem}.json`: content_version `{content_version}` does not match `{expected}`"
                )));
            }
        } else {
            shared = Some((schema_version, content_version.to_string()));
        }
    }
    shared.ok_or_else(|| DomainError::Validation("content packet has no documents".to_string()))
}

/// Structural checks for the raw documents consumed by the engine at runtime
/// (events/firms/office hydration and quests). The full semantic validator
/// lives in the importer; this lightweight pass rejects corrupted or
/// severely incomplete content before the server starts serving.
fn validate_runtime_sections(raw: &BTreeMap<String, Value>) -> Result<(), DomainError> {
    let require_array = |stem: &str, key: &str| -> Result<(), DomainError> {
        let doc = raw.get(stem);
        let value = doc.and_then(|doc| doc.get(key));
        if !value.is_some_and(Value::is_array) {
            return Err(DomainError::Validation(format!(
                "invalid `{stem}.json`: missing `{key}` array"
            )));
        }
        Ok(())
    };
    let require_nonempty_array = |stem: &str, key: &str| -> Result<(), DomainError> {
        let doc = raw.get(stem);
        let value = doc.and_then(|doc| doc.get(key));
        if value.and_then(Value::as_array).is_none_or(Vec::is_empty) {
            return Err(DomainError::Validation(format!(
                "invalid `{stem}.json`: `{key}` array must be present and non-empty"
            )));
        }
        Ok(())
    };
    let require_object = |stem: &str, key: &str| -> Result<(), DomainError> {
        let doc = raw.get(stem);
        let value = doc.and_then(|doc| doc.get(key));
        if !value.is_some_and(Value::is_object) {
            return Err(DomainError::Validation(format!(
                "invalid `{stem}.json`: missing `{key}` object"
            )));
        }
        Ok(())
    };

    require_nonempty_array("quests", "quests")?;
    require_array("quests", "paths")?;
    require_array("quests", "flags")?;
    require_object("quests", "campaign")?;

    for key in [
        "world_events",
        "flash_events",
        "macro_events",
        "promo_campaigns",
        "boom_events",
        "rumors",
        "titles",
        "predictions",
        "rival_challenges",
    ] {
        require_nonempty_array("events", key)?;
    }
    require_object("events", "news")?;
    let news = raw.get("events").and_then(|doc| doc.get("news"));
    if news
        .and_then(|news| news.get("channels"))
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty)
    {
        return Err(DomainError::Validation(
            "invalid `events.json`: `news.channels` must be present and non-empty".to_string(),
        ));
    }

    require_object("office", "slots")?;
    require_nonempty_array("office", "themes")?;
    require_nonempty_array("office", "furniture")?;
    require_nonempty_array("office", "decor")?;
    require_object("office", "default_office")?;
    require_object("office", "guestbook")?;

    for key in [
        "archetypes",
        "firms",
        "rival_pools",
        "analysts",
        "league_divisions",
        "newsroom_authors",
    ] {
        require_nonempty_array("firms", key)?;
    }
    require_object("firms", "voices")?;
    require_object("firms", "external_flows")?;
    Ok(())
}

fn array_len(doc: Option<&Value>, key: &str) -> usize {
    doc.and_then(|value| value.get(key))
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}
