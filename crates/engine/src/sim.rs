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

pub mod bots;
pub mod catchup;
pub mod deadlines;
pub mod forecast;
pub mod hedge;
pub mod offline;
pub mod regime;
pub mod speed;
pub mod watchlist;

pub use bots::{BotStage, BotVenue, SchedulerStep};
pub use deadlines::{DeadlineStage, DeadlineState, DeadlineTickStats};
pub use speed::{
    SPEED_BPS, SpeedSemantics, diffusion_multiplier_bps, replay_key, volatility_multiplier_bps,
};

use crate::progression::time::{day_index, week_index};
use crate::world::World;

/// Optional orchestrator context (pure, no I/O or SSE).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimContext {}

/// Summary data returned by a tick batch (no network/SSE in the engine).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SimDelta {
    /// Ticks processed.
    pub ticks: u64,
    /// Tape entries appended during the batch.
    pub tape_prints: u64,
    /// Prediction markets resolved during the batch.
    pub predictions_resolved: u64,
    /// Liquidation events recorded during the batch.
    pub liquidations: u64,
    /// Ticks processed counter after the batch.
    pub ticks_processed: u64,
    /// World revision after the batch.
    pub revision: u64,
}

/// Runs schedule boundaries (week before day, matching Task 9 ordering)
/// before bot/venue action and valuation steps.
fn run_boundaries(world: &mut World, tick_end_ms: i64) {
    let week = week_index(tick_end_ms);
    if world.world_events.last_week_index != Some(week) {
        world.on_week_boundary(tick_end_ms);
    }
    let day = day_index(tick_end_ms);
    if world.world_events.last_day_index != Some(day) {
        world.on_day_boundary(tick_end_ms);
    }
}

/// Boundary of a single [`DeadlineStage`] execution observed during one tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickStagePhase {
    /// Emitted immediately before the stage hook runs.
    Start,
    /// Emitted immediately after the stage hook returns.
    End,
}

/// Runs the full deterministic tick pipeline for one crossed tick boundary:
/// 1. boundaries (week before day), 2. venues expiries/quiet/lots,
/// 3. bot/rival/analyst actions, 4. vault intake/meta/promos/house,
/// 5. credit interest/margin/liquidation, 6. market MIB collector/FVM,
/// 7. world events director/news/rivals/analyst/league,
/// 8. predictions ensure/observe/close/resolve, 9. regime/index/whale,
/// 10. watchlist alerts, bot maintenance (bankruptcy/entrants), office
///     cleanup, 11. progression/quests/achievements LAST.
pub fn run_one_tick(world: &mut World, tick_index: u64) {
    run_one_tick_observed(world, tick_index, |_, _| {});
}

/// Runs one tick like [`run_one_tick`] while emitting pure observer events
/// `(DeadlineStage, TickStagePhase::Start)` / `(stage, End)` around every
/// stage in canonical order. The engine performs no timing or I/O; callers
/// may time inside their observer closure.
///
/// If an [`OrderAtomicityAbort`](crate::market::orders::OrderAtomicityAbort)
/// triggers the safe-mode retry, the observer may see the aborted attempt's
/// events followed by the repeated events of the retry (including a `Start`
/// without a matching `End` for the panicking stage). Retry semantics are
/// unchanged.
pub fn run_one_tick_observed<F>(world: &mut World, tick_index: u64, observer: F)
where
    F: FnMut(DeadlineStage, TickStagePhase),
{
    run_one_tick_observed_with_bot_observer(world, tick_index, observer, |_, _| {});
}

