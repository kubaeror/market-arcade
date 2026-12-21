//! `data/content/events.json` — world calendar, flash and macro event
//! templates, newsroom/Gazette/wire templates, rumors, titles/achievements,
//! prediction market templates and rival challenge templates.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope, Param,
};

mod events_meta;
mod events_news;
mod events_world;

fn p(text: &str) -> Param {
    Param::text(text)
}

/// Events payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Events {
    pub note: String,
    pub world_events: Vec<WorldEvent>,
    pub flash_events: Vec<FlashEvent>,
    pub macro_events: Vec<MacroEvent>,
    pub news: NewsContent,
    pub rumors: Vec<Rumor>,
    pub titles: Vec<Title>,
    pub predictions: Vec<PredictionTemplate>,
    pub rival_challenges: Vec<RivalChallenge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldEvent {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    /// Recurrence period in game days (0 = one-off/anchored).
    pub period_days: u64,
    /// Offset of the first occurrence in game days.
    pub offset_days: u64,
    /// Duration of the event window in game ms.
    pub duration_ms: u64,
    pub weight_bps: u64,
    /// Influence channels: supply, demand, attention, capital, volatility, info.
    pub channels: Vec<String>,
    pub params: BTreeMap<String, Param>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashEvent {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub duration_range_ms: Vec<u64>,
    pub cooldown_ms: u64,
    pub weight_bps: u64,
    /// Regimes that make this event more likely (empty = any).
    pub favored_regimes: Vec<String>,
    pub channels: Vec<String>,
    pub params: BTreeMap<String, Param>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacroEvent {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub duration_range_ms: Vec<u64>,
    pub channels: Vec<String>,
    pub params: BTreeMap<String, Param>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsContent {
    pub channels: Vec<NewsChannel>,
    pub wire_templates: Vec<WireTemplate>,
    pub headline_templates: Vec<HeadlineTemplate>,
    pub gazette_sections: Vec<GazetteSection>,
    pub placeholder_vocabulary: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsChannel {
    pub id: String,
    pub name: String,
    pub cadence: String,
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireTemplate {
    pub id: String,
    pub channel: String,
    /// The event kind or trigger action this template renders for.
    pub trigger: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadlineTemplate {
    pub id: String,
    pub section: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GazetteSection {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rumor {
    pub id: String,
    pub topic: String,
    pub description: String,
    pub credibility_tiers: Vec<CredibilityTier>,
    pub headline_templates: Vec<String>,
    pub confirm_event: String,
    pub deny_event: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredibilityTier {
    pub tier: String,
    pub weight_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Title {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub condition_hint: String,
    pub reward_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredictionTemplate {
    pub id: String,
    pub category: String,
    pub question_template: String,
    /// Resolver function reading world state at `resolve_at`; the fixed
    /// vocabulary is documented in docs/CONTENT.md.
    pub resolve_kind: String,
    pub resolve_params: BTreeMap<String, Param>,
    pub close_before_resolve_ms: u64,
    pub duration_range_days: Vec<u8>,
    pub rules: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalChallenge {
    pub id: String,
    pub name: String,
    pub description: String,
    pub duration_days: u8,
    pub objective: RivalObjective,
    /// "house" or a contact id funding the prize.
    pub sponsor: String,
    pub rewards: Vec<RivalReward>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalObjective {
    pub kind: String,
    pub count: u64,
    pub min_value_cents: Option<i64>,
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalReward {
    pub kind: String,
    pub wallet: Option<String>,
    pub amount_cents: Option<i64>,
    pub title_id: Option<String>,
    pub note: Option<String>,
}

/// Builds the committed events content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Events> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Events {
            note: "Event, news, title, prediction and rival templates. All text is plain English with {placeholders} rendered from real world numbers by the Task 9 newsroom. Scheduled world events run on the game calendar; flash and macro events are scheduled by the deterministic event director.".to_owned(),
            world_events: events_world::world_events(),
            flash_events: events_world::flash_events(),
            macro_events: events_world::macro_events(),
            news: events_news::news_content(),
            rumors: events_news::rumors(),
            titles: events_meta::titles(),
            predictions: events_meta::prediction_templates(),
            rival_challenges: events_meta::rival_challenges(),
        },
    }
}


/// Serializes the events envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("events serialize")
}
