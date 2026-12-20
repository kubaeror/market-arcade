//! Progression tick hook contract for Task 11.
//!
//! Fixed order in [`crate::sim::advance_ticks`]:
//! `on_venues_tick` → `on_vault_tick` → `on_market_tick` →
//! `on_progression_tick`. The hook is pure, deterministic and idempotent per
//! tick index (`ProgressionState::last_tick_index`). On cycle boundaries it
//! expires unclaimed/active reset-group quests, rolls the Armory rotation,
//! re-arms Armory challenges and refreshes auto-active pools, live-objective
//! quests, contact unlocks and achievements for every profile.

use super::contacts;
use super::quests;
use super::time::{
    RESET_GROUP_ARMORY, RESET_GROUP_DAILY, RESET_GROUP_WEEKLY, day_index, rotation_index,
    week_index,
};
use crate::world::World;

impl World {
    /// Processes one crossed progression tick boundary `tick_end_ms`.
    pub fn on_progression_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.progression.last_tick_index == Some(tick_index) {
            return;
        }
        self.progression.last_tick_index = Some(tick_index);
        let rotation_weeks = self.rules.armory.rotation_weeks;
        let week = week_index(tick_end_ms);
        let day = day_index(tick_end_ms);
        let rotation = rotation_index(tick_end_ms, rotation_weeks);
        let week_changed = self
            .progression
            .last_week_index
            .is_some_and(|last| last != week);
        let day_changed = self
            .progression
            .last_day_index
            .is_some_and(|last| last != day);
        let rotation_changed = self
            .progression
            .last_rotation_index
            .is_some_and(|last| last != rotation);
        self.progression.last_week_index = Some(week);
        self.progression.last_day_index = Some(day);
        self.progression.last_rotation_index = Some(rotation);
        let armory_rolled = self.on_armory_rotation_tick(tick_end_ms);
        let armory_reset = rotation_changed || armory_rolled;

        let at_ms = self.world_time_ms.max(tick_end_ms);
        let profile_ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        for profile_id in &profile_ids {
            if self.player_progression(profile_id).is_none() {
                let _ = self.ensure_progression_mut(profile_id);
            }
            if week_changed {
                self.expire_reset_group(profile_id, RESET_GROUP_WEEKLY, at_ms);
            }
            if day_changed {
                self.expire_reset_group(profile_id, RESET_GROUP_DAILY, at_ms);
            }
            if armory_reset {
                self.expire_reset_group(profile_id, RESET_GROUP_ARMORY, at_ms);
            }
        }
        for profile_id in &profile_ids {
            self.progression_periodic_profile_tick(profile_id, at_ms);
        }
        let _ = contacts::protected_contact_ids();
        let _ = quests::MAX_ACTIVE_DAILY;
    }
}
