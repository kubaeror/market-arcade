//! `data/content/quests.json` — campaign, contact questlines, weekly/daily
//! pools, path job board, Armory challenges and Legacy contracts.
//!
//! Data tables for each family live in the sibling modules
//! (`quests_campaign`, `quests_paths`, `quests_contacts`, `quests_pools`);
//! this module defines the serde types and the shared builders.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

#[path = "quests_campaign.rs"]
mod quests_campaign;
#[path = "quests_contacts.rs"]
mod quests_contacts;
#[path = "quests_contacts2.rs"]
mod quests_contacts2;
#[path = "quests_paths.rs"]
mod quests_paths;
#[path = "quests_pools.rs"]
mod quests_pools;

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

// ---------------------------------------------------------------------------
// Builders used by the data tables.
// ---------------------------------------------------------------------------

pub(crate) fn q(
    id: &str,
    category: &str,
    title: &str,
    description: &str,
    giver: &str,
    objectives: Vec<Objective>,
    rewards: Vec<Reward>,
) -> Quest {
    Quest {
        id: id.to_owned(),
        category: category.to_owned(),
        path: None,
        title: title.to_owned(),
        description: description.to_owned(),
        giver: giver.to_owned(),
        chapter: None,
        act: None,
        prerequisites: Prerequisites::default(),
        objectives,
        optional_objectives: Vec::new(),
        choices: Vec::new(),
        rewards,
        time_limit_ms: None,
        repeatable: false,
        reset_group: None,
        weight_bps: 1_000,
        visibility: "auto".to_owned(),
        precomplete_on_activate: false,
        requires_active_path: false,
        contact_questline: None,
        milestone: None,
        journal: String::new(),
        tags: Vec::new(),
    }
}

pub(crate) fn obj(kind: &str, count: u64) -> Objective {
    Objective {
        kind: kind.to_owned(),
        count,
        min_value_cents: None,
        filters: None,
        difficulty_scale_micro: None,
        description: None,
    }
}

pub(crate) fn obj_value(kind: &str, count: u64, min_value_cents: i64) -> Objective {
    let mut objective = obj(kind, count);
    objective.min_value_cents = Some(min_value_cents);
    objective
}

pub(crate) fn obj_filter(kind: &str, count: u64, filters: ObjectiveFilters) -> Objective {
    let mut objective = obj(kind, count);
    objective.filters = Some(filters);
    objective
}

pub(crate) fn obj_filter_value(
    kind: &str,
    count: u64,
    filters: ObjectiveFilters,
    min_value_cents: i64,
) -> Objective {
    let mut objective = obj_filter(kind, count, filters);
    objective.min_value_cents = Some(min_value_cents);
    objective
}

pub(crate) fn obj_scaled(
    kind: &str,
    count: u64,
    scale_casual: u64,
    scale_hardcore: u64,
) -> Objective {
    let mut objective = obj(kind, count);
    objective.difficulty_scale_micro = Some(BTreeMap::from([
        ("casual".to_owned(), scale_casual),
        ("standard".to_owned(), 1_000_000),
        ("hardcore".to_owned(), scale_hardcore),
    ]));
    objective
}

pub(crate) fn obj_scaled_value(
    kind: &str,
    count: u64,
    min_value_cents: i64,
    scale_casual: u64,
    scale_hardcore: u64,
) -> Objective {
    let mut objective = obj_scaled(kind, count, scale_casual, scale_hardcore);
    objective.min_value_cents = Some(min_value_cents);
    objective
}

