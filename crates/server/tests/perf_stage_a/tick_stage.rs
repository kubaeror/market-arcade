use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use domain::enums::Difficulty;
use engine::sim::{
    BotStage, DeadlineStage, SimContext, TickStagePhase, advance_ticks_with_context_observed,
    advance_ticks_with_context_observed_with_bot_observer,
};
use engine::world::World;

use super::support::*;

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_seed_730_tick_breakdown_and_snapshot_profile() {
    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    println!("perf_stage_a: seed=730 active_agents={active_agents}");

    let profile = world
        .create_profile("Stage A Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    let ticks_before = world.ticks_processed;

    let mut tick_durations: Vec<Duration> = Vec::with_capacity(TICKS);
    for tick_index in 1..=TICKS {
        let tick_start = Instant::now();
        let summary = world.advance_ticks(1);
        let elapsed = tick_start.elapsed();
        assert_eq!(summary.ticks, 1, "tick {tick_index}");
        tick_durations.push(elapsed);
        if SNAPSHOT_AT.contains(&tick_index) {
            report_snapshot(&world, tick_index);
        }
    }
    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(TICKS).unwrap_or(u64::MAX)),
        "all 900 ticks must be processed"
    );

    let mut sorted = tick_durations.clone();
    sorted.sort_unstable();
    let min = sorted.first().copied().unwrap_or_default();
    let max = sorted.last().copied().unwrap_or_default();
    let mean = mean_ms(&tick_durations);
    let p50 = percentile(&sorted, 50);
    let p95 = percentile(&sorted, 95);
    let p99 = percentile(&sorted, 99);
    assert!(min <= p50 && p50 <= p95 && p95 <= p99 && p99 <= max);
    assert!(mean >= to_ms(min) - f64::EPSILON && mean <= to_ms(max) + f64::EPSILON);
    println!(
        "perf_stage_a: ticks={TICKS} tick_mean_ms={mean:.3} tick_min_ms={:.3} tick_p50_ms={:.3} tick_p95_ms={:.3} tick_p99_ms={:.3} tick_max_ms={:.3}",
        to_ms(min),
        to_ms(p50),
        to_ms(p95),
        to_ms(p99),
        to_ms(max)
    );

    let first_100 = &tick_durations[..100];
    let last_100 = &tick_durations[TICKS - 100..];
    let first_100_mean = mean_ms(first_100);
    let last_100_mean = mean_ms(last_100);
    let mut first_sorted = first_100.to_vec();
    first_sorted.sort_unstable();
    let mut last_sorted = last_100.to_vec();
    last_sorted.sort_unstable();
    println!(
        "perf_stage_a: first_100_mean_ms={first_100_mean:.3} first_100_p50_ms={:.3} first_100_p95_ms={:.3} last_100_mean_ms={last_100_mean:.3} last_100_p50_ms={:.3} last_100_p95_ms={:.3} trend_ratio={:.3}",
        to_ms(percentile(&first_sorted, 50)),
        to_ms(percentile(&first_sorted, 95)),
        to_ms(percentile(&last_sorted, 50)),
        to_ms(percentile(&last_sorted, 95)),
        if first_100_mean > 0.0 {
            last_100_mean / first_100_mean
        } else {
            0.0
        }
    );

    let total_elapsed = overall_start.elapsed();
    assert!(
        total_elapsed.as_secs() <= SANITY_TIMEOUT_SECS,
        "stage A benchmark exceeded sanity timeout of {SANITY_TIMEOUT_SECS}s: {total_elapsed:?}"
    );
    println!("perf_stage_a: total_elapsed_ms={:.3}", to_ms(total_elapsed));
}

