//! Quest, journal and path read views (pure, non-mutating).

use serde::{Deserialize, Serialize};

use domain::content::{ChoiceDef, Prerequisites, QuestDef, RewardDef};
use domain::content::{ChoiceEffectDef, LootSpec};

use super::super::paths;
use super::super::state::{QuestRecord, QuestStatus, StoryEntry};
use super::eval::{self, ObjectiveView};
use super::rewards::RewardSummary;
use super::selection::{self, QuestSelection};
use crate::world::World;

fn enrich_loot(world: &World, loot: &mut LootSpec) {
    if loot.loot_name.is_some() {
        return;
    }
    let target = loot.sku.as_deref().or(loot.base_id.as_deref());
    if let Some(target) = target {
        loot.loot_name = world.catalog.display_name_for_sku(target);
    }
}

fn enrich_reward(world: &World, reward: &RewardDef) -> RewardDef {
    let mut enriched = reward.clone();
    if let Some(loot) = enriched.loot.as_mut() {
        enrich_loot(world, loot);
    }
    enriched
}

fn enrich_effect(world: &World, effect: &ChoiceEffectDef) -> ChoiceEffectDef {
    let mut enriched = effect.clone();
    if let Some(reward) = enriched.reward.as_mut() {
        *reward = enrich_reward(world, reward);
    }
    enriched
}

fn enrich_choice(world: &World, choice: &ChoiceDef) -> ChoiceDef {
    let mut enriched = choice.clone();
    enriched.effects = choice
        .effects
        .iter()
        .map(|effect| enrich_effect(world, effect))
        .collect();
    enriched
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct QuestView {
    /// Quest id.
    pub id: String,
    /// Category.
    pub category: String,
    /// Path id when applicable.
    pub path: Option<String>,
    /// Title.
    pub title: String,
    /// Description.
    pub description: String,
    /// Giver contact or board.
    pub giver: String,
    /// Campaign chapter.
    pub chapter: Option<u8>,
    /// Campaign act.
    pub act: Option<u8>,
    /// Effective lifecycle status.
    pub status: String,
    /// `auto` or `board`.
    pub visibility: String,
    /// Reset group.
    pub reset_group: Option<String>,
    /// Current period key.
    pub period_key: Option<String>,
    /// Activation world time.
    pub accepted_at_ms: Option<i64>,
    /// Completion world time.
    pub completed_at_ms: Option<i64>,
    /// Claim world time.
    pub claimed_at_ms: Option<i64>,
    /// Expiry world time.
    pub expires_at_ms: Option<i64>,
    /// Selected choice id.
    pub chosen_choice: Option<String>,
    /// Required objectives with progress.
    pub objectives: Vec<ObjectiveView>,
    /// Optional bonus objectives with progress.
    pub optional_objectives: Vec<ObjectiveView>,
    /// Branching choices.
    pub choices: Vec<ChoiceDef>,
    /// Rewards granted on claim.
    pub rewards: Vec<RewardDef>,
    /// Unlock prerequisites.
    pub prerequisites: Prerequisites,
    /// Time limit in game milliseconds.
    pub time_limit_ms: Option<u64>,
    /// Repeatable (Legacy).
    pub repeatable: bool,
    /// Pre-complete on activation.
    pub precomplete_on_activate: bool,
    /// Requires an active declared path.
    pub requires_active_path: bool,
    /// Contact questline owner.
    pub contact_questline: Option<String>,
    /// Contact milestone.
    pub milestone: Option<u8>,
    /// Completion journal text.
    pub journal: String,
    /// Tags.
    pub tags: Vec<String>,
    /// Whether the profile pinned this quest to the tracker.
    pub tracked: bool,
    /// Whether optional bonus objectives are complete.
    pub optional_done: bool,
    /// Whether this quest is part of the current selection pool.
    pub in_current_pool: bool,
}

/// Result of a manual claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimOutcome {
    /// Updated quest view.
    pub quest: QuestView,
    /// Granted rewards summary.
    pub rewards: RewardSummary,
}

/// Result of a branching choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChooseOutcome {
    /// Updated quest view.
    pub quest: QuestView,
    /// Immediate reward variant summary.
    pub rewards: RewardSummary,
}

/// One flag row in the journal view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagView {
    /// Flag id.
    pub id: String,
    /// Description from the content vocabulary.
    pub description: String,
    /// Whether the profile has set it.
    pub set: bool,
}

/// `The Vault Files` journal response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalView {
    /// Campaign progress summary.
    pub campaign: paths::CampaignProgress,
    /// Active path id.
    pub active_path: Option<String>,
    /// Four path views.
    pub paths: Vec<paths::PathView>,
    /// Flags (declared + any set custom flags).
    pub flags: Vec<FlagView>,
    /// Story journal entries (newest first).
    pub story: Vec<StoryEntry>,
    /// Earned titles.
    pub titles: Vec<String>,
    /// Whether Legacy contracts are unlocked.
    pub legacy_unlocked: bool,
}

fn effective_status(
    world: &World,
    quest: &QuestDef,
    record: Option<&QuestRecord>,
    entry: Option<&selection::SelectedQuest>,
) -> Option<QuestStatus> {
    let expected = selection::expected_period_key(world, quest);
    let current_record = record.filter(|record| {
        expected
            .as_deref()
            .is_none_or(|key| record.period_key.as_deref() == Some(key))
    });
    if let Some(entry) = entry {
        if let Some(record) = current_record {
            if record.status == QuestStatus::Available && entry.auto_active {
                return Some(QuestStatus::Active);
            }
            return Some(record.status);
        }
        return Some(if entry.auto_active {
            QuestStatus::Active
        } else {
            QuestStatus::Available
        });
    }
    current_record.map(|record| record.status)
}

