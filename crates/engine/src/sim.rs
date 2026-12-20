//! Simulation tick hook.
//!
//! Task 4 advances virtual time and records how many tick boundaries were
//! crossed; Task 11 replaces [`advance_ticks`] with the full deterministic
//! tick pipeline (events, bots, matching, MIB, newsroom, progression). The
//! server clock and offline catch-up call the world clock methods, which in
//! turn call this hook, so no call site changes when Task 11 lands.

use crate::world::World;

/// Processes `ticks` consecutive game ticks on `world`.
///
/// The current Task 4 implementation is a deliberate skeleton: it only
/// counts processed ticks so clock and catch-up tests can assert tick
/// crossings. It never mutates game subsystems.
pub fn advance_ticks(world: &mut World, ticks: u64) {
    world.ticks_processed = world.ticks_processed.saturating_add(ticks);
}
