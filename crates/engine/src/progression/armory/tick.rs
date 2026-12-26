//! Armory rotation tick hook: detects 4-week rollover, records history and
//! emits rotation attention signals. Offers are derived deterministically
//! from the rotation index, so a rollover replaces them automatically while
//! passes and credits persist.

use super::super::state::ArmoryRotationRecord;
use super::super::time::{rotation_end_ms, rotation_index};
use crate::mib::MibSignal;
use crate::world::World;

impl World {
    /// Ensures Armory rotation tracking matches `world_time_ms`. Idempotent
    /// for a given rotation index; returns `true` when a new rotation began.
    pub fn on_armory_rotation_tick(&mut self, now_ms: i64) -> bool {
        let rotation_weeks = self.rules.armory.rotation_weeks;
        let rotation = rotation_index(self.world_time_ms, rotation_weeks);
        let previous = self.progression.armory.current_rotation_index;
        let initialized = self.progression.armory.initialized;
        if initialized && previous == rotation {
            return false;
        }
        self.progression.armory.initialized = true;
        self.progression.armory.current_rotation_index = rotation;
        self.progression.last_rotation_index = Some(rotation);
        self.progression
            .armory
            .rotation_history
            .push(ArmoryRotationRecord {
                rotation_index: rotation,
                observed_at_ms: self.world_time_ms,
                ends_at_ms: rotation_end_ms(rotation, rotation_weeks),
            });
        if self.progression.armory.rotation_history.len() > 64 {
            let overflow = self.progression.armory.rotation_history.len() - 64;
            self.progression.armory.rotation_history.drain(0..overflow);
        }
        if initialized {
            crate::progression::emit_progression_signal(
                self,
                MibSignal::AttentionSignal {
                    sku: None,
                    score_bps: 5_000,
                    reason: "armory_rotation".to_string(),
                    related_id: Some(rotation.to_string()),
                },
            );
            crate::progression::emit_progression_signal(
                self,
                MibSignal::AttentionSignal {
                    sku: None,
                    score_bps: 4_000,
                    reason: "armory_reveal".to_string(),
                    related_id: Some(rotation.to_string()),
                },
            );
            let profile_ids: Vec<String> = self
                .profiles
                .iter()
                .map(|profile| profile.id.clone())
                .collect();
            for profile_id in profile_ids {
                if self.player_progression(&profile_id).is_some() {
                    self.record_event_witness(&profile_id, "armory_rotation");
                }
            }
        }
        self.refresh_armory_offer_cache();
        let _ = now_ms;
        true
    }
}
