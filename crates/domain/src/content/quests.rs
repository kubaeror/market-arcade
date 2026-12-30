//! Typed view of `data/content/quests.json` used by the progression engine.
//!
//! The schema mirrors the importer's validated content document; parsing
//! never performs I/O. Engine code turns these definitions into per-profile
//! quest state, so every gameplay rule stays data-driven.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Root `quests.json` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QuestsDoc {
    /// Campaign metadata (id, title, four acts and sixteen chapters).
    #[serde(default)]
    pub campaign: CampaignMeta,
    /// The four skill paths.
    #[serde(default)]
    pub paths: Vec<PathDef>,
    /// Declared world-flag vocabulary.
    #[serde(default)]
    pub flags: Vec<FlagDef>,
    /// All 271 quest definitions.
    #[serde(default)]
    pub quests: Vec<QuestDef>,
}

/// Campaign metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignMeta {
    /// Campaign id (`vault_files`).
    #[serde(default)]
    pub id: String,
    /// Display title.
    #[serde(default)]
    pub title: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Acts in order.
    #[serde(default)]
    pub acts: Vec<ActMeta>,
}

/// One campaign act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ActMeta {
    /// Act number 1–4.
    #[serde(default)]
    pub number: u8,
    /// Act title.
    #[serde(default)]
    pub title: String,
    /// Chapters in this act.
    #[serde(default)]
    pub chapters: Vec<ChapterMeta>,
}

/// One campaign chapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChapterMeta {
    /// Chapter number 1–16.
    #[serde(default)]
    pub number: u8,
    /// Shared chapter title.
    #[serde(default)]
    pub title: String,
    /// Short summary.
    #[serde(default)]
    pub summary: String,
    /// Per-path chapter titles (chapters 13–16).
    #[serde(default)]
    pub path_titles: BTreeMap<String, String>,
}

/// One of the four skill paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PathDef {
    /// Path id (`architect`, `curator`, `syndicate`, `signal`).
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// One-line fantasy.
    #[serde(default)]
    pub fantasy: String,
    /// Title awarded by the path capstone.
    #[serde(default)]
    pub title_reward: String,
    /// Patron contact ids.
    #[serde(default)]
    pub patrons: Vec<String>,
    /// Ally contact ids.
    #[serde(default)]
    pub allies: Vec<String>,
    /// Capstone quest id.
    #[serde(default)]
    pub capstone_quest: String,
}

/// Declared world flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FlagDef {
    /// Flag id.
    #[serde(default)]
    pub id: String,
    /// Description shown in `The Vault Files` journal.
    #[serde(default)]
    pub description: String,
}

/// One quest/contract definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QuestDef {
    /// Unique quest id.
    #[serde(default)]
    pub id: String,
    /// `campaign`, `contact`, `weekly`, `daily`, `job`, `armory` or `legacy`.
    #[serde(default)]
    pub category: String,
    /// Path id for path chapters/jobs, else `None`.
    #[serde(default)]
    pub path: Option<String>,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Contact id or board id.
    #[serde(default)]
    pub giver: String,
    /// Campaign chapter 1–16.
    #[serde(default)]
    pub chapter: Option<u8>,
    /// Campaign act 1–4.
    #[serde(default)]
    pub act: Option<u8>,
    /// Unlock prerequisites.
    #[serde(default)]
    pub prerequisites: Prerequisites,
    /// Required objectives (all must complete).
    #[serde(default)]
    pub objectives: Vec<ObjectiveDef>,
    /// Optional bonus objectives.
    #[serde(default)]
    pub optional_objectives: Vec<ObjectiveDef>,
    /// Branching choices (at least one required when present).
    #[serde(default)]
    pub choices: Vec<ChoiceDef>,
    /// Rewards granted on manual claim.
    #[serde(default)]
    pub rewards: Vec<RewardDef>,
    /// Optional game-time time limit.
    #[serde(default)]
    pub time_limit_ms: Option<u64>,
    /// Whether the quest can be completed again immediately.
    #[serde(default)]
    pub repeatable: bool,
    /// Reset group (`weekly`, `daily`, `armory_rotation`).
    #[serde(default)]
    pub reset_group: Option<String>,
    /// Deterministic selection weight in bps.
    #[serde(default = "default_weight")]
    pub weight_bps: u64,
    /// `auto` or `board`.
    #[serde(default)]
    pub visibility: String,
    /// Pre-complete objectives on activation when already satisfied.
    #[serde(default)]
    pub precomplete_on_activate: bool,
    /// Requires an active declared path.
    #[serde(default)]
    pub requires_active_path: bool,
    /// Contact questline owner contact id.
    #[serde(default)]
    pub contact_questline: Option<String>,
    /// Contact questline milestone (0 = intro, 1–5 trust milestones).
    #[serde(default)]
    pub milestone: Option<u8>,
    /// Journal text appended on completion.
    #[serde(default)]
    pub journal: String,
    /// Free-form tags (weekly families use `family-*`).
    #[serde(default)]
    pub tags: Vec<String>,
}

