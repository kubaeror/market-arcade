//! Quest lifecycle transitions, auto-activation and event-driven progress.

use domain::content::QuestDef;
use domain::enums::ObjectiveKind;

use super::super::events::ProgressEvent;
use super::super::state::{ObjectiveProgress, QuestRecord, QuestStatus};
use super::eval;
use super::selection;
use crate::world::World;

pub(super) fn transition_completed(
    world: &mut World,
    profile_id: &str,
    quest: &QuestDef,
    record: &mut QuestRecord,
    at_ms: i64,
    choice_journal: Option<&str>,
) -> bool {
    record.status = QuestStatus::Completed;
    record.completed_at_ms = Some(world.world_time_ms);
    let world_time_ms = world.world_time_ms;
    let text = choice_journal.unwrap_or(&quest.journal);
    if let Some(state) = world.player_progression_mut(profile_id) {
        state.record_history(
            &quest.id,
            &quest.category,
            record.period_key.as_deref(),
            "completed",
            world_time_ms,
        );
        if !text.is_empty() {
            state.push_story(
                at_ms,
                world_time_ms,
                "quest",
                Some(&quest.id),
                record.chosen_choice.as_deref(),
                None,
                None,
                text,
            );
        }
    }
    if let Some(profile) = world.profile_mut(profile_id) {
        profile.push_notification(
            at_ms,
            world_time_ms,
            "quest_completed",
            "Quest complete",
            &format!("{} is ready to claim.", quest.title),
        );
        if !text.is_empty() {
            profile.push_journal(at_ms, world_time_ms, "quest_completed", text);
        }
    }
    crate::progression::emit_progression_signal(
        world,
        crate::mib::MibSignal::AttentionSignal {
            sku: None,
            score_bps: 1_500,
            reason: format!("quest_completed_{}", quest.category),
            related_id: Some(quest.id.clone()),
        },
    );
    true
}

/// Refreshes one record's objectives and transitions to `ChoiceRequired` or
/// Completed when satisfied. Returns `true` when the record became Completed.
fn refresh_record(
    world: &mut World,
    profile_id: &str,
    quest: &QuestDef,
    record: &mut QuestRecord,
    at_ms: i64,
) -> bool {
    let (required_done, optional_done) = eval::refresh_objectives(world, profile_id, quest, record);
    record.optional_done = optional_done;
    if !required_done {
        return false;
    }
    if !quest.choices.is_empty() && record.chosen_choice.is_none() {
        if record.status != QuestStatus::ChoiceRequired {
            record.status = QuestStatus::ChoiceRequired;
            let world_time_ms = world.world_time_ms;
            if let Some(profile) = world.profile_mut(profile_id) {
                profile.push_notification(
                    at_ms,
                    world_time_ms,
                    "quest_choice_required",
                    "Choice required",
                    &format!(
                        "{} needs a decision before it can be completed.",
                        quest.title
                    ),
                );
            }
        }
        return false;
    }
    if matches!(record.status, QuestStatus::Completed | QuestStatus::Claimed) {
        return false;
    }
    transition_completed(world, profile_id, quest, record, at_ms, None)
}

/// Removes and reinserts a quest record while refreshing it, avoiding borrow
/// conflicts between immutable and mutable world access.
pub(super) fn refresh_quest_internal(
    world: &mut World,
    profile_id: &str,
    quest_id: &str,
    at_ms: i64,
) -> Option<bool> {
    let quest = world.progression.content.quests.get(quest_id)?.clone();
    let mut record = world
        .player_progression_mut(profile_id)?
        .quests
        .remove(quest_id)?;
    let completed = refresh_record(world, profile_id, &quest, &mut record, at_ms);
    world
        .ensure_progression_mut(profile_id)
        .ok()?
        .quests
        .insert(quest_id.to_string(), record);
    Some(completed)
}

/// Ensures auto-active quests (campaign current chapter, contact questlines,
/// weekly missions) have current-period records. Idempotent.
pub fn ensure_auto_quests(world: &mut World, profile_id: &str, at_ms: i64) {
    if world.profile(profile_id).is_none() {
        return;
    }
    let selection = selection::select_quests(world, profile_id);
    let rotation_weeks = world.rules.armory.rotation_weeks;
    let auto_ids: Vec<(String, Option<String>)> = selection
        .entries
        .values()
        .filter(|entry| entry.auto_active)
        .map(|entry| (entry.quest_id.clone(), entry.period_key.clone()))
        .collect();
    let mut path_switched = false;
    for (quest_id, expected_period) in auto_ids {
        let Some(quest) = world.progression.content.quests.get(&quest_id).cloned() else {
            continue;
        };
        let needs_refresh = {
            let _ = rotation_weeks;
            let progression_state = world.ensure_progression_mut(profile_id).ok();
            let Some(progress_state) = progression_state else {
                return;
            };
            match progress_state.quests.get(&quest_id) {
                Some(record) => {
                    let is_stale = expected_period
                        .as_deref()
                        .is_some_and(|expected| record.period_key.as_deref() != Some(expected));
                    !is_stale
                        && !matches!(
                            record.status,
                            QuestStatus::Claimed
                                | QuestStatus::Completed
                                | QuestStatus::ChoiceRequired
                                | QuestStatus::Declined
                        )
                }
                None => false,
            }
        };
        let fresh = {
            let progression_state = world.player_progression(profile_id);
            let current = progression_state.and_then(|state| state.quests.get(&quest_id));
            let is_stale = expected_period.as_deref().is_some_and(|expected| {
                current.and_then(|record| record.period_key.as_deref()) != Some(expected)
            });
            current.is_none() || is_stale
        };
        if fresh {
            let mut record = QuestRecord::new(QuestStatus::Active, expected_period.clone());
            record.accepted_at_ms = Some(world.world_time_ms);
            record.objectives = vec![ObjectiveProgress::default(); quest.objectives.len()];
            record.optional_objectives =
                vec![ObjectiveProgress::default(); quest.optional_objectives.len()];
            if let Some(state) = world.player_progression_mut(profile_id) {
                state.quests.insert(quest_id.clone(), record);
            }
            let _ = refresh_quest_internal(world, profile_id, &quest_id, at_ms);
            path_switched = true;
        } else if needs_refresh {
            let _ = refresh_quest_internal(world, profile_id, &quest_id, at_ms);
        }
    }
    let _ = path_switched;
}

