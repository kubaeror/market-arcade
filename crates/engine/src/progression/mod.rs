//! Progression: contacts/trust/perks, quests, campaign, paths, jobs, Legacy
//! and Armory Pass. All functions are pure and deterministic; the server is a
//! thin transport and the simulation pipeline composes
//! [`World::on_progression_tick`] in the fixed tick order documented in [`tick`].

pub mod achievements;
pub mod armory;
pub mod armory_state;
pub mod contact_inbox;
pub mod contacts;
pub mod content;
pub mod events;
pub mod paths;
pub mod perks;
pub mod player_stats;
pub mod quests;
pub mod state;
pub mod tick;
pub mod time;

pub use armory::*;

/// Emits a progression MIB signal unless public progression signals are
/// transiently suppressed for a private Quiet Desk settlement.
pub(crate) fn emit_progression_signal(
    world: &mut crate::world::World,
    signal: crate::mib::MibSignal,
) {
    if !world.suppress_progression_mib {
        world.emit_mib(signal);
    }
}
pub use state::{
    ArmoryPass, ArmoryRedemption, ContactMessage, ObjectiveProgress, PlayerArmoryState,
    PlayerProgression, PlayerStats, ProgressionContent, ProgressionState, QuestHistoryEntry,
    QuestRecord, QuestStatus, StoryEntry,
};
