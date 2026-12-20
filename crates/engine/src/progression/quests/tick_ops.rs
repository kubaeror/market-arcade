//! Quest reset-group expiry and periodic per-profile tick work.

use super::super::achievements;
use super::super::contacts;
use super::super::state::QuestStatus;
use super::lifecycle::{ensure_auto_quests, refresh_live_quests};
use crate::world::World;

impl World {
    /// Cancels every open/expired quest record for one reset group, marking
    /// unclaimed completions as expired (shown in offline/journal reports).
    /// Called by the tick hook at cycle boundaries.
    pub(crate) fn expire_reset_group(&mut self, profile_id: &str, reset_group: &str, at_ms: i64) {
        let quest_ids: Vec<(String, String)> = self
            .progression
            .content
            .quests
            .values()
            .filter(|quest| quest.reset_group.as_deref() == Some(reset_group))
            .map(|quest| (quest.id.clone(), quest.category.clone()))
            .collect();
        let world_time_ms = self.world_time_ms;
        let mut expired = Vec::new();
        for (quest_id, category) in quest_ids {
            let Some(mut record) = self
                .player_progression_mut(profile_id)
                .and_then(|state| state.quests.remove(&quest_id))
            else {
                continue;
            };
            let status = record.status;
            if matches!(
                status,
                QuestStatus::Active
                    | QuestStatus::ChoiceRequired
                    | QuestStatus::Completed
                    | QuestStatus::Available
                    | QuestStatus::Declined
            ) {
                if matches!(status, QuestStatus::Completed | QuestStatus::ChoiceRequired) {
                    expired.push((quest_id.clone(), category.clone()));
                }
                record.status = QuestStatus::Expired;
                record.completed_at_ms = record.completed_at_ms.or(Some(world_time_ms));
            }
            if let Some(state) = self.player_progression_mut(profile_id) {
                state.quests.insert(quest_id, record);
            }
        }
        if !expired.is_empty() {
            let state = self.ensure_progression_mut(profile_id).ok();
            if let Some(state) = state {
                for (quest_id, category) in &expired {
                    state.record_history(quest_id, category, None, "expired", world_time_ms);
                }
                state.push_story(
                    at_ms,
                    world_time_ms,
                    "expired",
                    None,
                    None,
                    None,
                    None,
                    &format!(
                        "{} completed quest(s) expired unclaimed at the {reset_group} reset.",
                        expired.len()
                    ),
                );
            }
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_notification(
                    at_ms,
                    world_time_ms,
                    "quest_expired",
                    "Unclaimed quests expired",
                    &format!(
                        "{} completed quest(s) expired unclaimed at the {reset_group} reset.",
                        expired.len()
                    ),
                );
            }
        }
    }

    /// Handles per-profile timeout expiries (`time_limit_ms`) and periodic
    /// live-objective refresh. Called from the progression tick hook.
    pub(crate) fn progression_periodic_profile_tick(&mut self, profile_id: &str, at_ms: i64) {
        let now = self.world_time_ms;
        let expired: Vec<String> = self
            .player_progression(profile_id)
            .map(|state| {
                state
                    .quests
                    .iter()
                    .filter(|(_, record)| {
                        record.status.is_open()
                            && record.expires_at_ms.is_some_and(|expires| now >= expires)
                    })
                    .map(|(id, _)| id.clone())
                    .collect()
            })
            .unwrap_or_default();
        for quest_id in expired {
            let Some(mut record) = self
                .player_progression_mut(profile_id)
                .and_then(|state| state.quests.remove(&quest_id))
            else {
                continue;
            };
            let category = self
                .progression
                .content
                .quests
                .get(&quest_id)
                .map(|quest| quest.category.clone())
                .unwrap_or_default();
            let was_completed = record.status == QuestStatus::Completed;
            record.status = QuestStatus::Expired;
            let world_time_ms = self.world_time_ms;
            if let Ok(state) = self.ensure_progression_mut(profile_id) {
                state.record_history(&quest_id, &category, None, "expired", world_time_ms);
                state.quests.insert(quest_id.clone(), record);
            }
            if was_completed && let Some(profile) = self.profile_mut(profile_id) {
                profile.push_notification(
                    at_ms,
                    world_time_ms,
                    "quest_expired",
                    "Contract expired",
                    &format!("An unclaimed completed quest `{quest_id}` expired."),
                );
            }
        }
        ensure_auto_quests(self, profile_id, at_ms);
        refresh_live_quests(self, profile_id, at_ms);
        contacts::evaluate_contact_unlocks(self, profile_id, at_ms);
        achievements::evaluate_achievements(self, profile_id, at_ms);
    }
}

/// Reads a quest view for internal API helpers.
#[must_use]
pub fn quest_exists(world: &World, quest_id: &str) -> bool {
    world.progression.content.quests.contains_key(quest_id)
}