/// Applies a progress event to all open quests. Returns newly completed
/// `(quest_id, category)` pairs so the caller can chain `complete_quests`.
pub fn apply_progress_event(
    world: &mut World,
    profile_id: &str,
    event: &ProgressEvent,
    at_ms: i64,
) -> Vec<(String, String)> {
    let active_ids: Vec<String> = world
        .player_progression(profile_id)
        .map(|state| {
            state
                .quests
                .iter()
                .filter(|(_, record)| record.status == QuestStatus::Active)
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default();
    let active_path = world.active_path(profile_id);
    let mut completions = Vec::new();
    for quest_id in active_ids {
        let Some(quest) = world.progression.content.quests.get(&quest_id).cloned() else {
            continue;
        };
        if quest.category == "campaign"
            && quest.requires_active_path
            && quest.path.as_deref() != active_path.as_deref()
        {
            // Inactive path chapter progress is frozen until re-declared.
            continue;
        }
        let Some(mut record) = world
            .player_progression_mut(profile_id)
            .and_then(|state| state.quests.remove(&quest_id))
        else {
            continue;
        };
        let changed = eval::apply_event_to_record(world, &quest, &mut record, event);
        let completed = if changed {
            refresh_record(world, profile_id, &quest, &mut record, at_ms)
        } else {
            false
        };
        if let Some(state) = world.player_progression_mut(profile_id) {
            state.quests.insert(quest_id.clone(), record);
        }
        if completed {
            completions.push((quest_id, quest.category.clone()));
        }
    }
    completions
}

/// Evaluates live objectives (net worth, float share, `acquire_item`, trust,
/// league) for all open quests and transitions completed ones. Completing a
/// quest emits `complete_quests` progress events for other active quests.
pub fn refresh_live_quests(world: &mut World, profile_id: &str, at_ms: i64) {
    let active_ids: Vec<String> = world
        .player_progression(profile_id)
        .map(|state| {
            state
                .quests
                .iter()
                .filter(|(_, record)| record.status == QuestStatus::Active)
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default();
    let active_path = world.active_path(profile_id);
    let mut queue = std::collections::VecDeque::new();
    for quest_id in active_ids {
        let Some(quest) = world.progression.content.quests.get(&quest_id).cloned() else {
            continue;
        };
        if quest.category == "campaign"
            && quest.requires_active_path
            && quest.path.as_deref() != active_path.as_deref()
        {
            continue;
        }
        let Some(mut record) = world
            .player_progression_mut(profile_id)
            .and_then(|state| state.quests.remove(&quest_id))
        else {
            continue;
        };
        let completed = refresh_record(world, profile_id, &quest, &mut record, at_ms);
        if let Some(state) = world.player_progression_mut(profile_id) {
            state.quests.insert(quest_id.clone(), record);
        }
        if completed {
            queue.push_back((quest.id.clone(), quest.category.clone()));
        }
    }
    let mut guard = 0;
    while let Some((_quest_id, category)) = queue.pop_front() {
        guard += 1;
        if guard > 32 {
            break;
        }
        let mut event = ProgressEvent::new(ObjectiveKind::CompleteQuests, 1);
        event.quest_category = Some(category);
        event.at_ms = Some(at_ms);
        for (completed_id, completed_category) in
            apply_progress_event(world, profile_id, &event, at_ms)
        {
            queue.push_back((completed_id, completed_category));
        }
    }
}

pub(super) fn count_active_in_category(
    world: &World,
    profile_id: &str,
    category: &str,
    period_key: Option<&str>,
) -> usize {
    world.player_progression(profile_id).map_or(0, |state| {
        state
            .quests
            .iter()
            .filter(|(id, record)| {
                record.status.is_open()
                    && period_key.is_none_or(|key| record.period_key.as_deref() == Some(key))
                    && world
                        .progression
                        .content
                        .quests
                        .get(*id)
                        .is_some_and(|quest| quest.category == category)
            })
            .count()
    })
}
