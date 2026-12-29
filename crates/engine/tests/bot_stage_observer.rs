//! Bot substage observer contract: six complete Start/End pairs in execution
//! order for the normal bot path and an identical world snapshot when the
//! observer is a no-op.

use domain::enums::Difficulty;
use engine::sim::{
    BotStage, SimContext, TickStagePhase, advance_ticks_with_context,
    advance_ticks_with_context_observed_with_bot_observer, run_one_tick,
    run_one_tick_observed_with_bot_observer,
};
use engine::world::World;

mod common;

const T0: i64 = 1_700_006_400_000;

fn world() -> World {
    let (mut world, _catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Bot Observer", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    world.ensure_bots_initialized(T0);
    world
}

fn expected_bot_events() -> Vec<(BotStage, TickStagePhase)> {
    BotStage::ALL
        .into_iter()
        .flat_map(|stage| [(stage, TickStagePhase::Start), (stage, TickStagePhase::End)])
        .collect()
}

#[test]
fn bot_observer_emits_six_start_end_pairs_in_execution_order() {
    let mut observed = world();
    let mut events = Vec::new();
    run_one_tick_observed_with_bot_observer(
        &mut observed,
        1,
        |_, _| {},
        |stage, phase| events.push((stage, phase)),
    );
    assert_eq!(events, expected_bot_events());

    let mut seen = Vec::new();
    let mut open: Option<BotStage> = None;
    for (stage, phase) in &events {
        match phase {
            TickStagePhase::Start => {
                assert!(open.is_none(), "nested Start for {stage:?} inside {open:?}");
                assert!(
                    !seen.contains(stage),
                    "duplicate bot stage {stage:?} in one tick"
                );
                seen.push(*stage);
                open = Some(*stage);
            }
            TickStagePhase::End => {
                assert_eq!(open, Some(*stage), "mismatched End for {stage:?}");
                open = None;
            }
        }
    }
    assert!(open.is_none(), "unclosed bot stage {open:?}");
    assert_eq!(seen, BotStage::ALL.to_vec());

    events.clear();
    run_one_tick_observed_with_bot_observer(
        &mut observed,
        2,
        |_, _| {},
        |stage, phase| events.push((stage, phase)),
    );
    assert_eq!(events, expected_bot_events());
}

#[test]
fn no_op_bot_observer_matches_unobserved_world_snapshot() {
    let mut observed = world();
    let mut baseline = observed.clone();

    run_one_tick_observed_with_bot_observer(&mut observed, 1, |_, _| {}, |_, _| {});
    run_one_tick(&mut baseline, 1);

    assert_eq!(
        observed.to_snapshot_value().expect("observed snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
    assert_eq!(observed.revision, baseline.revision);
    assert_eq!(observed.ticks_processed, baseline.ticks_processed);
}

#[test]
fn with_bot_observer_batch_emits_bot_events_and_matches_unobserved_batch() {
    let mut observed = world();
    let mut baseline = observed.clone();
    let mut deadline_events = 0_usize;
    let mut bot_events = Vec::new();
    let observed_summary = advance_ticks_with_context_observed_with_bot_observer(
        &mut observed,
        1,
        &SimContext::default(),
        |_, _| deadline_events += 1,
        |stage, phase| bot_events.push((stage, phase)),
    );
    let baseline_summary = advance_ticks_with_context(&mut baseline, 1, &SimContext::default());

    assert_eq!(deadline_events, engine::sim::DeadlineStage::ALL.len() * 2);
    assert_eq!(bot_events, expected_bot_events());
    assert_eq!(observed_summary, baseline_summary);
    assert_eq!(
        observed.to_snapshot_value().expect("observed snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
}
