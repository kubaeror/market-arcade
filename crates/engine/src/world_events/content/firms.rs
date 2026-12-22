//! Firms, rival pools, analysts, league divisions, authors and external flows.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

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
