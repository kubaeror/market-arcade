//! Bounded, deterministic multi-venue agent action scheduler (Task T30).
//!
//! Replaces the legacy single global venue slot and per-tick full 1k-agent
//! orchestration loop with a bounded fair scheduler:
//! - active agents are bucketed by archetype in deterministic id order;
//! - a persistent per-archetype turn cursor advances by the bounded selection
//!   each tick, guaranteeing fairness within `fairness_window_ticks` while
//!   never looping more than `agent_actions_per_tick` agents per tick;
//! - every archetype executes its legacy primary strategy on its deterministic
//!   cadence (preserving existing behavior/tests) and additional real venue
//!   actions (Exchange/OTC/Quiet/Wanted/Lots/Predictions/Circle/Vault/Armory
//!   and the profile-gated Games hook) on cooldown-scoped turns;
//! - bounded opportunity queues are rebuilt once per tick from the T34 book
//!   index, owner index, venue maps and deterministic samples instead of
//!   scanning full order books/catalogs/inventories per action.
//!
//! Scheduler state is compact and deterministic: per-archetype cursors and
//! cumulative bounded metrics are persisted with serde defaults (omitted while
//! empty so legacy snapshots remain byte-identical); per-tick runtime stats and
//! last-turn timestamps are transient. The `SimulationSchedulerConfig` caps are
//! honored directly and exported so T48 can add deadline/catch-up handling on
//! top without changing the scheduler contract.

mod opportunities;
mod routing;
mod select;
mod state;
mod tick;
mod venues;

#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub(crate) use opportunities::{
    BotOpportunityQueues, BotOpportunityScanStats, BotQuietOpportunity,
};
pub(crate) use state::BotActionOutcome;
#[allow(unused_imports)]
pub use state::{
    BotActivityCounters, BotActivityMetrics, BotSchedulerCounters, BotSchedulerRuntime,
    BotSchedulerSlot, BotSchedulerState, BotSchedulerTickStats, BotVenue,
};
