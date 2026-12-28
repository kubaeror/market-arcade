//! Scheduler step observer contract: balanced `(SchedulerStep, Start/End)`
//! pairs with venue/archetype labels, one Finalize per tick, no nesting, and
//! an identical world snapshot when the scheduler observer is a no-op.

use domain::enums::Difficulty;
use engine::sim::{
    BotVenue, SchedulerStep, SimContext, TickStagePhase, advance_ticks_with_context,
    advance_ticks_with_context_observed_with_scheduler, run_one_tick, run_one_tick_observed_full,
};
use engine::world::World;

mod common;

const T0: i64 = 1_700_006_400_000;

fn world() -> World {
    let (mut world, _catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Scheduler Observer", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    world.ensure_bots_initialized(T0);
    world
}

fn validate_tick_events(events: &[(SchedulerStep, TickStagePhase, Option<BotVenue>, String)]) {
    assert!(!events.is_empty(), "scheduler observer emitted no events");
    let mut open: Option<(SchedulerStep, Option<BotVenue>, String)> = None;
    let mut finalize_pairs = 0_usize;
    let mut execute_pairs = 0_usize;
    let mut post_pairs = 0_usize;
    for (step, phase, venue, archetype) in events {
        match phase {
            TickStagePhase::Start => {
                assert!(open.is_none(), "nested Start for {step:?} inside {open:?}");
                match step {
                    SchedulerStep::ExecuteAction => {
                        assert!(venue.is_some(), "ExecuteAction requires a venue");
                        assert!(!archetype.is_empty(), "ExecuteAction requires archetype");
                    }
                    SchedulerStep::PostAction => {
                        assert!(!archetype.is_empty(), "PostAction requires archetype");
                    }
                    SchedulerStep::Finalize => {
                        assert!(venue.is_none(), "Finalize must not carry a venue");
                        assert!(archetype.is_empty(), "Finalize must not carry archetype");
                    }
                }
                open = Some((*step, *venue, archetype.clone()));
            }
            TickStagePhase::End => {
                let (open_step, open_venue, open_archetype) = open
                    .take()
                    .unwrap_or_else(|| panic!("End without Start for {step:?}"));
                assert_eq!(open_step, *step, "mismatched scheduler step End");
                assert_eq!(open_venue, *venue, "mismatched scheduler venue End");
                assert_eq!(
                    open_archetype, *archetype,
                    "mismatched scheduler archetype End"
                );
                match step {
                    SchedulerStep::ExecuteAction => execute_pairs += 1,
                    SchedulerStep::PostAction => post_pairs += 1,
                    SchedulerStep::Finalize => finalize_pairs += 1,
                }
            }
        }
    }
    assert!(open.is_none(), "unclosed scheduler step {open:?}");
    assert_eq!(finalize_pairs, 1, "exactly one Finalize pair per tick");
    assert!(
        execute_pairs > 0,
        "expected at least one ExecuteAction pair"
    );
    assert!(post_pairs > 0, "expected at least one PostAction pair");
    let last = events.last().expect("non-empty events");
    assert_eq!(last.0, SchedulerStep::Finalize, "Finalize must be last");
    assert_eq!(
        last.1,
        TickStagePhase::End,
        "final event must be Finalize End"
    );
}

#[test]
fn scheduler_observer_emits_balanced_pairs_with_labels_and_finalize_once_per_tick() {
    let mut world = world();
    for tick_index in 1..=2 {
        let mut events = Vec::new();
        run_one_tick_observed_full(
            &mut world,
            tick_index,
            |_, _| {},
            |_, _| {},
            |step, phase, venue, archetype| {
                events.push((step, phase, venue, archetype.to_string()));
            },
        );
        validate_tick_events(&events);
    }
}

#[test]
fn no_op_scheduler_observer_matches_unobserved_world_snapshot() {
    let mut observed = world();
    let mut baseline = observed.clone();

    run_one_tick_observed_full(&mut observed, 1, |_, _| {}, |_, _| {}, |_, _, _, _| {});
    run_one_tick(&mut baseline, 1);

    assert_eq!(
        observed.to_snapshot_value().expect("observed snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
    assert_eq!(observed.revision, baseline.revision);
    assert_eq!(observed.ticks_processed, baseline.ticks_processed);
}

#[test]
fn full_observed_batch_forwards_scheduler_events_and_matches_unobserved_batch() {
    let mut observed = world();
    let mut baseline = observed.clone();
    let mut scheduler_events = 0_usize;
    let observed_summary = advance_ticks_with_context_observed_with_scheduler(
        &mut observed,
        1,
        &SimContext::default(),
        |_, _| {},
        |_, _| {},
        |_, phase, _, _| {
            if phase == TickStagePhase::End {
                scheduler_events += 1;
            }
        },
    );
    let baseline_summary = advance_ticks_with_context(&mut baseline, 1, &SimContext::default());

    assert!(
        scheduler_events >= 3,
        "expected Execute/PostAction/Finalize End events"
    );
    assert_eq!(observed_summary, baseline_summary);
    assert_eq!(
        observed.to_snapshot_value().expect("observed snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
}
