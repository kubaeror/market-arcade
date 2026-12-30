//! Shared deterministic NPC game/container/craft/armory demand planner (T54).
//!
//! The planner is the single selection/gating entry point routed by:
//! - the unboxer/alchemist primary craft cycle (`bot_unboxer`);
//! - the Armory venue action (`bot_armory_activity`);
//! - the Games venue action (`bot_games_venue_action`).
//!
//! When `simulation.game_demand.enabled` is false every path delegates to the
//! exact legacy execution with no demand state/metrics written, so snapshots
//! and APIs stay byte-identical. When enabled, OCR-free deterministic
//! per-archetype propensities driven by EV/prices/fundamentals/supply/regime/
//! promos/events/attention gate real engine execution paths with per-tick,
//! per-actor/day and spend caps. Player game EV/RTP/odds/house edge and player
//! budgets/state are never modified.

mod actions;
mod previews;
mod queries;
mod scoring;
mod tickets;
mod types;

pub use types::GameDemandAction;