pub(crate) fn filter_venue(venues: &[&str]) -> ObjectiveFilters {
    ObjectiveFilters {
        venue: Some(venues.iter().map(|v| (*v).to_owned()).collect()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_category(category: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        category: Some(category.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_promo() -> ObjectiveFilters {
    ObjectiveFilters {
        promo: Some(true),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_event(kinds: &[&str]) -> ObjectiveFilters {
    ObjectiveFilters {
        event_kinds: Some(kinds.iter().map(|k| (*k).to_owned()).collect()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_source(source: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        source: Some(source.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_contact(contact: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        contact: Some(contact.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_container_kind(kind: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        container_kind: Some(kind.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_article(channel: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        article_channel: Some(channel.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_quest_category(category: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        quest_category: Some(category.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_sticker_count(count: u8) -> ObjectiveFilters {
    ObjectiveFilters {
        min_sticker_count: Some(count),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_rarity(rarity: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        rarity: Some(rarity.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn cash(wallet: &str, amount_cents: i64) -> Reward {
    Reward {
        kind: "cash".to_owned(),
        wallet: Some(wallet.to_owned()),
        amount_cents: Some(amount_cents),
        xp: None,
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn xp(amount: u64) -> Reward {
    Reward {
        kind: "xp".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: Some(amount),
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn trust_reward(contact: &str, amount: u64) -> Reward {
    Reward {
        kind: "trust".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: Some(amount),
        contact: Some(contact.to_owned()),
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn loot_sku(sku: &str, quantity: u64, note: &str) -> Reward {
    Reward {
        kind: "loot".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: Some(LootSpec {
            category: None,
            rarity: None,
            base_id: None,
            sku: Some(sku.to_owned()),
            quantity,
            note: Some(note.to_owned()),
        }),
        title_id: None,
        credits: None,
    }
}

pub(crate) fn loot_category(category: &str, rarity: &str, quantity: u64, note: &str) -> Reward {
    Reward {
        kind: "loot".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: Some(LootSpec {
            category: Some(category.to_owned()),
            rarity: Some(rarity.to_owned()),
            base_id: None,
            sku: None,
            quantity,
            note: Some(note.to_owned()),
        }),
        title_id: None,
        credits: None,
    }
}

pub(crate) fn title_reward(title_id: &str) -> Reward {
    Reward {
        kind: "title".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: Some(title_id.to_owned()),
        credits: None,
    }
}

pub(crate) fn credits_reward(credits: u64) -> Reward {
    Reward {
        kind: "armory_credits".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: None,
        credits: Some(credits),
    }
}

pub(crate) fn unlock_contact_reward(contact: &str) -> Reward {
    Reward {
        kind: "unlock_contact".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: Some(contact.to_owned()),
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn effect_trust(contact: &str, delta: i64) -> ChoiceEffect {
    ChoiceEffect {
        kind: "trust".to_owned(),
        contact: Some(contact.to_owned()),
        delta: Some(delta),
        flag: None,
        reward: None,
    }
}

pub(crate) fn effect_flag(flag: &str) -> ChoiceEffect {
    ChoiceEffect {
        kind: "set_flag".to_owned(),
        contact: None,
        delta: None,
        flag: Some(flag.to_owned()),
        reward: None,
    }
}

pub(crate) fn effect_reward(reward: Reward) -> ChoiceEffect {
    ChoiceEffect {
        kind: "reward".to_owned(),
        contact: None,
        delta: None,
        flag: None,
        reward: Some(reward),
    }
}

/// Builds the committed quests content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Quests> {
    let campaign = quests_campaign::campaign_meta();
    let mut quests = Vec::new();
    quests.extend(quests_campaign::shared_chapters());
    quests.extend(quests_paths::path_chapters());
    quests.extend(quests_contacts::contact_questlines());
    quests.extend(quests_contacts2::contact_questlines());
    quests.extend(quests_pools::weekly_missions());
    quests.extend(quests_pools::daily_contracts());
    quests.extend(quests_pools::jobs());
    quests.extend(quests_pools::armory_challenges());
    quests.extend(quests_pools::legacy_contracts());

    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Quests {
            campaign,
            paths: quests_paths::path_defs(),
            flags: quests_campaign::flag_defs(),
            quests,
        },
    }
}

/// Serializes the quests envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("quests serialize")
}