/// Runs one tick like [`run_one_tick_observed`] while additionally forwarding
/// pure bot substage events from [`World::on_sim_bots_actions_observed`] to
/// `bot_observer`. The engine stays free of wall-clock APIs; timing is left to
/// the caller.
///
/// Retry semantics on an atomicity abort are identical to
/// [`run_one_tick_observed`] (both observers may see the aborted attempt's
/// events followed by the retry's events).
pub fn run_one_tick_observed_with_bot_observer<F, B>(
    world: &mut World,
    tick_index: u64,
    observer: F,
    bot_observer: B,
) where
    F: FnMut(DeadlineStage, TickStagePhase),
    B: FnMut(BotStage, TickStagePhase),
{
    run_one_tick_observed_with_scheduler(
        world,
        tick_index,
        observer,
        bot_observer,
        |_, _, _, _| {},
    );
}

/// Runs one tick like [`run_one_tick_observed_with_bot_observer`] while
/// additionally forwarding pure scheduler step events
/// `(SchedulerStep, TickStagePhase::Start/End, venue, archetype)` to
/// `scheduler_observer`. The engine stays free of wall-clock APIs; timing is
/// left to the caller.
///
/// Retry semantics on an atomicity abort are identical to
/// [`run_one_tick_observed`] (all observers may see the aborted attempt's
/// events followed by the retry's events).
pub fn run_one_tick_observed_with_scheduler<F, B, S>(
    world: &mut World,
    tick_index: u64,
    mut observer: F,
    mut bot_observer: B,
    mut scheduler_observer: S,
) where
    F: FnMut(DeadlineStage, TickStagePhase),
    B: FnMut(BotStage, TickStagePhase),
    S: FnMut(SchedulerStep, TickStagePhase, Option<BotVenue>, &str),
{
    world.tick_safe_mode = false;
    world.order_mutation_started = false;
    let entry = world.begin_tick_checkpoint();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_one_tick_inner(
            world,
            tick_index,
            &mut observer,
            &mut bot_observer,
            &mut scheduler_observer,
        );
    }));
    match outcome {
        Ok(()) => {
            world.tick_safe_mode = false;
            world.order_mutation_started = false;
            world.finish_tick_checkpoint(tick_index, entry);
        }
        Err(payload) => {
            if payload
                .downcast_ref::<crate::market::orders::OrderAtomicityAbort>()
                .is_some()
            {
                let Some((snapshot, meta)) = world.take_tick_checkpoint_for_rollback() else {
                    world.tick_safe_mode = false;
                    world.order_mutation_started = false;
                    std::panic::resume_unwind(payload);
                };
                let restored = (*snapshot).clone();
                *world = restored;
                for (index, record) in meta.records.iter().enumerate() {
                    let mut noop_stage = |_: DeadlineStage, _: TickStagePhase| {};
                    let mut noop_bot = |_: BotStage, _: TickStagePhase| {};
                    let mut noop_scheduler =
                        |_: SchedulerStep, _: TickStagePhase, _: Option<BotVenue>, _: &str| {};
                    run_one_tick_inner(
                        world,
                        record.tick_index,
                        &mut noop_stage,
                        &mut noop_bot,
                        &mut noop_scheduler,
                    );
                    let next_scalar = meta
                        .records
                        .get(index.saturating_add(1))
                        .map_or(&entry.scalars, |next| &next.entry);
                    next_scalar.restore(world);
                }
                entry.scalars.restore(world);
                world.tick_safe_mode = true;
                world.order_mutation_started = false;
                let retry = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_one_tick_inner(
                        world,
                        tick_index,
                        &mut observer,
                        &mut bot_observer,
                        &mut scheduler_observer,
                    );
                }));
                world.tick_safe_mode = false;
                world.order_mutation_started = false;
                match retry {
                    Ok(()) => {
                        world.finish_tick_checkpoint_after_rollback(
                            snapshot, meta, tick_index, entry,
                        );
                    }
                    Err(payload) => {
                        world.clear_tick_checkpoint();
                        std::panic::resume_unwind(payload);
                    }
                }
            } else {
                world.tick_safe_mode = false;
                world.order_mutation_started = false;
                world.clear_tick_checkpoint();
                std::panic::resume_unwind(payload);
            }
        }
    }
}