fn measure_clone_mean_ms(world: &World) -> f64 {
    let mut total = Duration::ZERO;
    for _ in 0..10 {
        let start = Instant::now();
        let copy = black_box(world.clone());
        total = total.saturating_add(start.elapsed());
        black_box(copy);
    }
    to_ms(total) / 10.0
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines, clippy::type_complexity)]
fn perf_stage_a_stage_timing_200_ticks() {
    const STAGE_TICKS: usize = 200;
    const TREND_WINDOW: usize = 50;
    const {
        assert!(
            TREND_WINDOW > 0 && STAGE_TICKS >= TREND_WINDOW * 2,
            "stage timing needs non-overlapping first/last trend windows"
        );
    }

    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    let profile = world
        .create_profile("Stage A Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    println!("perf_stage_a_stage: seed=730 active_agents={active_agents} ticks={STAGE_TICKS}");

    let clone_start_ms = measure_clone_mean_ms(&world);
    let ticks_before = world.ticks_processed;
    let tick_ms = world.rules.tick_ms.max(1);
    let mut samples: BTreeMap<DeadlineStage, Vec<Duration>> = BTreeMap::new();
    let mut first_sums: BTreeMap<DeadlineStage, f64> = BTreeMap::new();
    let mut last_sums: BTreeMap<DeadlineStage, f64> = BTreeMap::new();
    let overall_start = Instant::now();

    for tick in 0..STAGE_TICKS {
        world.world_time_ms = world.world_time_ms.saturating_add(tick_ms);
        let mut tick_durations: BTreeMap<DeadlineStage, Duration> = BTreeMap::new();
        let mut pending: Option<(DeadlineStage, Instant)> = None;
        let summary = advance_ticks_with_context_observed(
            &mut world,
            1,
            &SimContext::default(),
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    // A safe-mode retry may emit a new Start without an End for
                    // the aborted attempt; restart timing for the retry.
                    pending = Some((stage, Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_stage, started) = pending.take().expect("End without Start");
                    assert_eq!(started_stage, stage, "mismatched stage End");
                    tick_durations.insert(stage, started.elapsed());
                }
            },
        );
        assert!(pending.is_none(), "missing End after tick {tick}");
        assert_eq!(summary.ticks, 1, "tick {tick}");
        // The observed batch runner executes pure stage hooks directly;
        // mirror production's single per-tick revision bump.
        world.revision = world.revision.saturating_add(1);
        for stage in DeadlineStage::ALL {
            let duration = tick_durations
                .remove(&stage)
                .unwrap_or_else(|| panic!("stage {stage:?} missing in tick {tick}"));
            samples.entry(stage).or_default().push(duration);
            if tick < TREND_WINDOW {
                *first_sums.entry(stage).or_insert(0.0) += to_ms(duration);
            }
            if tick >= STAGE_TICKS - TREND_WINDOW {
                *last_sums.entry(stage).or_insert(0.0) += to_ms(duration);
            }
        }
        assert!(tick_durations.is_empty(), "unexpected extra stage events");
    }
    let elapsed = overall_start.elapsed();
    let clone_end_ms = measure_clone_mean_ms(&world);

    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(STAGE_TICKS).unwrap_or(u64::MAX)),
        "all {STAGE_TICKS} ticks must be processed"
    );
    assert_eq!(samples.len(), DeadlineStage::ALL.len());
    let window_count = f64::from(u32::try_from(TREND_WINDOW).expect("trend window fits u32"));
    let mut rows: Vec<(
        DeadlineStage,
        usize,
        f64,
        Duration,
        Duration,
        Duration,
        Duration,
        f64,
        f64,
    )> = Vec::with_capacity(DeadlineStage::ALL.len());
    let mut stage_mean_sum_ms = 0.0_f64;
    for stage in DeadlineStage::ALL {
        let durations = samples.remove(&stage).expect("stage samples");
        assert_eq!(durations.len(), STAGE_TICKS, "stage {stage:?} sample count");
        let mut sorted = durations.clone();
        sorted.sort_unstable();
        let mean = mean_ms(&durations);
        assert!(mean.is_finite() && mean >= 0.0);
        stage_mean_sum_ms += mean;
        let p50 = percentile(&sorted, 50);
        let p95 = percentile(&sorted, 95);
        let p99 = percentile(&sorted, 99);
        let max = sorted.last().copied().unwrap_or_default();
        assert!(p50 <= p95 && p95 <= p99 && p99 <= max);
        let first50 = first_sums
            .remove(&stage)
            .unwrap_or_else(|| panic!("stage {stage:?} missing first trend window"))
            / window_count;
        let last50 = last_sums
            .remove(&stage)
            .unwrap_or_else(|| panic!("stage {stage:?} missing last trend window"))
            / window_count;
        assert!(first50.is_finite() && last50.is_finite());
        rows.push((
            stage,
            durations.len(),
            mean,
            p50,
            p95,
            p99,
            max,
            first50,
            last50,
        ));
    }
    rows.sort_by(|left, right| right.2.total_cmp(&left.2));
    for (stage, count, mean, p50, p95, p99, max, first50, last50) in rows {
        assert!(count > 0);
        println!(
            "perf_stage_a_stage: stage={} ticks={} mean_ms={:.3} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3} first50_mean_ms={:.3} last50_mean_ms={:.3}",
            stage.as_str(),
            count,
            mean,
            to_ms(p50),
            to_ms(p95),
            to_ms(p99),
            to_ms(max),
            first50,
            last50
        );
    }
    let clone_ms = f64::midpoint(clone_start_ms, clone_end_ms);
    let elapsed_mean_ms =
        to_ms(elapsed) / f64::from(u32::try_from(STAGE_TICKS).expect("stage ticks fit u32"));
    println!(
        "perf_stage_a_stage: clone_calls=10 clone_ms={clone_ms:.3} clone_start_mean_ms={clone_start_ms:.3} clone_end_mean_ms={clone_end_ms:.3}"
    );
    println!(
        "perf_stage_a_stage: stage_sum_mean_ms={stage_mean_sum_ms:.3} elapsed_mean_ms={elapsed_mean_ms:.3} outside_stages_mean_ms={:.3}",
        elapsed_mean_ms - stage_mean_sum_ms
    );
    println!("perf_stage_a_stage: total_elapsed_ms={:.3}", to_ms(elapsed));
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines, clippy::type_complexity)]
fn perf_stage_a_bots_substage_200_ticks() {
    const BOT_TICKS: usize = 200;
    const TREND_WINDOW: usize = 50;
    const {
        assert!(
            TREND_WINDOW > 0 && BOT_TICKS >= TREND_WINDOW * 2,
            "bot substage timing needs non-overlapping first/last trend windows"
        );
    }

    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    let profile = world
        .create_profile("Stage A Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    println!("perf_stage_a_bots: seed=730 active_agents={active_agents} ticks={BOT_TICKS}");

    let ticks_before = world.ticks_processed;
    let tick_ms = world.rules.tick_ms.max(1);
    let mut samples: BTreeMap<BotStage, Vec<Duration>> = BTreeMap::new();
    let mut first_sums: BTreeMap<BotStage, f64> = BTreeMap::new();
    let mut last_sums: BTreeMap<BotStage, f64> = BTreeMap::new();
    let mut bots_totals: Vec<Duration> = Vec::with_capacity(BOT_TICKS);
    let mut substage_sums: Vec<Duration> = Vec::with_capacity(BOT_TICKS);
    let mut residuals: Vec<Duration> = Vec::with_capacity(BOT_TICKS);
    let overall_start = Instant::now();

    for tick in 0..BOT_TICKS {
        world.world_time_ms = world.world_time_ms.saturating_add(tick_ms);
        let mut tick_durations: BTreeMap<BotStage, Duration> = BTreeMap::new();
        let mut pending_bot: Option<(BotStage, Instant)> = None;
        let mut pending_stage: Option<(DeadlineStage, Instant)> = None;
        let mut bots_stage_duration: Option<Duration> = None;
        let summary = advance_ticks_with_context_observed_with_bot_observer(
            &mut world,
            1,
            &SimContext::default(),
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    // Retry-safe: an aborted attempt's unterminated Start is
                    // replaced by the retry's Start.
                    pending_stage = Some((stage, Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_stage, started) = pending_stage.take().expect("End without Start");
                    assert_eq!(started_stage, stage, "mismatched stage End");
                    if started_stage == DeadlineStage::Bots {
                        bots_stage_duration = Some(started.elapsed());
                    }
                }
            },
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    // Retry-safe: replace any unterminated bot-stage Start.
                    pending_bot = Some((stage, Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_stage, started) =
                        pending_bot.take().expect("bot End without Start");
                    assert_eq!(started_stage, stage, "mismatched bot stage End");
                    tick_durations.insert(stage, started.elapsed());
                }
            },
        );
        assert!(
            pending_stage.is_none(),
            "missing stage End after tick {tick}"
        );
        assert!(pending_bot.is_none(), "missing bot End after tick {tick}");
        assert_eq!(summary.ticks, 1, "tick {tick}");
        // The observed batch runner executes pure stage hooks directly;
        // mirror production's single per-tick revision bump.
        world.revision = world.revision.saturating_add(1);

        let bots_total =
            bots_stage_duration.unwrap_or_else(|| panic!("bots stage missing in tick {tick}"));
        let mut substage_sum = Duration::ZERO;
        for stage in BotStage::ALL {
            let duration = tick_durations
                .remove(&stage)
                .unwrap_or_else(|| panic!("bot stage {stage:?} missing in tick {tick}"));
            substage_sum = substage_sum.saturating_add(duration);
            samples.entry(stage).or_default().push(duration);
            if tick < TREND_WINDOW {
                *first_sums.entry(stage).or_insert(0.0) += to_ms(duration);
            }
            if tick >= BOT_TICKS - TREND_WINDOW {
                *last_sums.entry(stage).or_insert(0.0) += to_ms(duration);
            }
        }
        assert!(
            tick_durations.is_empty(),
            "unexpected extra bot stage events"
        );
        bots_totals.push(bots_total);
        substage_sums.push(substage_sum);
        residuals.push(bots_total.checked_sub(substage_sum).unwrap_or_else(|| {
            panic!(
                "bot substage sum {substage_sum:?} exceeded Bots total {bots_total:?} on tick {tick}"
            )
        }));
    }
    let elapsed = overall_start.elapsed();

    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(BOT_TICKS).unwrap_or(u64::MAX)),
        "all {BOT_TICKS} ticks must be processed"
    );
    assert_eq!(samples.len(), BotStage::ALL.len());
    let window_count = f64::from(u32::try_from(TREND_WINDOW).expect("trend window fits u32"));
    let mut rows: Vec<(
        BotStage,
        usize,
        f64,
        Duration,
        Duration,
        Duration,
        Duration,
        f64,
        f64,
    )> = Vec::with_capacity(BotStage::ALL.len());
    for stage in BotStage::ALL {
        let durations = samples.remove(&stage).expect("bot stage samples");
        assert_eq!(
            durations.len(),
            BOT_TICKS,
            "bot stage {stage:?} sample count"
        );
        let mut sorted = durations.clone();
        sorted.sort_unstable();
        let mean = mean_ms(&durations);
        assert!(mean.is_finite() && mean >= 0.0);
        let p50 = percentile(&sorted, 50);
        let p95 = percentile(&sorted, 95);
        let p99 = percentile(&sorted, 99);
        let max = sorted.last().copied().unwrap_or_default();
        assert!(p50 <= p95 && p95 <= p99 && p99 <= max);
        let first50 = first_sums
            .remove(&stage)
            .unwrap_or_else(|| panic!("bot stage {stage:?} missing first trend window"))
            / window_count;
        let last50 = last_sums
            .remove(&stage)
            .unwrap_or_else(|| panic!("bot stage {stage:?} missing last trend window"))
            / window_count;
        assert!(first50.is_finite() && last50.is_finite());
        rows.push((
            stage,
            durations.len(),
            mean,
            p50,
            p95,
            p99,
            max,
            first50,
            last50,
        ));
    }
    rows.sort_by(|left, right| right.2.total_cmp(&left.2));
    for (stage, count, mean, p50, p95, p99, max, first50, last50) in rows {
        assert!(count > 0);
        println!(
            "perf_stage_a_bots: stage={} ticks={} mean_ms={:.3} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3} first50_mean_ms={:.3} last50_mean_ms={:.3}",
            stage.as_str(),
            count,
            mean,
            to_ms(p50),
            to_ms(p95),
            to_ms(p99),
            to_ms(max),
            first50,
            last50
        );
    }

    let mut sorted_totals = bots_totals.clone();
    sorted_totals.sort_unstable();
    let total_mean = mean_ms(&bots_totals);
    let total_max = sorted_totals.last().copied().unwrap_or_default();
    println!(
        "perf_stage_a_bots: bots_total ticks={} mean_ms={:.3} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3}",
        bots_totals.len(),
        total_mean,
        to_ms(percentile(&sorted_totals, 50)),
        to_ms(percentile(&sorted_totals, 95)),
        to_ms(percentile(&sorted_totals, 99)),
        to_ms(total_max)
    );
    println!(
        "perf_stage_a_bots: substages_sum_mean_ms={:.3} residual_mean_ms={:.3}",
        mean_ms(&substage_sums),
        mean_ms(&residuals)
    );
    println!("perf_stage_a_bots: total_elapsed_ms={:.3}", to_ms(elapsed));
}