fn build_quest_view(
    world: &World,
    profile_id: &str,
    quest: &QuestDef,
    record: Option<&QuestRecord>,
    status: QuestStatus,
    entry: Option<&selection::SelectedQuest>,
    tracked: &[String],
) -> QuestView {
    let objectives = quest
        .objectives
        .iter()
        .enumerate()
        .map(|(index, objective)| {
            let stored = record
                .and_then(|record| record.objectives.get(index).copied())
                .unwrap_or_default();
            eval::objective_view(world, profile_id, objective, stored)
        })
        .collect();
    let optional_objectives = quest
        .optional_objectives
        .iter()
        .enumerate()
        .map(|(index, objective)| {
            let stored = record
                .and_then(|record| record.optional_objectives.get(index).copied())
                .unwrap_or_default();
            eval::objective_view(world, profile_id, objective, stored)
        })
        .collect();
    let expected = selection::expected_period_key(world, quest);
    QuestView {
        id: quest.id.clone(),
        category: quest.category.clone(),
        path: quest.path.clone(),
        title: quest.title.clone(),
        description: quest.description.clone(),
        giver: quest.giver.clone(),
        chapter: quest.chapter,
        act: quest.act,
        status: status.as_str().to_string(),
        visibility: quest.visibility.clone(),
        reset_group: quest.reset_group.clone(),
        period_key: record
            .and_then(|record| record.period_key.clone())
            .or(expected),
        accepted_at_ms: record.and_then(|record| record.accepted_at_ms),
        completed_at_ms: record.and_then(|record| record.completed_at_ms),
        claimed_at_ms: record.and_then(|record| record.claimed_at_ms),
        expires_at_ms: record.and_then(|record| record.expires_at_ms),
        chosen_choice: record.and_then(|record| record.chosen_choice.clone()),
        objectives,
        optional_objectives,
        choices: quest
            .choices
            .iter()
            .map(|choice| enrich_choice(world, choice))
            .collect(),
        rewards: quest
            .rewards
            .iter()
            .map(|reward| enrich_reward(world, reward))
            .collect(),
        prerequisites: quest.prerequisites.clone(),
        time_limit_ms: quest.time_limit_ms,
        repeatable: quest.repeatable,
        precomplete_on_activate: quest.precomplete_on_activate,
        requires_active_path: quest.requires_active_path,
        contact_questline: quest.contact_questline.clone(),
        milestone: quest.milestone,
        journal: quest.journal.clone(),
        tags: quest.tags.clone(),
        tracked: tracked.iter().any(|id| id == &quest.id),
        optional_done: record.is_some_and(|record| record.optional_done),
        in_current_pool: entry.is_some(),
    }
}

impl World {
    /// Pure list of quest views for `profile_id` at the current world time.
    #[must_use]
    pub fn quest_views(&self, profile_id: &str) -> Vec<QuestView> {
        let selection = selection::select_quests(self, profile_id);
        let state = self.player_progression(profile_id);
        let tracked = state.map_or(&[][..], |state| state.tracked.as_slice());
        let mut ids: Vec<String> = selection.entries.keys().cloned().collect();
        if let Some(state) = state {
            for id in state.quests.keys() {
                if !selection.entries.contains_key(id) {
                    ids.push(id.clone());
                }
            }
        }
        ids.sort();
        let mut views = Vec::new();
        for id in ids {
            let Some(quest) = self.progression.content.quests.get(&id) else {
                continue;
            };
            let record = state.and_then(|state| state.quests.get(&id));
            let entry = selection.entries.get(&id);
            let Some(status) = effective_status(self, quest, record, entry) else {
                continue;
            };
            views.push(build_quest_view(
                self, profile_id, quest, record, status, entry, tracked,
            ));
        }
        views
    }

    /// Pure single quest view.
    #[must_use]
    pub fn quest_view(&self, profile_id: &str, quest_id: &str) -> Option<QuestView> {
        self.quest_views(profile_id)
            .into_iter()
            .find(|view| view.id == quest_id)
    }

    /// Current quest selection pool (pure).
    #[must_use]
    pub fn quest_selection(&self, profile_id: &str) -> QuestSelection {
        selection::select_quests(self, profile_id)
    }

    /// `The Vault Files` journal view (pure).
    #[must_use]
    pub fn journal_view(&self, profile_id: &str) -> JournalView {
        let progress = paths::campaign_progress(self, profile_id);
        let profile = self.profile(profile_id);
        let state = self
            .player_progression(profile_id)
            .cloned()
            .unwrap_or_default();
        let set_flags = profile
            .map(|profile| profile.flags.clone())
            .unwrap_or_default();
        let mut flags: Vec<FlagView> = self
            .progression
            .content
            .flags
            .iter()
            .map(|flag| FlagView {
                id: flag.id.clone(),
                description: flag.description.clone(),
                set: set_flags.contains(&flag.id),
            })
            .collect();
        for flag in &set_flags {
            if !flags.iter().any(|row| row.id == *flag) {
                flags.push(FlagView {
                    id: flag.clone(),
                    description: self
                        .progression
                        .content
                        .flag_description(flag)
                        .unwrap_or("")
                        .to_string(),
                    set: true,
                });
            }
        }
        let mut story = state.story.clone();
        story.reverse();
        JournalView {
            campaign: progress.clone(),
            active_path: state.active_path.clone(),
            paths: paths::path_views(self, profile_id),
            flags,
            story,
            titles: profile
                .map(|profile| profile.titles.clone())
                .unwrap_or_default(),
            legacy_unlocked: progress.legacy_unlocked,
        }
    }
}