const fn default_weight() -> u64 {
    1_000
}

impl QuestDef {
    /// Looks up a choice by id.
    #[must_use]
    pub fn choice(&self, id: &str) -> Option<&ChoiceDef> {
        self.choices.iter().find(|choice| choice.id == id)
    }

    /// Weekly family tag (for diversity-aware deterministic selection).
    #[must_use]
    pub fn weekly_family(&self) -> Option<&str> {
        self.tags.iter().find_map(|tag| tag.strip_prefix("family-"))
    }

    /// Looks up a reward/branch kind by its canonical name.
    #[must_use]
    pub fn is_repeatable(&self) -> bool {
        self.repeatable
    }
}

/// Unlock prerequisites for a quest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Prerequisites {
    /// Required completed/claimed quest ids.
    #[serde(default)]
    pub quests: Vec<String>,
    /// Required world/profile flags.
    #[serde(default)]
    pub flags: Vec<String>,
    /// Required contact trust levels.
    #[serde(default)]
    pub trust: Vec<TrustPrerequisite>,
}

/// Required contact trust level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TrustPrerequisite {
    /// Contact id.
    #[serde(default)]
    pub contact: String,
    /// Minimum trust level 1–5.
    #[serde(default)]
    pub min_level: u8,
}

/// One objective.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ObjectiveDef {
    /// Objective kind (29-kind vocabulary).
    #[serde(default)]
    pub kind: String,
    /// Target count (percent for `hold_float_percent`, level for trust).
    #[serde(default)]
    pub count: u64,
    /// Optional cents threshold (profit, volume, net worth).
    #[serde(default)]
    pub min_value_cents: Option<i64>,
    /// Optional filters.
    #[serde(default)]
    pub filters: Option<ObjectiveFilters>,
    /// Optional per-difficulty scaling of `count`/`min_value`.
    #[serde(default)]
    pub difficulty_scale_micro: Option<BTreeMap<String, u64>>,
    /// Optional player-facing description.
    #[serde(default)]
    pub description: Option<String>,
}

/// Optionally present filters on an objective.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ObjectiveFilters {
    /// Venue allow-list.
    #[serde(default)]
    pub venue: Option<Vec<String>>,
    /// Required catalog category.
    #[serde(default)]
    pub category: Option<String>,
    /// Required rarity id.
    #[serde(default)]
    pub rarity: Option<String>,
    /// Required base item id.
    #[serde(default)]
    pub base_id: Option<String>,
    /// Required SKU id.
    #[serde(default)]
    pub sku: Option<String>,
    /// Required wear code.
    #[serde(default)]
    pub wear: Option<String>,
    /// Required edition.
    #[serde(default)]
    pub edition: Option<String>,
    /// Require promo purchases.
    #[serde(default)]
    pub promo: Option<bool>,
    /// Required contact id (or `trade_desk`).
    #[serde(default)]
    pub contact: Option<String>,
    /// Required event kinds (at least one matches).
    #[serde(default)]
    pub event_kinds: Option<Vec<String>>,
    /// Required source label.
    #[serde(default)]
    pub source: Option<String>,
    /// Required completed quest category.
    #[serde(default)]
    pub quest_category: Option<String>,
    /// Minimum applied sticker count.
    #[serde(default)]
    pub min_sticker_count: Option<u8>,
    /// Required container kind.
    #[serde(default)]
    pub container_kind: Option<String>,
    /// Required article channel.
    #[serde(default)]
    pub article_channel: Option<String>,
    /// Minimum float in micro-units.
    #[serde(default)]
    pub min_float_micro: Option<u64>,
    /// Maximum float in micro-units.
    #[serde(default)]
    pub max_float_micro: Option<u64>,
}

