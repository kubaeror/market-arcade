//! Simulation tick hook.
//!
//! Task 4 advances virtual time and records how many tick boundaries were
//! crossed; Task 5 processes the deterministic market tick hooks for each
//! crossed boundary (valuation drift/mean reversion, MIB collection). Task 6
//! wires `World::on_vault_tick` before `on_market_tick`: it updates meta
//! popularity/demand, intake states, promos, house recap and quota pruning,
//! reading pending MIB without draining it; `on_market_tick` then drains the
//! buffer and applies price shocks. Task 9 wires the world events tick after
//! the Market collector and before progression: it drives the event director,
//! macro modifiers, newsroom/Gazette/wires, rivals, analyst desk and league
//! boundaries, and keeps active world event kinds synchronized (R10). Task 11
//! replaces [`advance_ticks`] with the full pipeline (events, bots, matching,
//! MIB subscribers, progression) and keeps the hooks in this fixed order:
//! `on_venues_tick` → `on_vault_tick` → `on_market_tick` →
//! `on_world_events_tick` → `on_progression_tick` (progression always LAST).
//!
//! The stub contract from Task 4 is preserved: `world.world_time_ms` has
//! already been advanced to the end of the batch when this function runs.
//! Both hooks are pure and idempotent per tick index, so repeated calls for
//! the same tick boundary never double-apply state.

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
        world.on_venues_tick(tick_end_ms);
        world.on_vault_tick(tick_end_ms);
        world.on_market_tick(tick_end_ms);
        world.on_world_events_tick(tick_end_ms);
        world.on_progression_tick(tick_end_ms);
        world.ticks_processed = world.ticks_processed.saturating_add(1);
    }
}
