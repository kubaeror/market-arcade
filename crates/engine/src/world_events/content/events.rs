//! Event, rumor and rival challenge template types with lookup helpers.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::boom::BoomEventTemplate;
use super::campaign::PromoCampaignTemplate;
use super::news::NewsContent;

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
    /// T57 tournament/esports event market templates.
    #[serde(default)]
    pub tournament_events: Vec<MarketEventTemplate>,
    /// T57 regulatory event market templates.
    #[serde(default)]
    pub regulatory_events: Vec<MarketEventTemplate>,
    /// T57 narrative/scandal event market templates.
    #[serde(default)]
    pub narrative_events: Vec<MarketEventTemplate>,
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
    pub fn market_event_template(&self, id: &str) -> Option<(&'static str, &MarketEventTemplate)> {
        self.tournament_events
            .iter()
            .find(|template| template.id == id)
            .map(|template| ("tournament", template))
            .or_else(|| {
                self.regulatory_events
                    .iter()
                    .find(|template| template.id == id)
                    .map(|template| ("regulatory", template))
            })
            .or_else(|| {
                self.narrative_events
                    .iter()
                    .find(|template| template.id == id)
                    .map(|template| ("narrative", template))
            })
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

/// T57 narrative/regulatory/tournament event-market template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventTemplate {
    /// Stable template id.
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Nominal duration in game days.
    #[serde(default)]
    pub duration_days: i64,
    /// Relative scheduling weight in bps.
    #[serde(default)]
    pub weight_bps: i64,
    /// Influence channels.
    #[serde(default)]
    pub channels: Vec<String>,
    /// World-event kind created on a YES resolution (linked to T45).
    #[serde(default)]
    pub outcome_event_kind: String,
    /// Prediction template id linked to this event market.
    #[serde(default)]
    pub linked_prediction_template: String,
    /// Target catalog categories for bounded effects.
    #[serde(default)]
    pub target_categories: Vec<String>,
    /// Demand shock in bps (signed, bounded).
    #[serde(default)]
    pub demand_shock_bps: i64,
    /// Supply/reference shock in bps (signed, bounded).
    #[serde(default)]
    pub supply_shock_bps: i64,
    /// Attention shock in bps (bounded).
    #[serde(default)]
    pub attention_bps: i64,
    /// Baseline probability weight for a YES outcome in bps.
    #[serde(default)]
    pub outcome_yes_weight_bps: i64,
    /// Optional extra template parameters.
    #[serde(default)]
    pub params: Value,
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