/// One branching choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChoiceDef {
    /// Choice id.
    #[serde(default)]
    pub id: String,
    /// Prompt text.
    #[serde(default)]
    pub prompt: String,
    /// Immediate effects.
    #[serde(default)]
    pub effects: Vec<ChoiceEffectDef>,
    /// Journal text appended to `The Vault Files`.
    #[serde(default)]
    pub journal: String,
}

/// One choice effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChoiceEffectDef {
    /// `trust`, `set_flag` or `reward`.
    #[serde(default)]
    pub kind: String,
    /// Contact id for trust effects.
    #[serde(default)]
    pub contact: Option<String>,
    /// Trust level delta for trust effects.
    #[serde(default)]
    pub delta: Option<i64>,
    /// Flag id for `set_flag`.
    #[serde(default)]
    pub flag: Option<String>,
    /// Reward for `reward`.
    #[serde(default)]
    pub reward: Option<RewardDef>,
}

/// One reward definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RewardDef {
    /// `cash`, `loot`, `xp`, `trust`, `armory_credits`, `title` or `unlock_contact`.
    #[serde(default)]
    pub kind: String,
    /// Wallet for cash rewards.
    #[serde(default)]
    pub wallet: Option<String>,
    /// Base cash amount in cents.
    #[serde(default)]
    pub amount_cents: Option<i64>,
    /// XP amount.
    #[serde(default)]
    pub xp: Option<u64>,
    /// Trust XP amount.
    #[serde(default)]
    pub trust_amount: Option<u64>,
    /// Contact id for trust/unlock rewards.
    #[serde(default)]
    pub contact: Option<String>,
    /// Loot specification.
    #[serde(default)]
    pub loot: Option<LootSpec>,
    /// Title id.
    #[serde(default)]
    pub title_id: Option<String>,
    /// Armory credits amount.
    #[serde(default)]
    pub credits: Option<u64>,
}

/// Minimum unit FVM in cents eligible for generic quest loot pools.
pub const GENERIC_LOOT_MIN_UNIT_FVM_CENTS: i64 = 10;
/// Maximum unit FVM in cents eligible for generic quest loot pools.
pub const GENERIC_LOOT_MAX_UNIT_FVM_CENTS: i64 = 500;
/// Maximum expected total FVM in cents for one generic loot reward.
pub const GENERIC_LOOT_MAX_EXPECTED_TOTAL_FVM_CENTS: i64 = 500;
/// Maximum worst-case total FVM in cents (`quantity × max unit FVM`) for one
/// generic loot reward.
pub const GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS: i64 = 1_000;

/// Generic or explicit loot specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LootSpec {
    /// Catalog category filter.
    #[serde(default)]
    pub category: Option<String>,
    /// Catalog rarity filter.
    #[serde(default)]
    pub rarity: Option<String>,
    /// Explicit base item id.
    #[serde(default)]
    pub base_id: Option<String>,
    /// Explicit SKU id.
    #[serde(default)]
    pub sku: Option<String>,
    /// Additive catalog display name resolved for player-facing reward views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loot_name: Option<String>,
    /// Quantity minted.
    #[serde(default)]
    pub quantity: u64,
    /// Optional note shown to the player.
    #[serde(default)]
    pub note: Option<String>,
}

impl QuestsDoc {
    /// Looks up a quest definition by id.
    #[must_use]
    pub fn quest(&self, id: &str) -> Option<&QuestDef> {
        self.quests.iter().find(|quest| quest.id == id)
    }
}
