//! Stage A performance benchmark (ignored by default). Run in release mode:
//!
//! ```sh
//! cargo test --release --locked -p server --test perf_stage_a -- --ignored --nocapture
//! ```
//!
//! Uses the full repository `data/` catalog/content with seed 730 (config
//! population enabled = 1000 active agents), a Standard profile with an active
//! session, 900 single ticks, tick latency percentiles/trend and snapshot
//! sizes/timings at ~100 and ~900 ticks.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use domain::enums::{Difficulty, TradePlatform};
use engine::sim::{
    BotStage, BotVenue, DeadlineStage, SchedulerStep, SimContext, TickStagePhase,
    advance_ticks_with_context_observed, advance_ticks_with_context_observed_full,
    advance_ticks_with_context_observed_with_scheduler,
};
use engine::world::{World, initialize_new_world};
use server::bootstrap::{default_data_dir, load_catalog_data, load_content_data};

const DAY_MS: i64 = 86_400_000;
const T0: i64 = 7 * DAY_MS * 1000;
const TICKS: usize = 900;
const SNAPSHOT_AT: [usize; 2] = [100, 900];
const SANITY_TIMEOUT_SECS: u64 = 900;

fn load_world() -> World {
    let data_dir = default_data_dir();
    let catalog = load_catalog_data(&data_dir).expect("catalog");
    let content = load_content_data(&data_dir.join("content")).expect("content");
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

fn to_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn percentile(sorted: &[Duration], pct: usize) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let rank = (pct.saturating_mul(sorted.len())).div_ceil(100).max(1);
    sorted[(rank - 1).min(sorted.len() - 1)]
}

fn mean_ms(slice: &[Duration]) -> f64 {
    if slice.is_empty() {
        return 0.0;
    }
    let total_ms: f64 = slice.iter().map(|duration| to_ms(*duration)).sum();
    let count = f64::from(u32::try_from(slice.len()).unwrap_or(u32::MAX).max(1));
    total_ms / count
}

fn report_component_times(name: &str, durations: &[Duration], extra: &str) {
    assert!(!durations.is_empty(), "component {name} has no samples");
    let mut sorted = durations.to_vec();
    sorted.sort_unstable();
    let mean = mean_ms(durations);
    let p50 = percentile(&sorted, 50);
    let p95 = percentile(&sorted, 95);
    let max = sorted.last().copied().unwrap_or_default();
    assert!(mean.is_finite() && mean >= 0.0, "invalid mean for {name}");
    for duration in durations {
        let elapsed_ms = to_ms(*duration);
        assert!(
            elapsed_ms.is_finite() && elapsed_ms >= 0.0,
            "invalid duration for {name}: {elapsed_ms}"
        );
    }
    println!(
        "perf_stage_a_vault: component={name} count={} mean_ms={mean:.4} p50_ms={:.4} p95_ms={:.4} max_ms={:.4} {extra}",
        durations.len(),
        to_ms(p50),
        to_ms(p95),
        to_ms(max),
    );
}

