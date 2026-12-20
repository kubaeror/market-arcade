//! Simulation tick hook.
//!
//! Task 4 advances virtual time and records how many tick boundaries were
//! crossed; Task 5 processes the deterministic market tick hooks for each
//! crossed boundary (valuation drift/mean reversion, MIB collection). Task 11
//! replaces [`advance_ticks`] with the full pipeline (events, bots, matching,
//! MIB subscribers, newsroom, progression) and calls [`World::on_market_tick`]
//! in its fixed order.
//!
//! The stub contract from Task 4 is preserved: `world.world_time_ms` has
//! already been advanced to the end of the batch when this function runs.

use crate::world::World;

/// Processes `ticks` consecutive game ticks on `world`.
pub fn advance_ticks(world: &mut World, ticks: u64) {
    if ticks == 0 {
        return;
    }
    let tick_ms = world.rules.tick_ms.max(1);
    let end_tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
    let first_tick = end_tick.saturating_sub(ticks.saturating_sub(1));
    for index in 0..ticks {
        let tick_index = first_tick.saturating_add(index);
        let tick_end_ms = i64::try_from(tick_index.saturating_add(1))
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        world.on_market_tick(tick_end_ms);
        world.ticks_processed = world.ticks_processed.saturating_add(1);
    }
}
