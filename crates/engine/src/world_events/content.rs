//! Typed views over the committed Task 3 content files (`events.json` and
//! `firms.json`) used by the world director, newsroom, rivals, analyst desk
//! and leagues. Unknown fields are ignored; every collection has a serde
//! default so legacy snapshots hydrate cleanly.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Parsed `events.json` subset (world/flash/macro events, newsroom templates,
/// rumors and rival challenge templates; titles live in progression content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EventsContent {
    #[serde(default)]
    pub world_events: Vec<WorldEventTemplate>,
    #[serde(default)]
    pub flash_events: Vec<FlashEventTemplate>,
    #[serde(default)]
    pub macro_events: Vec<MacroEventTemplate>,
    #[serde(default)]
    pub promo_campaigns: Vec<PromoCampaignTemplate>,
    #[serde(default)]
    pub boom_events: Vec<BoomEventTemplate>,
    #[serde(default)]
    pub news: NewsContent,
    #[serde(default)]
    pub rumors: Vec<RumorTemplate>,
    #[serde(default)]
    pub rival_challenges: Vec<RivalChallengeTemplate>,
}

impl EventsContent {
    #[must_use]
    pub fn world(&self, id: &str) -> Option<&WorldEventTemplate> {
        self.world_events.iter().find(|t| t.id == id)
    }
    #[must_use]
    pub fn flash(&self, id: &str) -> Option<&FlashEventTemplate> {
        self.flash_events.iter().find(|t| t.id == id)
    }
    #[must_use]
    pub fn flash_by_kind(&self, kind: &str) -> Option<&FlashEventTemplate> {
        self.flash_events.iter().find(|t| t.kind == kind)
    }
    #[must_use]
    pub fn macro_event(&self, id: &str) -> Option<&MacroEventTemplate> {
        self.macro_events.iter().find(|t| t.id == id)
    }
    #[must_use]
    pub fn macro_by_kind(&self, kind: &str) -> Option<&MacroEventTemplate> {
        self.macro_events.iter().find(|t| t.kind == kind)
    }
    #[must_use]
    pub fn promo_campaign(&self, id: &str) -> Option<&PromoCampaignTemplate> {
        self.promo_campaigns
            .iter()
            .find(|template| template.id == id)
    }
    #[must_use]
    pub fn promo_campaign_by_kind(&self, kind: &str) -> Option<&PromoCampaignTemplate> {
        self.promo_campaigns
            .iter()
            .find(|template| template.kind == kind)
    }
    #[must_use]
    pub fn boom_event(&self, id: &str) -> Option<&BoomEventTemplate> {
        self.boom_events.iter().find(|template| template.id == id)
    }
    #[must_use]
    pub fn boom_by_kind(&self, kind: &str) -> Option<&BoomEventTemplate> {
        self.boom_events
            .iter()
            .find(|template| template.kind == kind)
    }
    #[must_use]
    pub fn rumor_template(&self, id: &str) -> Option<&RumorTemplate> {
        self.rumors.iter().find(|t| t.id == id)
    }
    #[must_use]
    pub fn challenge_template(&self, id: &str) -> Option<&RivalChallengeTemplate> {
        self.rival_challenges.iter().find(|t| t.id == id)
    }
    #[must_use]
    pub fn render_wire_template(&self, trigger: &str, channel: &str) -> Option<&str> {
        self.news
            .wire_templates
            .iter()
            .find(|t| t.trigger == trigger && t.channel == channel)
            .map(|t| t.template.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorldEventTemplate {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub period_days: i64,
    #[serde(default)]
    pub offset_days: i64,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub weight_bps: i64,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FlashEventTemplate {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub duration_range_ms: Vec<i64>,
    #[serde(default)]
    pub cooldown_ms: i64,
    #[serde(default)]
    pub weight_bps: i64,
    #[serde(default)]
    pub favored_regimes: Vec<String>,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub params: Value,
}

/// Storefront hero campaign template parsed from `events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PromoCampaignTemplate {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub eyebrow: String,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub cta_label: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub min_price_cents: Option<i64>,
    #[serde(default)]
    pub max_price_cents: Option<i64>,
    #[serde(default)]
    pub discount_range_bps: Vec<u64>,
    #[serde(default)]
    pub duration_range_ms: Vec<u64>,
    #[serde(default)]
    pub featured_skus_range: Vec<u64>,
    #[serde(default)]
    pub weight_bps: u64,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub gradient: String,
    #[serde(default)]
    pub banner_art: String,
    #[serde(default)]
    pub boom_kinds: Vec<String>,
    #[serde(default)]
    pub sort: String,
}

/// Category/collection boom or bust template parsed from `events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomEventTemplate {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub target_mode: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub duration_range_ms: Vec<i64>,
    #[serde(default)]
    pub cooldown_ms: i64,
    #[serde(default)]
    pub weight_bps: i64,
    #[serde(default)]
    pub favored_regimes: Vec<String>,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub reference_rise_bps: i64,
    #[serde(default)]
    pub demand_rise_bps: i64,
    #[serde(default)]
    pub attention_bps: i64,
    #[serde(default)]
    pub supply_wave_qty: u64,
    #[serde(default)]
    pub promo_campaign_kinds: Vec<String>,
    #[serde(default)]
    pub is_bust: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MacroEventTemplate {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub duration_range_ms: Vec<i64>,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewsContent {
    #[serde(default)]
    pub channels: Vec<NewsChannel>,
    #[serde(default)]
    pub wire_templates: Vec<WireTemplate>,
    #[serde(default)]
    pub headline_templates: Vec<HeadlineTemplate>,
    #[serde(default)]
    pub gazette_sections: Vec<GazetteSection>,
    #[serde(default)]
    pub placeholder_vocabulary: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewsChannel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cadence: String,
    #[serde(default)]
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WireTemplate {
    pub id: String,
    pub channel: String,
    pub trigger: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HeadlineTemplate {
    pub id: String,
    pub section: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteSection {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RumorTemplate {
    pub id: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub credibility_tiers: Vec<CredibilityTier>,
    #[serde(default)]
    pub headline_templates: Vec<String>,
    #[serde(default)]
    pub confirm_event: String,
    #[serde(default)]
    pub deny_event: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CredibilityTier {
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub weight_bps: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalChallengeTemplate {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub duration_days: i64,
    #[serde(default)]
    pub objective: ChallengeObjective,
    #[serde(default)]
    pub sponsor: String,
    #[serde(default)]
    pub rewards: Vec<ChallengeReward>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChallengeObjective {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub min_value_cents: Option<i64>,
    #[serde(default)]
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChallengeReward {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub amount_cents: Option<i64>,
    #[serde(default)]
    pub title_id: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Parsed `firms.json` subset (firms, rival pools, analysts, division
/// display metadata, newsroom authors, wire voices and external flow rules).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FirmsContent {
    #[serde(default)]
    pub archetypes: Vec<ArchetypeDef>,
    #[serde(default)]
    pub firms: Vec<FirmProfile>,
    #[serde(default)]
    pub rival_pools: Vec<RivalPool>,
    #[serde(default)]
    pub analysts: Vec<AnalystPersona>,
    #[serde(default)]
    pub league_divisions: Vec<LeagueDivisionMeta>,
    #[serde(default)]
    pub newsroom_authors: Vec<NewsroomAuthor>,
    #[serde(default)]
    pub voices: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub external_flows: BTreeMap<String, Vec<ExternalFlowRule>>,
}

impl FirmsContent {
    #[must_use]
    pub fn firm(&self, id: &str) -> Option<&FirmProfile> {
        self.firms.iter().find(|firm| firm.id == id)
    }
    #[must_use]
    pub fn pool(&self, path: &str, tier: u8) -> Option<&RivalPool> {
        self.rival_pools
            .iter()
            .find(|pool| pool.path == path && pool.tier == tier)
    }
    #[must_use]
    pub fn author_for(&self, desk: &str) -> Option<&NewsroomAuthor> {
        self.newsroom_authors
            .iter()
            .find(|author| author.desk == desk || author.id == desk)
            .or_else(|| self.newsroom_authors.first())
    }
    #[must_use]
    pub fn division_meta(&self, id: &str) -> Option<&LeagueDivisionMeta> {
        self.league_divisions
            .iter()
            .find(|division| division.id == id)
    }
    #[must_use]
    pub fn archetype_name(&self, id: &str) -> Option<&str> {
        self.archetypes
            .iter()
            .find(|archetype| archetype.id == id)
            .map(|archetype| archetype.name.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArchetypeDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub typical_behavior: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FirmProfile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub archetype: String,
    #[serde(default)]
    pub initials: String,
    #[serde(default)]
    pub avatar_color: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub bio: String,
    #[serde(default)]
    pub home_categories: Vec<String>,
    #[serde(default)]
    pub risk_profile: String,
    #[serde(default)]
    pub capital_tier: u8,
    #[serde(default)]
    pub voice_tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalPool {
    pub path: String,
    #[serde(default)]
    pub tier: u8,
    #[serde(default)]
    pub candidate_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AnalystPersona {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub initials: String,
    #[serde(default)]
    pub avatar_color: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub home_categories: Vec<String>,
    #[serde(default)]
    pub tagline: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeagueDivisionMeta {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub order: u32,
    #[serde(default)]
    pub cohort_min: u16,
    #[serde(default)]
    pub cohort_max: u16,
    #[serde(default)]
    pub reward_table: Vec<DivisionRewardTier>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DivisionRewardTier {
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub rewards: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewsroomAuthor {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub desk: String,
    #[serde(default)]
    pub initials: String,
    #[serde(default)]
    pub avatar_color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExternalFlowRule {
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cadence_ms: i64,
    #[serde(default)]
    pub amount_range_cents: Vec<i64>,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub categories: Vec<String>,
}

/// Parses the events content document from a raw JSON value.
#[must_use]
pub fn parse_events_content(value: &Value) -> EventsContent {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Parses the firms content document from a raw JSON value.
#[must_use]
pub fn parse_firms_content(value: &Value) -> FirmsContent {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Reads an integer parameter from a template `params` object.
#[must_use]
pub fn param_i64(params: &Value, key: &str) -> Option<i64> {
    params.get(key).and_then(Value::as_i64)
}

/// Reads an integer range `[min, max]` from params.
#[must_use]
pub fn param_range_i64(params: &Value, key: &str) -> Option<(i64, i64)> {
    let array = params.get(key)?.as_array()?;
    Some((array.first()?.as_i64()?, array.get(1)?.as_i64()?))
}

/// Reads a string list parameter from params.
#[must_use]
pub fn param_string_list(params: &Value, key: &str) -> Vec<String> {
    params
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}