fn report_snapshot(world: &World, ticks: usize) {
    let value_start = Instant::now();
    let value = world.to_snapshot_value().expect("snapshot value");
    let to_value_ms = to_ms(value_start.elapsed());

    let fingerprint_start = Instant::now();
    let (fingerprint, fingerprint_bytes) =
        server::snapshot::snapshot_fingerprint_with_len(&value).expect("fingerprint snapshot");
    let fingerprint_ms = to_ms(fingerprint_start.elapsed());

    let encode_start = Instant::now();
    let encoded = persistence::encode_world_snapshot(world).expect("encode world snapshot");
    let encode_ms = to_ms(encode_start.elapsed());

    let decode_start = Instant::now();
    let decoded = persistence::decode_world_snapshot(&encoded).expect("decode world snapshot");
    let decode_ms = to_ms(decode_start.elapsed());

    assert_eq!(
        decoded.revision, world.revision,
        "decoded revision mismatch"
    );
    assert_eq!(
        decoded.world_time_ms, world.world_time_ms,
        "decoded world_time_ms mismatch"
    );
    assert_eq!(
        decoded.ticks_processed, world.ticks_processed,
        "decoded ticks_processed mismatch"
    );
    assert!(fingerprint != 0, "snapshot fingerprint must be non-zero");
    assert!(
        fingerprint_bytes > 0,
        "snapshot JSON bytes must be positive"
    );
    assert!(!encoded.is_empty(), "compressed snapshot must not be empty");
    assert!(
        u64::try_from(encoded.len()).unwrap_or(u64::MAX) < 32 * 1024 * 1024,
        "compressed snapshot unexpectedly large: {} bytes",
        encoded.len()
    );
    println!(
        "perf_stage_a: snapshot_ticks={ticks} snapshot_total_json_bytes={fingerprint_bytes} snapshot_compressed_bytes={} to_snapshot_value_ms={to_value_ms:.3} fingerprint_ms={fingerprint_ms:.3} encode_ms={encode_ms:.3} decode_ms={decode_ms:.3}",
        encoded.len()
    );

    let mut field_sizes: Vec<(String, usize)> = BTreeMap::from_iter(
        value
            .as_object()
            .expect("snapshot value is object")
            .iter()
            .map(|(key, field)| {
                let bytes = serde_json::to_vec(field).expect("encode snapshot field");
                (key.clone(), bytes.len())
            }),
    )
    .into_iter()
    .collect();
    field_sizes.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    for (rank, (field, bytes)) in field_sizes.iter().take(15).enumerate() {
        println!(
            "perf_stage_a: snapshot_ticks={ticks} top_field_rank={} field={field} bytes={bytes}",
            rank + 1
        );
    }
}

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
#[allow(clippy::too_many_lines)]
fn perf_stage_a_stage_timing_200_ticks() {
    const STAGE_TICKS: usize = 200;
    const TREND_WINDOW: usize = 50;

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
                    assert!(pending.is_none(), "nested Start for {stage:?}");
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
    let window_count = f64::from(u32::try_from(TREND_WINDOW).unwrap_or(u32::MAX).max(1));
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
    for stage in DeadlineStage::ALL {
        let durations = samples.remove(&stage).expect("stage samples");
        assert!(!durations.is_empty(), "stage {stage:?} has no samples");
        let mut sorted = durations.clone();
        sorted.sort_unstable();
        let mean = mean_ms(&durations);
        assert!(mean.is_finite() && mean >= 0.0);
        let p50 = percentile(&sorted, 50);
        let p95 = percentile(&sorted, 95);
        let p99 = percentile(&sorted, 99);
        let max = sorted.last().copied().unwrap_or_default();
        assert!(p50 <= p95 && p95 <= p99 && p99 <= max);
        let first50 = first_sums.remove(&stage).unwrap_or(0.0) / window_count;
        let last50 = last_sums.remove(&stage).unwrap_or(0.0) / window_count;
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
    let clone_ms = (clone_start_ms + clone_end_ms) / 2.0;
    println!(
        "perf_stage_a_stage: clone_calls=10 clone_ms={clone_ms:.3} clone_start_mean_ms={clone_start_ms:.3} clone_end_mean_ms={clone_end_ms:.3}"
    );
    println!("perf_stage_a_stage: total_elapsed_ms={:.3}", to_ms(elapsed));
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_bots_substage_200_ticks() {
    const BOT_TICKS: usize = 200;
    const TREND_WINDOW: usize = 50;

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
        let summary = advance_ticks_with_context_observed_full(
            &mut world,
            1,
            &SimContext::default(),
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    assert!(pending_stage.is_none(), "nested Start for {stage:?}");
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
                    assert!(pending_bot.is_none(), "nested bot Start for {stage:?}");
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
        residuals.push(bots_total.saturating_sub(substage_sum));
    }
    let elapsed = overall_start.elapsed();

    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(BOT_TICKS).unwrap_or(u64::MAX)),
        "all {BOT_TICKS} ticks must be processed"
    );
    assert_eq!(samples.len(), BotStage::ALL.len());
    let window_count = f64::from(u32::try_from(TREND_WINDOW).unwrap_or(u32::MAX).max(1));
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
        assert!(!durations.is_empty(), "bot stage {stage:?} has no samples");
        let mut sorted = durations.clone();
        sorted.sort_unstable();
        let mean = mean_ms(&durations);
        assert!(mean.is_finite() && mean >= 0.0);
        let p50 = percentile(&sorted, 50);
        let p95 = percentile(&sorted, 95);
        let p99 = percentile(&sorted, 99);
        let max = sorted.last().copied().unwrap_or_default();
        assert!(p50 <= p95 && p95 <= p99 && p99 <= max);
        let first50 = first_sums.remove(&stage).unwrap_or(0.0) / window_count;
        let last50 = last_sums.remove(&stage).unwrap_or(0.0) / window_count;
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

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_scheduler_breakdown_200_ticks() {
    const SCHED_TICKS: usize = 200;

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
    println!("perf_stage_a_sched: seed=730 active_agents={active_agents} ticks={SCHED_TICKS}");

    let ticks_before = world.ticks_processed;
    let tick_ms = world.rules.tick_ms.max(1);
    let mut category_samples: BTreeMap<(SchedulerStep, Option<BotVenue>, String), Vec<Duration>> =
        BTreeMap::new();
    let mut step_samples: BTreeMap<SchedulerStep, Vec<Duration>> = BTreeMap::new();
    let mut scheduler_totals: Vec<Duration> = Vec::with_capacity(SCHED_TICKS);
    let mut residuals: Vec<Duration> = Vec::with_capacity(SCHED_TICKS);
    let mut finalize_count = 0_usize;
    let overall_start = Instant::now();

    for tick in 0..SCHED_TICKS {
        world.world_time_ms = world.world_time_ms.saturating_add(tick_ms);
        let mut scheduler_tick_duration: Option<Duration> = None;
        let mut pending_bot: Option<(BotStage, Instant)> = None;
        let mut pending_sched: Option<(SchedulerStep, Option<BotVenue>, String, Instant)> = None;
        let mut tick_step_sum = Duration::ZERO;
        let mut tick_finalize_count = 0_usize;
        let summary = advance_ticks_with_context_observed_with_scheduler(
            &mut world,
            1,
            &SimContext::default(),
            |_, _| {},
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    assert!(pending_bot.is_none(), "nested bot Start for {stage:?}");
                    pending_bot = Some((stage, Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_stage, started) =
                        pending_bot.take().expect("bot End without Start");
                    assert_eq!(started_stage, stage, "mismatched bot stage End");
                    if started_stage == BotStage::SchedulerTick {
                        scheduler_tick_duration = Some(started.elapsed());
                    }
                }
            },
            |step, phase, venue, archetype| match phase {
                TickStagePhase::Start => {
                    assert!(
                        pending_sched.is_none(),
                        "nested scheduler Start for {step:?}"
                    );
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
                    pending_sched = Some((step, venue, archetype.to_string(), Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_step, started_venue, started_arch, started) =
                        pending_sched.take().expect("scheduler End without Start");
                    assert_eq!(started_step, step, "mismatched scheduler step End");
                    assert_eq!(started_venue, venue, "mismatched scheduler venue End");
                    assert_eq!(
                        started_arch, archetype,
                        "mismatched scheduler archetype End"
                    );
                    let duration = started.elapsed();
                    tick_step_sum = tick_step_sum.saturating_add(duration);
                    step_samples.entry(step).or_default().push(duration);
                    if step == SchedulerStep::Finalize {
                        tick_finalize_count += 1;
                    } else {
                        category_samples
                            .entry((step, venue, started_arch))
                            .or_default()
                            .push(duration);
                    }
                }
            },
        );
        assert!(pending_bot.is_none(), "missing bot End after tick {tick}");
        assert!(
            pending_sched.is_none(),
            "missing scheduler End after tick {tick}"
        );
        assert_eq!(summary.ticks, 1, "tick {tick}");
        world.revision = world.revision.saturating_add(1);

        let scheduler_total = scheduler_tick_duration
            .unwrap_or_else(|| panic!("scheduler_tick missing in tick {tick}"));
        assert_eq!(
            tick_finalize_count, 1,
            "expected exactly one Finalize pair in tick {tick}"
        );
        finalize_count += tick_finalize_count;
        scheduler_totals.push(scheduler_total);
        residuals.push(scheduler_total.saturating_sub(tick_step_sum));
    }
    let elapsed = overall_start.elapsed();

    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(SCHED_TICKS).unwrap_or(u64::MAX)),
        "all {SCHED_TICKS} ticks must be processed"
    );
    assert_eq!(scheduler_totals.len(), SCHED_TICKS);
    assert_eq!(finalize_count, SCHED_TICKS, "one Finalize per tick");
    assert_eq!(step_samples.len(), SchedulerStep::ALL.len());

    let mut step_sum_ms: BTreeMap<SchedulerStep, f64> = BTreeMap::new();
    for step in SchedulerStep::ALL {
        let durations = step_samples.remove(&step).expect("step samples");
        assert!(!durations.is_empty(), "step {step:?} has no samples");
        let mut sorted = durations.clone();
        sorted.sort_unstable();
        let sum_ms: f64 = durations.iter().map(|duration| to_ms(*duration)).sum();
        let mean = mean_ms(&durations);
        let p95 = to_ms(percentile(&sorted, 95));
        let max = to_ms(sorted.last().copied().unwrap_or_default());
        assert!(sum_ms.is_finite() && mean.is_finite() && p95.is_finite() && max.is_finite());
        assert!(sum_ms >= 0.0 && mean >= 0.0);
        step_sum_ms.insert(step, sum_ms);
        println!(
            "perf_stage_a_sched: step={} count={} sum_ms={sum_ms:.3} mean_ms={mean:.3} p95_ms={p95:.3} max_ms={max:.3}",
            step.as_str(),
            durations.len(),
        );
    }

    let mut category_rows: Vec<(
        SchedulerStep,
        Option<BotVenue>,
        String,
        usize,
        f64,
        f64,
        f64,
        f64,
    )> = category_samples
        .into_iter()
        .map(|((step, venue, archetype), durations)| {
            let mut sorted = durations.clone();
            sorted.sort_unstable();
            let sum_ms: f64 = durations.iter().map(|duration| to_ms(*duration)).sum();
            let mean = mean_ms(&durations);
            let p95 = to_ms(percentile(&sorted, 95));
            let max = to_ms(sorted.last().copied().unwrap_or_default());
            assert!(sum_ms.is_finite() && mean.is_finite() && p95.is_finite() && max.is_finite());
            (
                step,
                venue,
                archetype,
                durations.len(),
                sum_ms,
                mean,
                p95,
                max,
            )
        })
        .collect();
    category_rows.sort_by(|left, right| {
        right
            .4
            .total_cmp(&left.4)
            .then_with(|| right.3.cmp(&left.3))
            .then_with(|| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)))
            .then_with(|| left.2.cmp(&right.2))
    });
    for (rank, (step, venue, archetype, count, sum_ms, mean, p95, max)) in
        category_rows.iter().take(15).enumerate()
    {
        println!(
            "perf_stage_a_sched: category_rank={} step={} venue={} archetype={} count={} sum_ms={sum_ms:.3} mean_ms={mean:.3} p95_ms={p95:.3} max_ms={max:.3}",
            rank + 1,
            step.as_str(),
            venue.map_or("none", BotVenue::as_str),
            archetype,
            count,
        );
    }

    let scheduler_sum_ms: f64 = scheduler_totals
        .iter()
        .map(|duration| to_ms(*duration))
        .sum();
    let scheduler_mean = mean_ms(&scheduler_totals);
    let mut sorted_totals = scheduler_totals.clone();
    sorted_totals.sort_unstable();
    let scheduler_max = to_ms(sorted_totals.last().copied().unwrap_or_default());
    let residual_sum_ms: f64 = residuals.iter().map(|duration| to_ms(*duration)).sum();
    let residual_mean = mean_ms(&residuals);
    let residual_max = to_ms(residuals.iter().copied().max().unwrap_or_default());
    let execute_sum = step_sum_ms
        .get(&SchedulerStep::ExecuteAction)
        .copied()
        .unwrap_or(0.0);
    let post_sum = step_sum_ms
        .get(&SchedulerStep::PostAction)
        .copied()
        .unwrap_or(0.0);
    let finalize_sum = step_sum_ms
        .get(&SchedulerStep::Finalize)
        .copied()
        .unwrap_or(0.0);
    assert!(
        scheduler_sum_ms.is_finite()
            && execute_sum.is_finite()
            && post_sum.is_finite()
            && finalize_sum.is_finite()
            && residual_sum_ms.is_finite()
    );
    assert!(residual_sum_ms >= 0.0);
    let residual_share = if scheduler_sum_ms > 0.0 {
        residual_sum_ms / scheduler_sum_ms * 100.0
    } else {
        0.0
    };
    println!(
        "perf_stage_a_sched: scheduler_tick_sum_ms={scheduler_sum_ms:.3} scheduler_tick_mean_ms={scheduler_mean:.3} scheduler_tick_max_ms={scheduler_max:.3} execute_sum_ms={execute_sum:.3} post_action_sum_ms={post_sum:.3} finalize_sum_ms={finalize_sum:.3} residual_sum_ms={residual_sum_ms:.3} residual_mean_ms={residual_mean:.3} residual_max_ms={residual_max:.3} residual_share_pct={residual_share:.3} finalize_count={finalize_count}"
    );
    println!("perf_stage_a_sched: total_elapsed_ms={:.3}", to_ms(elapsed));
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_accounting_cost_200_ticks() {
    const ACCOUNTING_TICKS: usize = 200;
    const BOT_SAMPLE: usize = 10;
    const CALLS_PER_BOT: usize = 20;
    const REFRESH_CALLS: usize = 20;

    let overall_start = Instant::now();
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
    println!(
        "perf_stage_a_accounting: seed=730 active_agents={active_agents} ticks={ACCOUNTING_TICKS}"
    );

    let ticks_before = world.ticks_processed;
    for tick in 0..ACCOUNTING_TICKS {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(ACCOUNTING_TICKS).unwrap_or(u64::MAX)),
        "all {ACCOUNTING_TICKS} ticks must be processed"
    );

    let actor_ids: Vec<String> = world
        .bots
        .bots
        .iter()
        .filter(|(_, bot)| bot.is_active())
        .take(BOT_SAMPLE)
        .map(|(_, bot)| bot.actor_id.clone())
        .collect();
    assert!(!actor_ids.is_empty(), "expected at least one active bot");

    let mut financial_durations: Vec<Duration> =
        Vec::with_capacity(actor_ids.len() * CALLS_PER_BOT);
    let mut per_actor: Vec<(String, usize, f64, Duration, Duration)> =
        Vec::with_capacity(actor_ids.len());
    let mut non_null_results = 0_usize;
    for actor_id in &actor_ids {
        let mut actor_durations: Vec<Duration> = Vec::with_capacity(CALLS_PER_BOT);
        for call in 0..CALLS_PER_BOT {
            let start = Instant::now();
            let result = black_box(world.agent_financials(actor_id));
            let elapsed = start.elapsed();
            assert!(
                result.is_some(),
                "agent_financials returned None for active bot {actor_id} call {call}"
            );
            non_null_results += 1;
            let elapsed_ms = to_ms(elapsed);
            assert!(
                elapsed_ms.is_finite() && elapsed_ms >= 0.0,
                "invalid duration for {actor_id} call {call}: {elapsed_ms}"
            );
            actor_durations.push(elapsed);
            financial_durations.push(elapsed);
        }
        let mut sorted = actor_durations.clone();
        sorted.sort_unstable();
        per_actor.push((
            actor_id.clone(),
            actor_durations.len(),
            mean_ms(&actor_durations),
            percentile(&sorted, 95),
            sorted.last().copied().unwrap_or_default(),
        ));
    }
    assert_eq!(
        financial_durations.len(),
        actor_ids.len() * CALLS_PER_BOT,
        "unexpected agent_financials sample count"
    );

    let mut sorted_fin = financial_durations.clone();
    sorted_fin.sort_unstable();
    let fin_mean = mean_ms(&financial_durations);
    let fin_p50 = percentile(&sorted_fin, 50);
    let fin_p95 = percentile(&sorted_fin, 95);
    let fin_max = sorted_fin.last().copied().unwrap_or_default();
    assert!(fin_mean.is_finite() && fin_mean >= 0.0);
    println!(
        "perf_stage_a_accounting: actor_financials count={} bot_count={} calls_per_bot={CALLS_PER_BOT} non_null_results={non_null_results} mean_ms={fin_mean:.4} p50_ms={:.4} p95_ms={:.4} max_ms={:.4}",
        financial_durations.len(),
        actor_ids.len(),
        to_ms(fin_p50),
        to_ms(fin_p95),
        to_ms(fin_max),
    );

    per_actor.sort_by(|left, right| right.2.total_cmp(&left.2));
    for (rank, (actor_id, count, mean, p95, max)) in per_actor.iter().take(10).enumerate() {
        println!(
            "perf_stage_a_accounting: actor_rank={} actor_id={actor_id} count={count} mean_ms={mean:.4} p95_ms={:.4} max_ms={:.4}",
            rank + 1,
            to_ms(*p95),
            to_ms(*max),
        );
    }

    let refresh_actor = actor_ids.first().expect("at least one active bot");
    let mut refresh_durations: Vec<Duration> = Vec::with_capacity(REFRESH_CALLS);
    for call in 0..REFRESH_CALLS {
        let start = Instant::now();
        let result = world.refresh_agent_accounting(refresh_actor);
        let elapsed = start.elapsed();
        assert!(
            result.is_some(),
            "refresh_agent_accounting returned None for active bot {refresh_actor} call {call}"
        );
        let elapsed_ms = to_ms(elapsed);
        assert!(
            elapsed_ms.is_finite() && elapsed_ms >= 0.0,
            "invalid refresh duration for {refresh_actor} call {call}: {elapsed_ms}"
        );
        refresh_durations.push(elapsed);
    }
    let mut sorted_refresh = refresh_durations.clone();
    sorted_refresh.sort_unstable();
    let refresh_mean = mean_ms(&refresh_durations);
    let refresh_p50 = percentile(&sorted_refresh, 50);
    let refresh_p95 = percentile(&sorted_refresh, 95);
    let refresh_max = sorted_refresh.last().copied().unwrap_or_default();
    assert!(refresh_mean.is_finite() && refresh_mean >= 0.0);
    println!(
        "perf_stage_a_accounting: refresh_agent_accounting actor_id={refresh_actor} count={} mean_ms={refresh_mean:.4} p50_ms={:.4} p95_ms={:.4} max_ms={:.4}",
        refresh_durations.len(),
        to_ms(refresh_p50),
        to_ms(refresh_p95),
        to_ms(refresh_max),
    );

    let bots_count = world.bots.bots.len();
    let active_bots_count = world.bots.active_count();
    let lots_count = world.lots.lots.len();
    let quiet_deals_count = world.quiet.deals.len();
    let wanted_ads_count = world.wanted.ads.len();
    let market_icebergs_count = world.market.icebergs.len();
    let market_orders_count = world.market.orders.len();
    let prediction_markets_count = world.predictions.markets.len();
    let interbank_loans_count = world.credit.interbank.loans.len();
    let inventory_instances_count = world.inventory.instances.len();
    let inventory_stacks_count = world.inventory.stacks.len();
    let rfq_quotes_count = world.rfq.quotes.len();
    assert!(bots_count >= 1, "expected at least one bot in world");
    println!(
        "perf_stage_a_accounting: bots_bots={bots_count} bots_active={active_bots_count} lots_lots={lots_count} quiet_deals={quiet_deals_count} wanted_ads={wanted_ads_count} market_icebergs={market_icebergs_count} market_orders={market_orders_count} predictions_markets={prediction_markets_count} interbank_loans={interbank_loans_count} inventory_instances={inventory_instances_count} inventory_stacks={inventory_stacks_count} rfq_quotes={rfq_quotes_count}"
    );

    let elapsed = overall_start.elapsed();
    println!(
        "perf_stage_a_accounting: total_elapsed_ms={:.3}",
        to_ms(elapsed)
    );
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_vault_components_200_ticks() {
    const VAULT_TICKS: usize = 200;
    const QUOTE_CALLS: usize = 500;
    const PREVIEW_CALLS: usize = 200;
    const BUYBACK_CALLS: usize = 100;

    let overall_start = Instant::now();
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
    println!("perf_stage_a_vault: seed=730 active_agents={active_agents} ticks={VAULT_TICKS}");

    let ticks_before = world.ticks_processed;
    for tick in 0..VAULT_TICKS {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(VAULT_TICKS).unwrap_or(u64::MAX)),
        "all {VAULT_TICKS} ticks must be processed"
    );

    let (bot_id, actor_id) = world
        .bots
        .bots
        .iter()
        .find(|(_, bot)| bot.is_active())
        .map(|(bot_id, bot)| (bot_id.clone(), bot.actor_id.clone()))
        .expect("expected at least one active bot");
    let sku = world
        .catalog
        .skus
        .iter()
        .find_map(|(sku, meta)| {
            if !meta.stackable
                || meta.category == "cases_capsules"
                || meta.category == "keys"
                || !world.is_sku_tradable(sku)
            {
                return None;
            }
            let quote = engine::vault::pricing::sku_quote(&world, sku, None).ok()?;
            (quote.sale_cents > 0).then(|| sku.clone())
        })
        .expect("expected at least one tradable stackable SKU with a positive quote");
    println!(
        "perf_stage_a_vault: selected_bot_id={bot_id} selected_actor_id={actor_id} selected_sku={sku}"
    );

    let mut quote_durations: Vec<Duration> = Vec::with_capacity(QUOTE_CALLS);
    let mut last_quote_sale_cents = 0_i64;
    for call in 0..QUOTE_CALLS {
        let start = Instant::now();
        let result = engine::vault::pricing::sku_quote(&world, &sku, None);
        let elapsed = start.elapsed();
        let quote = black_box(result)
            .unwrap_or_else(|err| panic!("sku_quote failed for {sku} call {call}: {err:?}"));
        last_quote_sale_cents = quote.sale_cents;
        quote_durations.push(elapsed);
    }
    assert!(
        last_quote_sale_cents > 0,
        "sku_quote sale_cents must stay positive for {sku}"
    );
    report_component_times("sku_quote", &quote_durations, &format!("sku={sku}"));

    let checkout_request = engine::vault::CheckoutRequest {
        items: vec![engine::vault::CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let mut preview_durations: Vec<Duration> = Vec::with_capacity(PREVIEW_CALLS);
    let mut preview_ok = 0_usize;
    let mut preview_error: Option<String> = None;
    for _call in 0..PREVIEW_CALLS {
        let start = Instant::now();
        let result = world.preview_checkout(&actor_id, &checkout_request);
        let elapsed = start.elapsed();
        match black_box(result) {
            Ok(preview) => {
                preview_ok += 1;
                black_box(preview);
            }
            Err(err) => {
                if preview_error.is_none() {
                    preview_error = Some(format!("{err:?}"));
                }
            }
        }
        preview_durations.push(elapsed);
    }
    assert!(
        preview_ok > 0,
        "preview_checkout returned Err for all {PREVIEW_CALLS} calls: {}",
        preview_error.unwrap_or_default()
    );
    report_component_times(
        "preview_checkout",
        &preview_durations,
        &format!("actor={actor_id} sku={sku} ok_count={preview_ok}"),
    );

    let buyback_stack_sku = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == actor_id
                && stack.qty > 0
                && !stack.is_collateral()
                && !stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
        })
        .map(|stack| stack.sku.clone());
    if let Some(stack_sku) = buyback_stack_sku {
        let buyback_request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(stack_sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        let mut buyback_durations: Vec<Duration> = Vec::with_capacity(BUYBACK_CALLS);
        let mut buyback_ok = 0_usize;
        let mut buyback_error: Option<String> = None;
        for _call in 0..BUYBACK_CALLS {
            let start = Instant::now();
            let result = world.preview_buyback(&actor_id, &buyback_request);
            let elapsed = start.elapsed();
            match black_box(result) {
                Ok(preview) => {
                    buyback_ok += 1;
                    black_box(preview);
                }
                Err(err) => {
                    if buyback_error.is_none() {
                        buyback_error = Some(format!("{err:?}"));
                    }
                }
            }
            buyback_durations.push(elapsed);
        }
        report_component_times(
            "preview_buyback",
            &buyback_durations,
            &format!(
                "actor={actor_id} stack_sku={stack_sku} ok_count={buyback_ok} first_err={}",
                buyback_error.as_deref().unwrap_or("none")
            ),
        );
    } else {
        println!(
            "perf_stage_a_vault: component=preview_buyback skipped=no_owned_unlocked_stack actor={actor_id}"
        );
    }

    let elapsed = overall_start.elapsed();
    println!("perf_stage_a_vault: total_elapsed_ms={:.3}", to_ms(elapsed));
}
