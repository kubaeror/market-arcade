//! Serde types for `data/content/quests.json`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Quests payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quests {
    pub campaign: CampaignMeta,
    pub paths: Vec<PathDef>,
    pub flags: Vec<FlagDef>,
    pub quests: Vec<Quest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignMeta {
    pub id: String,
    pub title: String,
    pub description: String,
    pub acts: Vec<ActMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActMeta {
    pub number: u8,
    pub title: String,
    pub chapters: Vec<ChapterMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChapterMeta {
    pub number: u8,
    pub title: String,
    pub summary: String,
    /// Path-specific chapter titles for chapters 13–15 (empty for shared chapters).
    pub path_titles: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub fantasy: String,
    pub title_reward: String,
    pub patrons: Vec<String>,
    pub allies: Vec<String>,
    pub capstone_quest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlagDef {
    pub id: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quest {
    pub id: String,
    pub category: String,
    pub path: Option<String>,
    pub title: String,
    pub description: String,
    pub giver: String,
    pub chapter: Option<u8>,
    pub act: Option<u8>,
    pub prerequisites: Prerequisites,
    pub objectives: Vec<Objective>,
    /// Optional bonus objectives; not required to complete the quest.
    pub optional_objectives: Vec<Objective>,
    pub choices: Vec<Choice>,
    pub rewards: Vec<Reward>,
    pub time_limit_ms: Option<u64>,
    pub repeatable: bool,
    pub reset_group: Option<String>,
    pub weight_bps: u64,
    pub visibility: String,
    pub precomplete_on_activate: bool,
    pub requires_active_path: bool,
    pub contact_questline: Option<String>,
    /// 0 = intro quest, 1–5 = trust milestone.
    pub milestone: Option<u8>,
    pub journal: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prerequisites {
    #[serde(default)]
    pub quests: Vec<String>,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub trust: Vec<TrustPrerequisite>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustPrerequisite {
    pub contact: String,
    pub min_level: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    pub kind: String,
    /// Integer count; for `hold_float_percent` an integer percent; for
    /// threshold kinds (`net_worth`, `contact_trust`, `league_join`) the
    /// threshold level with `min_value_cents` where applicable.
    pub count: u64,
    pub min_value_cents: Option<i64>,
    pub filters: Option<ObjectiveFilters>,
    /// Per-difficulty multipliers on `count`/`min_value_cents`
    /// (default `1_000_000` each).
    pub difficulty_scale_micro: Option<BTreeMap<String, u64>>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectiveFilters {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rarity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sku: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wear: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promo: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_kinds: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quest_category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_sticker_count: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub article_channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_float_micro: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_float_micro: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub prompt: String,
    pub effects: Vec<ChoiceEffect>,
    pub journal: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceEffect {
    pub kind: String,
    pub contact: Option<String>,
    pub delta: Option<i64>,
    pub flag: Option<String>,
    pub reward: Option<Reward>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reward {
    pub kind: String,
    pub wallet: Option<String>,
    pub amount_cents: Option<i64>,
    pub xp: Option<u64>,
    pub trust_amount: Option<u64>,
    pub contact: Option<String>,
    pub loot: Option<LootSpec>,
    pub title_id: Option<String>,
    pub credits: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootSpec {
    pub category: Option<String>,
    pub rarity: Option<String>,
    pub base_id: Option<String>,
    pub sku: Option<String>,
    pub quantity: u64,
    pub note: Option<String>,
}