#[inline]
fn run_observed_stage<F, H>(
    world: &mut World,
    tick_index: u64,
    observer: &mut F,
    stage: DeadlineStage,
    hook: H,
) where
    F: FnMut(DeadlineStage, TickStagePhase),
    H: FnOnce(&mut World),
{
    observer(stage, TickStagePhase::Start);
    world.run_deadline_stage(stage, tick_index, hook);
    observer(stage, TickStagePhase::End);
}

fn run_one_tick_inner<F, B, S>(
    world: &mut World,
    tick_index: u64,
    observer: &mut F,
    bot_observer: &mut B,
    scheduler_observer: &mut S,
) where
    F: FnMut(DeadlineStage, TickStagePhase),
    B: FnMut(BotStage, TickStagePhase),
    S: FnMut(SchedulerStep, TickStagePhase, Option<BotVenue>, &str),
{
    world.inventory.ensure_owner_index();
    let tick_ms = world.rules.tick_ms.max(1);
    let tick_end_ms = i64::try_from(tick_index.saturating_add(1))
        .unwrap_or(i64::MAX)
        .saturating_mul(tick_ms);
    run_observed_stage(world, tick_index, observer, DeadlineStage::Calendar, |w| {
        run_boundaries(w, tick_end_ms);
    });
    run_observed_stage(world, tick_index, observer, DeadlineStage::Venues, |w| {
        w.on_venues_tick(tick_end_ms);
    });
    run_observed_stage(world, tick_index, observer, DeadlineStage::Bots, |w| {
        w.on_sim_bots_actions_observed_with_scheduler(
            tick_end_ms,
            |stage, phase| {
                bot_observer(stage, phase);
            },
            |step, phase, venue, archetype| {
                scheduler_observer(step, phase, venue, archetype);
            },
        );
    });
    run_observed_stage(world, tick_index, observer, DeadlineStage::Vault, |w| {
        w.on_vault_tick(tick_end_ms);
    });
    run_observed_stage(world, tick_index, observer, DeadlineStage::Credit, |w| {
        w.on_credit_tick(tick_end_ms);
    });
    run_observed_stage(world, tick_index, observer, DeadlineStage::Market, |w| {
        w.on_market_tick(tick_end_ms);
    });
    run_observed_stage(
        world,
        tick_index,
        observer,
        DeadlineStage::WorldEvents,
        |w| {
            w.on_world_events_tick(tick_end_ms);
        },
    );
    run_observed_stage(
        world,
        tick_index,
        observer,
        DeadlineStage::Predictions,
        |w| {
            w.on_predictions_tick(tick_end_ms);
            w.on_instruments_tick(tick_end_ms);
        },
    );
    run_observed_stage(world, tick_index, observer, DeadlineStage::Regime, |w| {
        w.on_sim_regime_tick(tick_end_ms);
        w.on_forecasts_tick(tick_end_ms);
        w.on_instruments_tick(tick_end_ms);
    });
    run_observed_stage(world, tick_index, observer, DeadlineStage::Watchlist, |w| {
        w.on_sim_watchlist_tick(tick_end_ms);
    });
    run_observed_stage(
        world,
        tick_index,
        observer,
        DeadlineStage::Maintenance,
        |w| {
            w.on_sim_bots_maintenance(tick_end_ms);
        },
    );
    run_observed_stage(world, tick_index, observer, DeadlineStage::Office, |w| {
        w.on_office_tick(tick_end_ms);
    });
    run_observed_stage(
        world,
        tick_index,
        observer,
        DeadlineStage::Progression,
        |w| {
            w.on_progression_tick(tick_end_ms);
        },
    );
    world.ticks_processed = world.ticks_processed.saturating_add(1);
}

/// Advances `ticks` consecutive game ticks on `world` using `context`.
///
/// The batch end `world.world_time_ms` is set by the caller (Task 4 clock
/// contract); inside each tick `world.world_time_ms` is temporarily set to
/// the tick boundary timestamp so every hook/print observes exact tick time,
/// then restored to the batch end after the loop.
pub fn advance_ticks_with_context(world: &mut World, ticks: u64, context: &SimContext) -> SimDelta {
    advance_ticks_with_context_observed(world, ticks, context, |_, _| {})
}

