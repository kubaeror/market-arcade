//! Tick stage observer contract: canonical stage order, no duplicate stage in
//! one tick run, and identical world snapshot compared to the unobserved path.

use engine::sim::{
    DeadlineStage, SimContext, TickStagePhase, advance_ticks_with_context,
    advance_ticks_with_context_observed, run_one_tick, run_one_tick_observed,
};
use engine::world::World;

mod common;

const T0: i64 = 1_700_006_400_000;

fn world() -> World {
    let (world, _catalog) = common::market_world(T0);
    world
}

fn expected_events() -> Vec<(DeadlineStage, TickStagePhase)> {
    DeadlineStage::ALL
        .into_iter()
        .flat_map(|stage| [(stage, TickStagePhase::Start), (stage, TickStagePhase::End)])
        .collect()
}

#[test]
fn observer_emits_start_end_for_all_stages_in_canonical_order() {
    let mut observed = world();
    let mut events = Vec::new();
    run_one_tick_observed(&mut observed, 1, |stage, phase| {
        events.push((stage, phase));
    });
    assert_eq!(events, expected_events());

    let mut seen = Vec::new();
    for (stage, phase) in &events {
        if *phase == TickStagePhase::Start {
            assert!(
                !seen.contains(stage),
                "duplicate stage {stage:?} in one tick"
            );
            seen.push(*stage);
        }
    }
    assert_eq!(seen, DeadlineStage::ALL.to_vec());

    events.clear();
    run_one_tick_observed(&mut observed, 2, |stage, phase| {
        events.push((stage, phase));
    });
    assert_eq!(events, expected_events());
}

#[test]
fn no_op_observer_matches_unobserved_world_snapshot() {
    let mut observed = world();
    run_one_tick_observed(&mut observed, 1, |_, _| {});

    let mut baseline = world();
    run_one_tick(&mut baseline, 1);

    assert_eq!(
        observed.to_snapshot_value().expect("observed snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
    assert_eq!(observed.revision, baseline.revision);
    assert_eq!(observed.ticks_processed, baseline.ticks_processed);
}

#[test]
fn observed_batch_matches_batch_world_and_emits_events() {
    let mut observed = world();
    let mut events = Vec::new();
    let observed_summary = advance_ticks_with_context_observed(
        &mut observed,
        1,
        &SimContext::default(),
        |stage, phase| events.push((stage, phase)),
    );
    assert_eq!(events, expected_events());

    let mut baseline = world();
    let baseline_summary = advance_ticks_with_context(&mut baseline, 1, &SimContext::default());
    assert_eq!(observed_summary, baseline_summary);
    assert_eq!(
        observed.to_snapshot_value().expect("observed snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
}
