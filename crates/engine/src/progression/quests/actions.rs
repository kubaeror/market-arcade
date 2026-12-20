//! Mutating quest actions: accept, decline, choose, claim and track.

use super::super::achievements;
use super::super::contacts;
use super::super::state::{MAX_TRACKED_QUESTS, ObjectiveProgress, QuestRecord, QuestStatus};
use super::lifecycle::{count_active_in_category, refresh_quest_internal};
use super::rewards::{self};
use super::selection;
use super::views::{ClaimOutcome, QuestView};
use super::{MAX_ACTIVE_DAILY, MAX_ACTIVE_JOBS};
use crate::error::WorldError;
use crate::world::World;

impl World {
    /// Accepts a board quest (daily contract, path job, Armory challenge,
    /// Legacy contract) for `profile_id`.
    ///
    /// # Errors
    ///
    /// Returns quest availability, prerequisite or slot-limit errors.
    #[allow(clippy::too_many_lines)]
    pub fn accept_quest(
        &mut self,
        profile_id: &str,
        quest_id: &str,
        now_ms: i64,
    ) -> Result<QuestView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let quest = self
            .progression
            .content
            .quests
            .get(quest_id)
            .cloned()
            .ok_or_else(|| WorldError::QuestNotFound(quest_id.to_string()))?;
        let selection = selection::select_quests(self, profile_id);
        let Some(entry) = selection.entries.get(quest_id).cloned() else {
            if !selection::prerequisites_met(self, profile_id, &quest) {
                return Err(WorldError::PrerequisitesNotMet(format!(
                    "quest `{quest_id}` prerequisites are not met"
                )));
            }
            return Err(WorldError::QuestNotAvailable(format!(
                "quest `{quest_id}` is not in the current pool"
            )));
        };
        if entry.auto_active {
            return Err(WorldError::QuestNotAvailable(format!(
                "quest `{quest_id}` activates automatically"
            )));
        }
        let expected = entry.period_key.clone();
        if let Some(record) = self
            .player_progression(profile_id)
            .and_then(|state| state.quests.get(quest_id))
        {
            let same_period = expected
                .as_deref()
                .is_none_or(|key| record.period_key.as_deref() == Some(key));
            if same_period {
                match record.status {
                    QuestStatus::Claimed if !quest.repeatable => {
                        return Err(WorldError::QuestNotAvailable(format!(
                            "quest `{quest_id}` was already claimed"
                        )));
                    }
                    QuestStatus::Declined => {
                        return Err(WorldError::QuestNotAvailable(format!(
                            "quest `{quest_id}` was declined this cycle"
                        )));
                    }
                    QuestStatus::Active | QuestStatus::ChoiceRequired | QuestStatus::Completed => {
                        return Err(WorldError::QuestNotAvailable(format!(
                            "quest `{quest_id}` is already active"
                        )));
                    }
                    _ => {}
                }
            }
        }
        match quest.category.as_str() {
            "daily" => {
                let active =
                    count_active_in_category(self, profile_id, "daily", expected.as_deref());
                if active >= usize::from(MAX_ACTIVE_DAILY) {
                    return Err(WorldError::DailyContractLimit {
                        max: MAX_ACTIVE_DAILY,
                    });
                }
            }
            "job" => {
                let active = count_active_in_category(self, profile_id, "job", expected.as_deref());
                if active >= usize::from(MAX_ACTIVE_JOBS) {
                    return Err(WorldError::JobLimit {
                        max: MAX_ACTIVE_JOBS,
                    });
                }
            }
            _ => {}
        }
        let world_time_ms = self.world_time_ms;
        let mut record = QuestRecord::new(QuestStatus::Active, expected);
        record.accepted_at_ms = Some(world_time_ms);
        record.expires_at_ms = quest
            .time_limit_ms
            .map(|limit| world_time_ms.saturating_add(i64::try_from(limit).unwrap_or(i64::MAX)));
        record.objectives = vec![ObjectiveProgress::default(); quest.objectives.len()];
        record.optional_objectives =
            vec![ObjectiveProgress::default(); quest.optional_objectives.len()];
        {
            let state = self.ensure_progression_mut(profile_id)?;
            state.quests.insert(quest_id.to_string(), record);
        }
        if quest.precomplete_on_activate {
            let _ = refresh_quest_internal(self, profile_id, quest_id, now_ms);
        }
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "quest_accepted",
                "Quest accepted",
                &format!("{} was added to your active quests.", quest.title),
            );
        }
        self.revision = self.revision.saturating_add(1);
        self.quest_view(profile_id, quest_id)
            .ok_or_else(|| WorldError::QuestNotFound(quest_id.to_string()))
    }

    /// Declines a board quest offer for the current cycle.
    ///
    /// # Errors
    ///
    /// Returns quest availability errors.
    pub fn decline_quest(
        &mut self,
        profile_id: &str,
        quest_id: &str,
        now_ms: i64,
    ) -> Result<QuestView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let quest = self
            .progression
            .content
            .quests
            .get(quest_id)
            .cloned()
            .ok_or_else(|| WorldError::QuestNotFound(quest_id.to_string()))?;
        let selection = selection::select_quests(self, profile_id);
        let Some(entry) = selection.entries.get(quest_id).cloned() else {
            return Err(WorldError::QuestNotAvailable(format!(
                "quest `{quest_id}` is not in the current pool"
            )));
        };
        if entry.auto_active {
            return Err(WorldError::QuestNotAvailable(format!(
                "quest `{quest_id}` activates automatically"
            )));
        }
        if let Some(record) = self
            .player_progression(profile_id)
            .and_then(|state| state.quests.get(quest_id))
            && entry
                .period_key
                .as_deref()
                .is_none_or(|key| record.period_key.as_deref() == Some(key))
            && record.status != QuestStatus::Available
        {
            return Err(WorldError::QuestNotAvailable(format!(
                "quest `{quest_id}` cannot be declined in state {}",
                record.status.as_str()
            )));
        }
        let world_time_ms = self.world_time_ms;
        let period_key = entry.period_key.clone();
        let mut record = QuestRecord::new(QuestStatus::Declined, entry.period_key.clone());
        record.declined_at_ms = Some(world_time_ms);
        record.objectives = vec![ObjectiveProgress::default(); quest.objectives.len()];
        record.optional_objectives =
            vec![ObjectiveProgress::default(); quest.optional_objectives.len()];
        {
            let state = self.ensure_progression_mut(profile_id)?;
            state.quests.insert(quest_id.to_string(), record);
            state.record_history(
                quest_id,
                &quest.category,
                period_key.as_deref(),
                "declined",
                world_time_ms,
            );
        }
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "quest_declined",
                "Quest declined",
                &format!("{} was declined.", quest.title),
            );
        }
        self.revision = self.revision.saturating_add(1);
        self.quest_view(profile_id, quest_id)
            .ok_or_else(|| WorldError::QuestNotFound(quest_id.to_string()))
    }

    /// Claims a completed quest's rewards manually.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::QuestNotFound`], [`WorldError::ChoiceRequired`]
    /// or [`WorldError::QuestNotCompleted`].
    pub fn claim_quest(
        &mut self,
        profile_id: &str,
        quest_id: &str,
        now_ms: i64,
    ) -> Result<ClaimOutcome, WorldError> {
        let mut trial = self.clone();
        let outcome = trial.claim_quest_inner(profile_id, quest_id, now_ms)?;
        *self = trial;
        Ok(outcome)
    }

    #[allow(clippy::too_many_lines)]
    fn claim_quest_inner(
        &mut self,
        profile_id: &str,
        quest_id: &str,
        now_ms: i64,
    ) -> Result<ClaimOutcome, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let quest = self
            .progression
            .content
            .quests
            .get(quest_id)
            .cloned()
            .ok_or_else(|| WorldError::QuestNotFound(quest_id.to_string()))?;
        let status = self
            .player_progression(profile_id)
            .and_then(|state| state.quests.get(quest_id))
            .map(|record| record.status);
        match status {
            Some(QuestStatus::Completed) => {}
            Some(QuestStatus::ChoiceRequired) => return Err(WorldError::ChoiceRequired),
            Some(QuestStatus::Active) => {
                let _ = refresh_quest_internal(self, profile_id, quest_id, now_ms);
                let refreshed = self
                    .player_progression(profile_id)
                    .and_then(|state| state.quests.get(quest_id))
                    .map(|record| record.status);
                match refreshed {
                    Some(QuestStatus::Completed) => {}
                    Some(QuestStatus::ChoiceRequired) => return Err(WorldError::ChoiceRequired),
                    _ => return Err(WorldError::QuestNotCompleted),
                }
            }
            Some(_) => {
                return Err(WorldError::QuestNotAvailable(
                    "quest is not ready to claim".to_string(),
                ));
            }
            None => {
                return Err(WorldError::QuestNotAvailable(
                    "quest has no active record".to_string(),
                ));
            }
        }
        let xp_event_type =
            rewards::xp_event_type_for_category(&quest.category, quest.reset_group.as_deref());
        let summary = rewards::apply_rewards(
            self,
            profile_id,
            quest_id,
            &quest.rewards,
            xp_event_type,
            now_ms,
        )?;
        let world_time_ms = self.world_time_ms;
        let is_capstone = self
            .progression
            .content
            .paths
            .iter()
            .any(|path| path.capstone_quest == quest.id);
        let legacy_before = self
            .player_progression(profile_id)
            .is_some_and(|state| state.legacy_unlocked);
        let claim_period_key = self
            .player_progression(profile_id)
            .and_then(|state| state.quests.get(quest_id))
            .and_then(|record| record.period_key.clone());
        {
            let state = self.ensure_progression_mut(profile_id)?;
            if let Some(record) = state.quests.get_mut(quest_id) {
                record.status = QuestStatus::Claimed;
                record.claimed_at_ms = Some(world_time_ms);
            }
            state.record_history(
                quest_id,
                &quest.category,
                claim_period_key.as_deref(),
                "claimed",
                world_time_ms,
            );
            if is_capstone {
                state.legacy_unlocked = true;
            }
            if quest.category == "legacy" {
                let count = state
                    .legacy_records
                    .entry(quest_id.to_string())
                    .or_insert(0);
                *count = count.saturating_add(1);
            }
            if is_capstone {
                state.push_story(
                    now_ms,
                    world_time_ms,
                    "path",
                    Some(quest_id),
                    None,
                    None,
                    None,
                    &format!("Path finale completed: {}", quest.title),
                );
            }
        }
        if is_capstone
            && !legacy_before
            && let Some(profile) = self.profile_mut(profile_id)
        {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "legacy_unlocked",
                "Legacy contracts unlocked",
                "The Legacy pool is now active on your profile.",
            );
        }
        contacts::evaluate_contact_unlocks(self, profile_id, now_ms);
        achievements::evaluate_achievements(self, profile_id, now_ms);
        self.revision = self.revision.saturating_add(1);
        let view = self
            .quest_view(profile_id, quest_id)
            .ok_or_else(|| WorldError::QuestNotFound(quest_id.to_string()))?;
        Ok(ClaimOutcome {
            quest: view,
            rewards: summary,
        })
    }

    /// Pins/unpins a quest to the tracker (max 5).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::QuestNotFound`] or [`WorldError::TrackerFull`].
    pub fn track_quest(
        &mut self,
        profile_id: &str,
        quest_id: &str,
        tracked: bool,
    ) -> Result<Vec<String>, WorldError> {
        if !self.progression.content.quests.contains_key(quest_id) {
            return Err(WorldError::QuestNotFound(quest_id.to_string()));
        }
        if self.profile(profile_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        let state = self.ensure_progression_mut(profile_id)?;
        if tracked {
            if !state.tracked.iter().any(|id| id == quest_id) {
                if state.tracked.len() >= MAX_TRACKED_QUESTS {
                    return Err(WorldError::TrackerFull {
                        max: MAX_TRACKED_QUESTS,
                    });
                }
                state.tracked.push(quest_id.to_string());
            }
        } else {
            state.tracked.retain(|id| id != quest_id);
        }
        let result = state.tracked.clone();
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }
}
