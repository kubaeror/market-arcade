//! Branching quest choices and their immediate effects.

use domain::enums::ContactId;

use super::super::achievements;
use super::super::contacts;
use super::super::state::QuestStatus;
use super::rewards::{self, RewardSummary, TrustGrant};
use super::views::ChooseOutcome;
use crate::error::WorldError;
use crate::world::World;

impl World {
    /// Applies a branching choice to a `choice_required` quest: trust deltas,
    /// flags, optional reward variant and journal text. Choices never lock
    /// mechanics or contacts permanently.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::QuestNotFound`], [`WorldError::InvalidChoice`],
    /// or [`WorldError::QuestNotAvailable`].
    pub fn choose_quest(
        &mut self,
        profile_id: &str,
        quest_id: &str,
        choice_id: &str,
        now_ms: i64,
    ) -> Result<ChooseOutcome, WorldError> {
        let mut trial = self.clone();
        let outcome = trial.choose_quest_inner(profile_id, quest_id, choice_id, now_ms)?;
        *self = trial;
        Ok(outcome)
    }

    #[allow(clippy::too_many_lines)]
    fn choose_quest_inner(
        &mut self,
        profile_id: &str,
        quest_id: &str,
        choice_id: &str,
        now_ms: i64,
    ) -> Result<ChooseOutcome, WorldError> {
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
        let choice = quest
            .choice(choice_id)
            .cloned()
            .ok_or_else(|| WorldError::InvalidChoice(choice_id.to_string()))?;
        let mut record = self
            .player_progression_mut(profile_id)
            .and_then(|state| state.quests.remove(quest_id))
            .ok_or_else(|| WorldError::QuestNotAvailable("quest is not active".to_string()))?;
        if record.status != QuestStatus::ChoiceRequired {
            if let Some(state) = self.player_progression_mut(profile_id) {
                state.quests.insert(quest_id.to_string(), record);
            }
            return Err(WorldError::QuestNotAvailable(
                "quest does not require a choice".to_string(),
            ));
        }
        let mut summary = RewardSummary::default();
        let world_time_ms = self.world_time_ms;
        let xp_event_type =
            rewards::xp_event_type_for_category(&quest.category, quest.reset_group.as_deref());
        for (index, effect) in choice.effects.iter().enumerate() {
            match effect.kind.as_str() {
                "trust" => {
                    if let (Some(contact_raw), Some(delta)) =
                        (effect.contact.as_deref(), effect.delta)
                    {
                        let contact = ContactId::parse(contact_raw)?;
                        let old_level = self.contact_level(profile_id, contact).0;
                        let new_level = contacts::apply_choice_trust_delta(
                            self, profile_id, contact, delta, now_ms,
                        );
                        summary.trust.push(TrustGrant {
                            contact: contact_raw.to_string(),
                            amount: delta.unsigned_abs(),
                            old_level,
                            new_level,
                        });
                    }
                }
                "set_flag" => {
                    if let Some(flag) = effect.flag.as_deref() {
                        if let Some(profile) = self.profile_mut(profile_id) {
                            profile.flags.insert(flag.to_string());
                        }
                        let description = self
                            .progression
                            .content
                            .flag_description(flag)
                            .unwrap_or("")
                            .to_string();
                        if let Some(state) = self.player_progression_mut(profile_id) {
                            state.push_story(
                                now_ms,
                                world_time_ms,
                                "flag",
                                Some(quest_id),
                                Some(choice_id),
                                Some(flag),
                                None,
                                &description,
                            );
                        }
                    }
                }
                "reward" => {
                    if let Some(reward) = effect.reward.as_ref() {
                        rewards::apply_reward(
                            self,
                            profile_id,
                            choice_id,
                            reward,
                            index,
                            xp_event_type,
                            now_ms,
                            &mut summary,
                        )?;
                    }
                }
                _ => {}
            }
        }
        record.chosen_choice = Some(choice.id.clone());
        record.status = QuestStatus::Completed;
        record.completed_at_ms = Some(world_time_ms);
        {
            let state = self.ensure_progression_mut(profile_id)?;
            state.record_history(
                quest_id,
                &quest.category,
                record.period_key.as_deref(),
                "completed",
                world_time_ms,
            );
            state.push_story(
                now_ms,
                world_time_ms,
                "choice",
                Some(quest_id),
                Some(&choice.id),
                None,
                None,
                &choice.journal,
            );
            state.quests.insert(quest_id.to_string(), record);
        }
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_journal(now_ms, world_time_ms, "quest_choice", &choice.journal);
            profile.push_notification(
                now_ms,
                world_time_ms,
                "quest_completed",
                "Choice made",
                &format!("{}: {} is ready to claim.", quest.title, choice.journal),
            );
        }
        contacts::evaluate_contact_unlocks(self, profile_id, now_ms);
        achievements::evaluate_achievements(self, profile_id, now_ms);
        self.revision = self.revision.saturating_add(1);
        let view = self
            .quest_view(profile_id, quest_id)
            .ok_or_else(|| WorldError::QuestNotFound(quest_id.to_string()))?;
        Ok(ChooseOutcome {
            quest: view,
            rewards: summary,
        })
    }
}