/// Observed variant of [`advance_ticks_with_context`]: runs the same batch
/// (including `tick_in_progress` batch state) while forwarding every stage
/// boundary to `observer`.
pub fn advance_ticks_with_context_observed<F>(
    world: &mut World,
    ticks: u64,
    context: &SimContext,
    observer: F,
) -> SimDelta
where
    F: FnMut(DeadlineStage, TickStagePhase),
{
    advance_ticks_with_context_observed_with_bot_observer(
        world,
        ticks,
        context,
        observer,
        |_, _| {},
    )
}

/// Observed variant of [`advance_ticks_with_context`] that forwards both
/// [`DeadlineStage`] and [`BotStage`] boundaries from the same tick run.
pub fn advance_ticks_with_context_observed_with_bot_observer<F, B>(
    world: &mut World,
    ticks: u64,
    context: &SimContext,
    observer: F,
    bot_observer: B,
) -> SimDelta
where
    F: FnMut(DeadlineStage, TickStagePhase),
    B: FnMut(BotStage, TickStagePhase),
{
    advance_ticks_with_context_observed_with_scheduler(
        world,
        ticks,
        context,
        observer,
        bot_observer,
        |_, _, _, _| {},
    )
}

/// Observed variant of [`advance_ticks_with_context`] that forwards
/// [`DeadlineStage`], [`BotStage`] and [`SchedulerStep`] boundaries from the
/// same tick run.
pub fn advance_ticks_with_context_observed_with_scheduler<F, B, S>(
    world: &mut World,
    ticks: u64,
    _context: &SimContext,
    mut observer: F,
    mut bot_observer: B,
    mut scheduler_observer: S,
) -> SimDelta
where
    F: FnMut(DeadlineStage, TickStagePhase),
    B: FnMut(BotStage, TickStagePhase),
    S: FnMut(SchedulerStep, TickStagePhase, Option<BotVenue>, &str),
{
    if ticks == 0 {
        return SimDelta::default();
    }
    let tick_ms = world.rules.tick_ms.max(1);
    let batch_end_ms = world.world_time_ms;
    let end_tick = u64::try_from(batch_end_ms.div_euclid(tick_ms)).unwrap_or(0);
    let first_tick = end_tick.saturating_sub(ticks);
    let tape_start = world.tape.next_id;
    let resolved_start = world.predictions.resolved_markets;
    let liquidations_start = world.credit.total_liquidations;
    world.tick_in_progress = true;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for index in 0..ticks {
            let tick_index = first_tick.saturating_add(index);
            let tick_end_ms = i64::try_from(tick_index.saturating_add(1))
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms);
            world.world_time_ms = tick_end_ms;
            run_one_tick_observed_with_scheduler(
                world,
                tick_index,
                &mut observer,
                &mut bot_observer,
                &mut scheduler_observer,
            );
        }
        world.world_time_ms = batch_end_ms;
    }));
    world.tick_in_progress = false;
    world.tick_safe_mode = false;
    world.order_mutation_started = false;
    if let Err(payload) = outcome {
        std::panic::resume_unwind(payload);
    }
    SimDelta {
        ticks,
        tape_prints: world.tape.next_id.saturating_sub(tape_start),
        predictions_resolved: world
            .predictions
            .resolved_markets
            .saturating_sub(resolved_start),
        liquidations: world
            .credit
            .total_liquidations
            .saturating_sub(liquidations_start),
        ticks_processed: world.ticks_processed,
        revision: world.revision,
    }
}

/// Processes `ticks` consecutive game ticks on `world`.
pub fn advance_ticks(world: &mut World, ticks: u64) {
    let _ = advance_ticks_with_context(world, ticks, &SimContext::default());
}
