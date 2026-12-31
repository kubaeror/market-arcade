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
    advance_ticks_with_context_observed, advance_ticks_with_context_observed_with_bot_observer,
    advance_ticks_with_context_observed_with_scheduler,
};
use engine::world::{World, initialize_new_world};
use server::bootstrap::{default_data_dir, load_catalog_data, load_content_data};

const DAY_MS: i64 = 86_400_000;
const T0: i64 = 7 * DAY_MS * 1000;
const TICKS: usize = 900;
const SNAPSHOT_AT: [usize; 2] = [100, 900];
const SANITY_TIMEOUT_SECS: u64 = 1_800;

fn load_world() -> World {
    let data_dir = default_data_dir();
    let catalog = load_catalog_data(&data_dir).expect("catalog");
    let content = load_content_data(&data_dir.join("content")).expect("content");
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    assert_eq!(world.seed, 730, "benchmark world must use seed 730");
    world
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

fn select_capacity_eligible_buyback_sku(world: &World, actor_id: &str) -> Option<String> {
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == actor_id
                && stack.qty > 0
                && !stack.is_collateral()
                && !stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
        })
        .find_map(|stack| {
            let request = engine::vault::BuybackRequest {
                items: vec![engine::vault::BuybackLineRequest {
                    instance_id: None,
                    sku: Some(stack.sku.clone()),
                    qty: Some(1),
                    stack_id: None,
                }],
            };
            let preview = world.preview_buyback(actor_id, &request).ok()?;
            (preview.total_cents > 0).then(|| stack.sku.clone())
        })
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

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines, clippy::type_complexity)]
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
                    // Retry-safe: replace any unterminated bot-stage Start.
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
                    // Retry-safe: replace any unterminated scheduler step Start.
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
        // The observed batch runner executes pure stage hooks directly;
        // mirror production's single per-tick revision bump.
        world.revision = world.revision.saturating_add(1);

        let scheduler_total = scheduler_tick_duration
            .unwrap_or_else(|| panic!("scheduler_tick missing in tick {tick}"));
        assert_eq!(
            tick_finalize_count, 1,
            "expected exactly one Finalize pair in tick {tick}"
        );
        finalize_count += tick_finalize_count;
        scheduler_totals.push(scheduler_total);
        residuals.push(
            scheduler_total
                .checked_sub(tick_step_sum)
                .unwrap_or_else(|| {
                    panic!(
                        "scheduler step sum {tick_step_sum:?} exceeded SchedulerTick total {scheduler_total:?} on tick {tick}"
                    )
                }),
        );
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

    let refresh_bot_count = actor_ids.len().min(REFRESH_CALLS);
    let mut refresh_durations: Vec<Duration> = Vec::with_capacity(REFRESH_CALLS);
    for call in 0..REFRESH_CALLS {
        let refresh_actor = &actor_ids[call % refresh_bot_count];
        let start = Instant::now();
        let result = black_box(world.refresh_agent_accounting(refresh_actor));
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
        "perf_stage_a_accounting: refresh_agent_accounting bot_count={refresh_bot_count} count={} mean_ms={refresh_mean:.4} p50_ms={:.4} p95_ms={:.4} max_ms={:.4}",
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

    for _ in 0..10 {
        let warm = engine::vault::pricing::sku_quote(&world, &sku, None);
        black_box(warm.expect("sku_quote warmup"));
    }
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
    for _ in 0..5 {
        let warm = world.preview_checkout(&actor_id, &checkout_request);
        let _ = black_box(warm);
    }
    let mut preview_durations: Vec<Duration> = Vec::with_capacity(PREVIEW_CALLS);
    let mut preview_ok = 0_usize;
    let mut preview_errors = 0_usize;
    let mut preview_error: Option<String> = None;
    for _call in 0..PREVIEW_CALLS {
        let start = Instant::now();
        let result = world.preview_checkout(&actor_id, &checkout_request);
        let elapsed = start.elapsed();
        match black_box(result) {
            Ok(preview) => {
                preview_ok += 1;
                black_box(preview);
                preview_durations.push(elapsed);
            }
            Err(err) => {
                preview_errors += 1;
                if preview_error.is_none() {
                    preview_error = Some(format!("{err:?}"));
                }
            }
        }
    }
    assert!(
        preview_ok > 0,
        "preview_checkout returned Err for all {PREVIEW_CALLS} calls: {}",
        preview_error.unwrap_or_default()
    );
    report_component_times(
        "preview_checkout",
        &preview_durations,
        &format!("actor={actor_id} sku={sku} ok_count={preview_ok} error_count={preview_errors}"),
    );

    let buyback_stack_sku = select_capacity_eligible_buyback_sku(&world, &actor_id);
    if let Some(stack_sku) = buyback_stack_sku {
        let buyback_request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(stack_sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        for _ in 0..5 {
            let warm = world.preview_buyback(&actor_id, &buyback_request);
            let _ = black_box(warm);
        }
        let mut buyback_durations: Vec<Duration> = Vec::with_capacity(BUYBACK_CALLS);
        let mut buyback_ok = 0_usize;
        let mut buyback_errors = 0_usize;
        let mut buyback_error: Option<String> = None;
        for _call in 0..BUYBACK_CALLS {
            let start = Instant::now();
            let result = world.preview_buyback(&actor_id, &buyback_request);
            let elapsed = start.elapsed();
            match black_box(result) {
                Ok(preview) => {
                    buyback_ok += 1;
                    black_box(preview);
                    buyback_durations.push(elapsed);
                }
                Err(err) => {
                    buyback_errors += 1;
                    if buyback_error.is_none() {
                        buyback_error = Some(format!("{err:?}"));
                    }
                }
            }
        }
        assert!(
            buyback_ok > 0,
            "preview_buyback returned Err for all {BUYBACK_CALLS} calls: {}",
            buyback_error.as_deref().unwrap_or("none")
        );
        report_component_times(
            "preview_buyback",
            &buyback_durations,
            &format!(
                "actor={actor_id} stack_sku={stack_sku} ok_count={buyback_ok} error_count={buyback_errors} first_err={}",
                buyback_error.as_deref().unwrap_or("none")
            ),
        );
    } else {
        println!(
            "perf_stage_a_vault: component=preview_buyback skipped=no_capacity_eligible_stack actor={actor_id}"
        );
    }

    let elapsed = overall_start.elapsed();
    println!("perf_stage_a_vault: total_elapsed_ms={:.3}", to_ms(elapsed));
}

fn bench_profile_call<T>(label: &str, iterations: usize, extra: &str, mut call: impl FnMut() -> T) {
    let mut durations: Vec<Duration> = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = Instant::now();
        let value = call();
        let elapsed = start.elapsed();
        black_box(value);
        durations.push(elapsed);
    }
    report_component_times(label, &durations, extra);
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_vault_inner_profile_200_ticks() {
    use std::collections::BTreeSet;

    use domain::enums::{Venue, Wallet};
    use engine::economy::post_transfer;
    use engine::ledger::LedgerKind;
    use engine::market::OrderSide;

    const PROFILE_TICKS: usize = 200;
    const READS: usize = 100;
    const CLONES: usize = 50;
    const MUTS: usize = 50;
    const EXECUTIONS: usize = 20;

    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    let profile = world
        .create_profile("Stage A Audit Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    let ticks_before = world.ticks_processed;
    for tick in 0..PROFILE_TICKS {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(PROFILE_TICKS).unwrap_or(u64::MAX))
    );
    let now_ms = world.world_time_ms;
    println!(
        "perf_stage_a_profile: seed=730 active_agents={active_agents} ticks={PROFILE_TICKS} catalog_skus={} market_seeds={} market_skus={} market_orders={} vault_skus={} vault_stock_units={} vault_category_states={} inv_instances={} inv_stacks={} ledger_skus={} ledger_unique={} tape_entries={} bots={}",
        world.catalog.skus.len(),
        world.market.seeds.len(),
        world.market.skus.len(),
        world.market.orders.len(),
        world.vault.skus.len(),
        world.vault.stock_units.len(),
        world.vault.category_states.len(),
        world.inventory.instances.len(),
        world.inventory.stacks.len(),
        world.supply_ledger.skus.len(),
        world.supply_ledger.unique_instances.len(),
        world.tape.entries.len(),
        world.bots.bots.len(),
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
    let category = world
        .catalog
        .sku(&sku)
        .expect("selected SKU exists")
        .category
        .clone();
    let sale_cents = engine::vault::pricing::sku_quote(&world, &sku, None)
        .expect("selected quote")
        .sale_cents;
    println!(
        "perf_stage_a_profile: selected_bot_id={bot_id} selected_actor_id={actor_id} selected_sku={sku} category={category} sale_cents={sale_cents}"
    );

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

    bench_profile_call("vault_all_category_statuses", READS, "", || {
        world.vault_all_category_statuses()
    });
    bench_profile_call(
        "vault_category_cap_status",
        READS,
        &format!("category={category}"),
        || world.vault_category_cap_status(&category),
    );
    bench_profile_call(
        "vault_category_state",
        READS,
        &format!("category={category}"),
        || world.vault_category_state(&category),
    );
    bench_profile_call(
        "supply_owner_bucket_agent",
        READS,
        &format!("actor={actor_id}"),
        || world.supply_owner_bucket(&actor_id),
    );
    bench_profile_call(
        "supply_ledger_clone",
        CLONES,
        &format!(
            "skus={} unique={}",
            world.supply_ledger.skus.len(),
            world.supply_ledger.unique_instances.len()
        ),
        || world.supply_ledger.clone(),
    );
    bench_profile_call(
        "supply_ledger_deep_copy",
        CLONES,
        &format!(
            "skus={} unique={}",
            world.supply_ledger.skus.len(),
            world.supply_ledger.unique_instances.len()
        ),
        || {
            let mut ledger = world.supply_ledger.clone();
            ledger.make_mut().skus.len()
        },
    );
    bench_profile_call(
        "supply_ledger_deep_transfer",
        CLONES,
        &format!("sku={sku}"),
        || {
            let mut ledger = world.supply_ledger.clone();
            ledger.record_transfer(
                &sku,
                1,
                engine::inventory::SupplyOwnerBucket::House,
                engine::inventory::SupplyOwnerBucket::House,
                None,
            )
        },
    );
    bench_profile_call(
        "inventory_stacks_clone",
        20,
        &format!("stacks={}", world.inventory.stacks.len()),
        || world.inventory.stacks.clone(),
    );
    bench_profile_call(
        "inventory_stacks_clone_drop",
        20,
        &format!("stacks={}", world.inventory.stacks.len()),
        || {
            let backup = world.inventory.stacks.clone();
            let len = backup.len();
            black_box(&backup);
            len
        },
    );
    bench_profile_call("world_clone", CLONES, "", || world.clone());

    let mut inv_counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for instance in world.inventory.instances.values() {
        inv_counts.entry(instance.owner_id.clone()).or_default().0 += 1;
    }
    for stack in world.inventory.stacks.values() {
        inv_counts.entry(stack.owner_id.clone()).or_default().1 += 1;
    }
    let mut top_owners: Vec<(String, usize, usize)> = inv_counts
        .iter()
        .map(|(owner, (instances, stacks))| (owner.clone(), *instances, *stacks))
        .collect();
    top_owners.sort_by(|left, right| {
        (right.1 + right.2)
            .cmp(&(left.1 + left.2))
            .then_with(|| left.0.cmp(&right.0))
    });
    for (rank, (owner, instances, stacks)) in top_owners.iter().take(10).enumerate() {
        println!(
            "perf_stage_a_profile: inventory_owner_rank={} owner={owner} instances={instances} stacks={stacks}",
            rank + 1
        );
    }
    let mut sample_by_archetype: BTreeMap<String, String> = BTreeMap::new();
    for bot in world.bots.bots.values() {
        if bot.is_active() {
            sample_by_archetype
                .entry(bot.archetype.clone())
                .or_insert_with(|| bot.actor_id.clone());
        }
    }
    for (archetype, sample_actor) in &sample_by_archetype {
        let (instances, stacks) = inv_counts.get(sample_actor).copied().unwrap_or_default();
        bench_profile_call(
            "refresh_profile_inventory_fvm_sample",
            10,
            &format!(
                "archetype={archetype} actor={sample_actor} instances={instances} stacks={stacks}"
            ),
            || world.refresh_profile_inventory_fvm(sample_actor),
        );
    }
    bench_profile_call(
        "inventory_snapshot_actor",
        CLONES,
        &format!("actor={actor_id}"),
        || world.inventory_snapshot(&actor_id),
    );
    bench_profile_call(
        "refresh_profile_inventory_fvm_actor",
        CLONES,
        &format!("actor={actor_id}"),
        || world.refresh_profile_inventory_fvm(&actor_id),
    );
    bench_profile_call(
        "preview_checkout",
        READS,
        &format!("actor={actor_id} sku={sku}"),
        || world.preview_checkout(&actor_id, &checkout_request),
    );
    let buyback_stack_sku = select_capacity_eligible_buyback_sku(&world, &actor_id);
    if let Some(stack_sku) = buyback_stack_sku {
        let buyback_request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(stack_sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        let mut buyback_ok = 0_usize;
        bench_profile_call(
            "preview_buyback",
            READS,
            &format!("actor={actor_id} stack_sku={stack_sku}"),
            || {
                let result = world.preview_buyback(&actor_id, &buyback_request);
                if result.is_ok() {
                    buyback_ok += 1;
                }
                result
            },
        );
        assert!(
            buyback_ok > 0,
            "preview_buyback benchmark must not silently measure only errors (0/{READS} Ok)"
        );
    } else {
        println!(
            "perf_stage_a_profile: preview_buyback skipped=no_capacity_eligible_stack actor={actor_id}"
        );
    }
    let _ = world.ensure_vault_house_supply(&sku);
    bench_profile_call(
        "ensure_vault_house_supply",
        MUTS,
        &format!("sku={sku}"),
        || world.ensure_vault_house_supply(&sku),
    );
    let _ = world.refresh_vault_intake_sku(&sku, now_ms);
    bench_profile_call(
        "refresh_vault_intake_sku",
        MUTS,
        &format!("sku={sku}"),
        || world.refresh_vault_intake_sku(&sku, now_ms),
    );
    bench_profile_call(
        "refresh_vault_category_state",
        MUTS,
        &format!("category={category}"),
        || world.refresh_vault_category_state(&category),
    );
    bench_profile_call("record_venue_print", MUTS, &format!("sku={sku}"), || {
        world.record_venue_print(
            &sku,
            1,
            sale_cents,
            sale_cents,
            Venue::VaultBuyback,
            &actor_id,
            engine::vault::HOUSE_RETAIL_ACTOR,
            OrderSide::Sell,
            Vec::new(),
            0,
            now_ms,
        )
    });

    let checkout_actor = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .max_by_key(|bot| world.venue_balance(&bot.actor_id, Wallet::Vault))
        .map(|bot| bot.actor_id.clone())
        .expect("expected at least one active bot");
    let (checkout_actor_instances, checkout_actor_stacks) =
        inv_counts.get(&checkout_actor).copied().unwrap_or_default();
    println!(
        "perf_stage_a_profile: checkout_actor={checkout_actor} instances={checkout_actor_instances} stacks={checkout_actor_stacks}"
    );
    bench_profile_call(
        "refresh_profile_inventory_fvm_checkout_actor",
        10,
        &format!(
            "actor={checkout_actor} instances={checkout_actor_instances} stacks={checkout_actor_stacks}"
        ),
        || world.refresh_profile_inventory_fvm(&checkout_actor),
    );
    let mut checkout_balance = world.venue_balance(&checkout_actor, Wallet::Vault);
    if checkout_balance < 1_000_000_000 {
        checkout_balance = world.credit_venue_wallet(
            &checkout_actor,
            Wallet::Vault,
            10_000_000_000,
            LedgerKind::VaultPurchase,
            None,
            "Stage A audit top-up",
            now_ms,
        );
    }
    bench_profile_call(
        "stack_linear_find_nonmatch",
        20,
        &format!("stacks={}", world.inventory.stacks.len()),
        || {
            world
                .inventory
                .stacks
                .values()
                .find(|stack| {
                    stack.owner_id == checkout_actor
                        && stack.sku == sku
                        && stack.source == "vault"
                        && stack.effective_origin_source() == "vault"
                })
                .map(|stack| stack.id.clone())
        },
    );
    let mut checkout_choice: Option<(String, engine::vault::CheckoutRequest)> = None;
    let mut candidate_skus: Vec<(String, i64)> = Vec::new();
    for (candidate_sku, meta) in &world.catalog.skus {
        if !meta.stackable
            || meta.category == "cases_capsules"
            || meta.category == "keys"
            || !world.is_sku_tradable(candidate_sku)
        {
            continue;
        }
        let Ok(quote) = engine::vault::pricing::sku_quote(&world, candidate_sku, None) else {
            continue;
        };
        if quote.sale_cents <= 0
            || quote.sale_cents.saturating_mul(30) > checkout_balance
            || world.vault_purchasable_stock_units(candidate_sku) < 30
        {
            continue;
        }
        candidate_skus.push((candidate_sku.clone(), quote.sale_cents));
        if candidate_skus.len() >= 10 {
            break;
        }
    }
    for (candidate_sku, _) in &candidate_skus {
        let request = engine::vault::CheckoutRequest {
            items: vec![engine::vault::CheckoutLineRequest {
                instance_id: None,
                sku: Some(candidate_sku.clone()),
                qty: Some(1),
                expected_unit_price_cents: None,
            }],
            expected_total_cents: None,
            accept_changed: true,
        };
        let Ok(preview) = world.preview_checkout(&checkout_actor, &request) else {
            continue;
        };
        if preview.all_available && preview.sufficient && preview.total_cents > 0 {
            checkout_choice = Some((candidate_sku.clone(), request));
            break;
        }
    }
    if let Some((checkout_sku, request)) = checkout_choice {
        let warmup_ok = world
            .execute_checkout(&checkout_actor, &request, now_ms)
            .is_ok();
        if warmup_ok {
            let mut durations: Vec<Duration> = Vec::with_capacity(EXECUTIONS);
            let mut ok_count = 0_usize;
            let mut first_error: Option<String> = None;
            for _ in 0..EXECUTIONS {
                let start = Instant::now();
                let result = world.execute_checkout(&checkout_actor, &request, now_ms);
                let elapsed = start.elapsed();
                match result {
                    Ok(result) => {
                        ok_count += 1;
                        black_box(result);
                        durations.push(elapsed);
                    }
                    Err(err) => {
                        if first_error.is_none() {
                            first_error = Some(format!("{err:?}"));
                        }
                    }
                }
            }
            assert!(
                ok_count > 0,
                "checkout execution produced no successes: {first_error:?}"
            );
            report_component_times(
                "execute_checkout_stack",
                &durations,
                &format!(
                    "actor={checkout_actor} sku={checkout_sku} ok_count={ok_count} attempts={EXECUTIONS} first_err={}",
                    first_error.as_deref().unwrap_or("none")
                ),
            );
        } else {
            println!(
                "perf_stage_a_profile: execute_checkout_stack skipped warmup_failed actor={checkout_actor} sku={checkout_sku}"
            );
        }
    } else {
        println!(
            "perf_stage_a_profile: execute_checkout_stack skipped=no_candidate actor={checkout_actor}"
        );
    }

    let active_actors: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .collect();
    let mut buyback_totals: BTreeMap<(String, String), u64> = BTreeMap::new();
    for stack in world.inventory.stacks.values() {
        if stack.qty == 0
            || stack.is_collateral()
            || !active_actors.contains(&stack.owner_id)
            || stack.is_locked_for(now_ms, TradePlatform::NonMarket)
        {
            continue;
        }
        let entry = buyback_totals
            .entry((stack.owner_id.clone(), stack.sku.clone()))
            .or_insert(0);
        *entry = entry.saturating_add(stack.qty);
    }
    let mut buyback_candidates: Vec<(String, String, u64)> = buyback_totals
        .into_iter()
        .filter(|(_, qty)| *qty >= 2)
        .map(|((actor, sku), qty)| (actor, sku, qty))
        .collect();
    buyback_candidates.sort_by(|left, right| {
        right
            .2
            .cmp(&left.2)
            .then_with(|| left.0.cmp(&right.0))
            .then_with(|| left.1.cmp(&right.1))
    });
    println!(
        "perf_stage_a_profile: buyback_candidates={} top={:?}",
        buyback_candidates.len(),
        buyback_candidates.first()
    );
    let mut buyback_choice: Option<(String, String, u64)> = None;
    for (actor, sku, qty) in buyback_candidates.into_iter().take(10) {
        let request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        if let Ok(preview) = world.preview_buyback(&actor, &request)
            && preview.total_cents > 0
        {
            buyback_choice = Some((actor, sku, qty));
            break;
        }
    }
    if let Some((buyback_actor, buyback_sku, stack_qty)) = buyback_choice {
        let request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(buyback_sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        let attempts = usize::try_from(stack_qty.saturating_sub(1))
            .unwrap_or(0)
            .min(EXECUTIONS);
        let warmup_ok = world
            .execute_buyback(&buyback_actor, &request, now_ms)
            .is_ok();
        if warmup_ok && attempts > 0 {
            let mut durations: Vec<Duration> = Vec::with_capacity(attempts);
            let mut ok_count = 0_usize;
            let mut first_error: Option<String> = None;
            for _ in 0..attempts {
                let start = Instant::now();
                let result = world.execute_buyback(&buyback_actor, &request, now_ms);
                let elapsed = start.elapsed();
                match result {
                    Ok(result) => {
                        ok_count += 1;
                        black_box(result);
                        durations.push(elapsed);
                    }
                    Err(err) => {
                        if first_error.is_none() {
                            first_error = Some(format!("{err:?}"));
                        }
                    }
                }
            }
            assert!(
                ok_count > 0,
                "buyback execution produced no successes: {first_error:?}"
            );
            report_component_times(
                "execute_buyback_stack",
                &durations,
                &format!(
                    "actor={buyback_actor} sku={buyback_sku} stack_qty={stack_qty} ok_count={ok_count} attempts={attempts} first_err={}",
                    first_error.as_deref().unwrap_or("none")
                ),
            );
        } else {
            println!(
                "perf_stage_a_profile: execute_buyback_stack skipped warmup_ok={warmup_ok} attempts={attempts} actor={buyback_actor} sku={buyback_sku}"
            );
        }
    } else {
        println!("perf_stage_a_profile: execute_buyback_stack skipped=no_candidate");
    }

    bench_profile_call(
        "post_transfer_1c",
        MUTS,
        &format!("from={checkout_actor}"),
        || {
            post_transfer(
                &mut world,
                &checkout_actor,
                engine::vault::HOUSE_TREASURY_ACTOR,
                Wallet::Vault,
                1,
                LedgerKind::VaultPurchase,
                Some("stage_a_audit".to_string()),
                "Stage A audit transfer",
                now_ms,
            )
        },
    );

    let elapsed = overall_start.elapsed();
    println!(
        "perf_stage_a_profile: total_elapsed_ms={:.3}",
        to_ms(elapsed)
    );
}

#[derive(Clone, Copy, Default)]
struct AuditTickStats {
    mib_delta: u64,
    market_skus: usize,
    market_orders: usize,
    wanted_ads: usize,
    live_lots: usize,
    quiet_deals: usize,
    quiet_exposures: usize,
    exchange_offers: usize,
    trade_lock_notified: usize,
    inventory_stacks: usize,
    world_events: usize,
    tape_entries: usize,
}

#[test]
#[ignore = "release performance audit; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
fn perf_stage_a_market_stage_audit_200_ticks() {
    use std::collections::BTreeSet;

    use engine::mib::MibSignal;
    use engine::venues::StackLine;
    use engine::wanted::{WantedFulfillRequest, WantedStatus};

    const AUDIT_TICKS: usize = 200;
    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(active_agents >= 1_000);
    let profile = world
        .create_profile("Stage A Audit 2", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    let tick_ms = world.rules.tick_ms.max(1);
    let mut samples: BTreeMap<DeadlineStage, Vec<Duration>> = BTreeMap::new();
    let mut per_tick_stats: Vec<AuditTickStats> = Vec::with_capacity(AUDIT_TICKS);

    for tick in 0..AUDIT_TICKS {
        world.world_time_ms = world.world_time_ms.saturating_add(tick_ms);
        let mib_before = world.mib.total_emitted;
        let mut tick_durations: BTreeMap<DeadlineStage, Duration> = BTreeMap::new();
        let mut pending: Option<(DeadlineStage, Instant)> = None;
        let summary = advance_ticks_with_context_observed(
            &mut world,
            1,
            &SimContext::default(),
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    // Retry-safe: replace any unterminated Start from an
                    // aborted attempt.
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
        }
        assert!(tick_durations.is_empty());
        per_tick_stats.push(AuditTickStats {
            mib_delta: world.mib.total_emitted.saturating_sub(mib_before),
            market_skus: world.market.skus.len(),
            market_orders: world.market.orders.len(),
            wanted_ads: world.wanted.ads.len(),
            live_lots: world.lots.lots.values().filter(|lot| lot.is_live()).count(),
            quiet_deals: world.quiet.deals.len(),
            quiet_exposures: world.quiet.exposures.len(),
            exchange_offers: world.exchange.offers.len(),
            trade_lock_notified: world.trade_lock_notified.len(),
            inventory_stacks: world.inventory.stacks.len(),
            world_events: world.world_events.events.len(),
            tape_entries: world.tape.entries.len(),
        });
    }

    for stage in DeadlineStage::ALL {
        let durations = samples.get(&stage).expect("stage samples");
        assert_eq!(durations.len(), AUDIT_TICKS);
    }
    println!(
        "perf_stage_a_audit: warm_ticks={AUDIT_TICKS} catalog_skus={} market_skus={} market_orders={} wanted_ads={} live_lots={} quiet_deals={} quiet_exposures={} exchange_offers={} trade_lock_notified={} inv_instances={} inv_stacks={} ledger_skus={} ledger_unique={} world_events={} tape_entries={} mib_collected={}",
        world.catalog.skus.len(),
        world.market.skus.len(),
        world.market.orders.len(),
        world.wanted.ads.len(),
        world.lots.lots.values().filter(|lot| lot.is_live()).count(),
        world.quiet.deals.len(),
        world.quiet.exposures.len(),
        world.exchange.offers.len(),
        world.trade_lock_notified.len(),
        world.inventory.instances.len(),
        world.inventory.stacks.len(),
        world.supply_ledger.skus.len(),
        world.supply_ledger.unique_instances.len(),
        world.world_events.events.len(),
        world.tape.entries.len(),
        world.mib.collected.len(),
    );

    let mut supply_signals = 0usize;
    let mut armory_signals = 0usize;
    for signal in &world.mib.collected {
        if let MibSignal::SupplyChange { source, .. } = signal {
            supply_signals += 1;
            if source.starts_with("armory") {
                armory_signals += 1;
            }
        }
    }
    println!(
        "perf_stage_a_audit: mib_history collected={} supply_change={} armory_supply_change={}",
        world.mib.collected.len(),
        supply_signals,
        armory_signals
    );

    let watch_stages = [
        DeadlineStage::Bots,
        DeadlineStage::Market,
        DeadlineStage::WorldEvents,
        DeadlineStage::Venues,
        DeadlineStage::Regime,
        DeadlineStage::Maintenance,
        DeadlineStage::Vault,
    ];
    for stage in watch_stages {
        let durations = samples.get(&stage).expect("stage samples");
        let mut ranked: Vec<usize> = (0..AUDIT_TICKS).collect();
        ranked.sort_by(|left, right| {
            durations[*right]
                .cmp(&durations[*left])
                .then_with(|| left.cmp(right))
        });
        for (rank, tick) in ranked.iter().copied().enumerate().take(3) {
            let stats = per_tick_stats[tick];
            println!(
                "perf_stage_a_audit: slow_stage={} rank={} tick={tick} ms={:.3} mib_delta={} market_skus={} market_orders={} wanted_ads={} live_lots={} quiet_deals={} quiet_exposures={} exchange_offers={} trade_lock_notified={} inv_stacks={} world_events={} tape_entries={}",
                stage.as_str(),
                rank + 1,
                to_ms(durations[tick]),
                stats.mib_delta,
                stats.market_skus,
                stats.market_orders,
                stats.wanted_ads,
                stats.live_lots,
                stats.quiet_deals,
                stats.quiet_exposures,
                stats.exchange_offers,
                stats.trade_lock_notified,
                stats.inventory_stacks,
                stats.world_events,
                stats.tape_entries,
            );
        }
    }

    let mut probe_time = world.world_time_ms;

    bench_profile_call("market.on_market_tick", 10, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_market_tick(probe_time);
    });
    bench_profile_call("market.on_market_maker_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_market_maker_tick(probe_time);
    });
    bench_profile_call("market.expire_rfq", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.expire_rfq(probe_time);
    });
    bench_profile_call("market.process_advanced_orders_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.process_advanced_orders_tick(probe_time);
    });
    bench_profile_call("market.requote_liquidity", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.requote_liquidity(probe_time))
    });
    bench_profile_call("market.on_auto_buy_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_auto_buy_tick(probe_time);
    });

    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    for meta in world.catalog.skus.values() {
        *category_counts.entry(meta.category.clone()).or_insert(0) += 1;
    }
    let (top_category, top_category_count) = category_counts
        .iter()
        .max_by(|left, right| left.1.cmp(right.1).then_with(|| right.0.cmp(left.0)))
        .map(|(category, count)| (category.clone(), *count))
        .unwrap_or_default();
    bench_profile_call(
        "market.armory_peer_catalog_scan",
        5,
        &format!(
            "category={top_category} category_skus={top_category_count} total_skus={}",
            world.catalog.skus.len()
        ),
        || {
            let mut shocks: BTreeMap<String, i64> = BTreeMap::new();
            for (peer_sku, peer) in &world.catalog.skus {
                if peer.category == top_category {
                    shocks.insert(peer_sku.clone(), -50);
                }
            }
            black_box(shocks.len())
        },
    );

    bench_profile_call("venues.on_venues_tick", 10, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_venues_tick(probe_time);
    });
    bench_profile_call(
        "venues.sweep_trade_lock_notifications",
        5,
        &format!(
            "instances={} stacks={}",
            world.inventory.instances.len(),
            world.inventory.stacks.len()
        ),
        || {
            probe_time = probe_time.saturating_add(tick_ms);
            world.world_time_ms = probe_time;
            black_box(world.sweep_trade_lock_notifications(probe_time))
        },
    );

    bench_profile_call("world_events.on_world_events_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_world_events_tick(probe_time);
    });
    bench_profile_call("world_events.process_booms_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.process_booms_tick(probe_time);
    });
    bench_profile_call("world_events.news_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.news_tick(probe_time);
    });
    bench_profile_call("world_events.rivals_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.rivals_tick(probe_time);
    });
    bench_profile_call("world_events.analyst_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.analyst_tick(probe_time);
    });
    bench_profile_call("world_events.league_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.league_tick(probe_time);
    });
    bench_profile_call("world_events.on_realism_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_realism_tick(probe_time);
    });
    bench_profile_call("world_events.on_market_events_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_market_events_tick(probe_time);
    });
    bench_profile_call("world_events.signal_diffusion_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.signal_diffusion_tick(probe_time);
    });
    bench_profile_call("world_events.recompute_macro_state", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.recompute_macro_state(probe_time);
    });
    bench_profile_call("world_events.sync_active_event_kinds", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.sync_active_event_kinds(probe_time);
    });

    bench_profile_call("vault.on_vault_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_vault_tick(probe_time);
    });
    bench_profile_call(
        "vault.update_vault_meta_tick",
        3,
        &format!("vault_skus={}", world.vault.skus.len()),
        || {
            probe_time = probe_time.saturating_add(tick_ms);
            world.world_time_ms = probe_time;
            let tick_index = u64::try_from(probe_time.div_euclid(tick_ms)).unwrap_or(0);
            world.update_vault_meta_tick(tick_index);
        },
    );
    bench_profile_call("vault.refresh_vault_intake_states", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.refresh_vault_intake_states(probe_time))
    });
    bench_profile_call("vault.sync_promo_overhangs_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.sync_promo_overhangs_tick(probe_time);
    });
    bench_profile_call("vault.ensure_vault_campaigns", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.ensure_vault_campaigns();
    });
    bench_profile_call("vault.refresh_vault_promos_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.refresh_vault_promos_tick())
    });
    bench_profile_call("vault.update_vault_house_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.update_vault_house_tick(probe_time))
    });
    bench_profile_call("vault.refresh_provenance_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.refresh_provenance_tick(64))
    });
    bench_profile_call("vault.prune_vault_quotas", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.prune_vault_quotas();
    });

    macro_rules! bench_tick_step {
        ($label:expr, $iterations:expr, $body:expr) => {{
            bench_profile_call($label, $iterations, "", || {
                probe_time = probe_time.saturating_add(tick_ms);
                world.world_time_ms = probe_time;
                $body
            });
        }};
    }

    bench_tick_step!("predictions.on_predictions_tick", 5, {
        world.on_predictions_tick(probe_time);
    });
    bench_tick_step!("regime.on_sim_regime_tick", 5, {
        world.on_sim_regime_tick(probe_time);
    });
    bench_tick_step!("regime.on_forecasts_tick", 5, {
        world.on_forecasts_tick(probe_time);
    });
    bench_tick_step!("regime.on_instruments_tick", 5, {
        world.on_instruments_tick(probe_time);
    });
    bench_tick_step!("watchlist.on_sim_watchlist_tick", 3, {
        world.on_sim_watchlist_tick(probe_time);
    });
    bench_tick_step!("office.on_office_tick", 3, {
        world.on_office_tick(probe_time);
    });
    bench_tick_step!("progression.on_progression_tick", 3, {
        world.on_progression_tick(probe_time);
    });
    bench_tick_step!("maintenance.on_sim_bots_maintenance", 5, {
        world.on_sim_bots_maintenance(probe_time);
    });
    bench_tick_step!("maintenance.on_agent_business_tick", 5, {
        world.on_agent_business_tick(probe_time);
    });
    bench_tick_step!("maintenance.on_agent_realism_tick", 5, {
        world.on_agent_realism_tick(probe_time);
    });
    bench_tick_step!("maintenance.on_agent_lifecycle_tick", 5, {
        world.on_agent_lifecycle_tick(probe_time);
    });

    let accounting_actor = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .expect("active bot");
    bench_profile_call(
        "bots.refresh_agent_accounting",
        20,
        &format!("actor={accounting_actor}"),
        || black_box(world.refresh_agent_accounting(&accounting_actor)),
    );
    bench_profile_call(
        "bots.agent_financials",
        20,
        &format!("actor={accounting_actor}"),
        || black_box(world.agent_financials(&accounting_actor)),
    );

    let active_actors: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .collect();
    let mut wanted_probe: Option<(String, String, WantedFulfillRequest)> = None;
    for ad in world.wanted.ads.values() {
        if ad.status != WantedStatus::Open || ad.remaining == 0 || ad.criteria.requires_unique() {
            continue;
        }
        let Some(sku) = ad.criteria.sku.clone() else {
            continue;
        };
        if !world.catalog.sku(&sku).is_some_and(|meta| meta.stackable) {
            continue;
        }
        for stack in world.inventory.stacks.values() {
            if stack.owner_id == ad.poster_id
                || !active_actors.contains(&stack.owner_id)
                || stack.sku != sku
                || stack.qty < ad.remaining
                || stack.is_collateral()
                || stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
            {
                continue;
            }
            wanted_probe = Some((
                ad.id.clone(),
                stack.owner_id.clone(),
                WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine {
                        sku: sku.clone(),
                        qty: ad.remaining,
                    }],
                },
            ));
            break;
        }
        if wanted_probe.is_some() {
            break;
        }
    }
    if let Some((ad_id, seller_id, request)) = wanted_probe {
        let start = Instant::now();
        let result = world.fulfill_wanted_ad_as(&seller_id, &ad_id, &request, world.world_time_ms);
        let elapsed = start.elapsed();
        println!(
            "perf_stage_a_audit: wanted_fulfill_probe elapsed_ms={:.3} ok={} error={:?}",
            to_ms(elapsed),
            result.is_ok(),
            result.as_ref().err()
        );
    } else {
        println!("perf_stage_a_audit: wanted_fulfill_probe skipped=no_candidate");
    }

    let mut cow_ticks: Vec<Duration> = Vec::with_capacity(10);
    let mut cow_drops: Vec<Duration> = Vec::with_capacity(10);
    let mut cow_copy_bytes: Vec<u64> = Vec::with_capacity(10);
    for _ in 0..10 {
        let backup = world.clone();
        let before = engine::cow::partition_copy_bytes();
        let start = Instant::now();
        let summary = world.advance_ticks(1);
        let tick_elapsed = start.elapsed();
        let after = engine::cow::partition_copy_bytes();
        assert_eq!(summary.ticks, 1);
        let drop_start = Instant::now();
        drop(backup);
        let drop_elapsed = drop_start.elapsed();
        cow_ticks.push(tick_elapsed);
        cow_drops.push(drop_elapsed);
        cow_copy_bytes.push(after.saturating_sub(before));
    }
    let cow_tick_mean = mean_ms(&cow_ticks);
    let cow_drop_mean = mean_ms(&cow_drops);
    let copy_mb_mean = cow_copy_bytes
        .iter()
        .map(|bytes| *bytes as f64 / (1024.0 * 1024.0))
        .sum::<f64>()
        / f64::from(u32::try_from(cow_copy_bytes.len()).unwrap_or(1).max(1));
    println!(
        "perf_stage_a_audit: cow_backup ticks=10 tick_mean_ms={cow_tick_mean:.3} external_backup_drop_mean_ms={cow_drop_mean:.3} tick_plus_drop_mean_ms={:.3} partition_copy_mb_mean={copy_mb_mean:.3}",
        cow_tick_mean + cow_drop_mean
    );

    println!(
        "perf_stage_a_audit: total_elapsed_ms={:.3}",
        to_ms(overall_start.elapsed())
    );
}

#[test]
#[ignore = "release performance audit; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_clean_component_audit_200_ticks() {
    use std::collections::BTreeSet;

    use engine::wanted::{WantedFulfillRequest, WantedStatus, sku_matches_criteria};

    fn advance_probe_time(world: &mut World, probe_time: &mut i64, tick_ms: i64) -> i64 {
        *probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = *probe_time;
        *probe_time
    }

    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(active_agents >= 1_000);
    let profile = world
        .create_profile("Stage A Clean Audit", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    for tick in 0..200 {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    let tick_ms = world.rules.tick_ms.max(1);
    let current_tick = world.current_tick();
    println!(
        "perf_stage_a_clean: warm_ticks=200 current_tick={current_tick} world_time_ms={}",
        world.world_time_ms
    );

    bench_profile_call("cow.inventory_clone_drop", 5, "", || {
        let mut slot = world.inventory.clone();
        let len = slot.make_mut().stacks.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.bots_clone_drop", 5, "", || {
        let mut slot = world.bots.clone();
        let len = slot.make_mut().bots.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.market_clone_drop", 5, "", || {
        let mut slot = world.market.clone();
        let len = slot.make_mut().orders.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.supply_ledger_clone_drop", 5, "", || {
        let mut slot = world.supply_ledger.clone();
        let len = slot.make_mut().skus.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.tape_clone_drop", 5, "", || {
        let mut slot = world.tape.clone();
        let len = slot.make_mut().entries.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.mib_clone_drop", 5, "", || {
        let mut slot = world.mib.clone();
        let len = slot.make_mut().collected.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.world_events_clone_drop", 5, "", || {
        let mut slot = world.world_events.clone();
        let len = slot.make_mut().events.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.vault_clone_drop", 5, "", || {
        let mut slot = world.vault.clone();
        let len = slot.make_mut().skus.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.profiles_clone_drop", 5, "", || {
        let mut slot = world.profiles.clone();
        let len = slot.make_mut().len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.ledger_clone_drop", 5, "", || {
        let mut slot = world.ledger.clone();
        let len = slot.make_mut().len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.wanted_clone_drop", 5, "", || {
        let mut slot = world.wanted.clone();
        let len = slot.make_mut().ads.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.exchange_clone_drop", 5, "", || {
        let mut slot = world.exchange.clone();
        let len = slot.make_mut().offers.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.quiet_clone_drop", 5, "", || {
        let mut slot = world.quiet.clone();
        let len = slot.make_mut().deals.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.lots_clone_drop", 5, "", || {
        let mut slot = world.lots.clone();
        let len = slot.make_mut().lots.len();
        black_box(&slot);
        len
    });

    let mut probe_time = world.world_time_ms;

    bench_profile_call("market.on_market_tick", 3, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_market_tick(time);
    });
    bench_profile_call("market.requote_liquidity", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        black_box(world.requote_liquidity(time))
    });
    bench_profile_call("market.on_market_maker_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_market_maker_tick(time);
    });
    bench_profile_call("market.process_advanced_orders_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.process_advanced_orders_tick(time);
    });
    bench_profile_call("market.on_auto_buy_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_auto_buy_tick(time);
    });
    bench_profile_call("market.expire_rfq", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.expire_rfq(time);
    });
    bench_profile_call("venues.on_venues_tick", 3, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_venues_tick(time);
    });
    bench_profile_call("venues.sweep_trade_lock_notifications", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        black_box(world.sweep_trade_lock_notifications(time))
    });

    bench_profile_call("vault.on_vault_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_vault_tick(time);
    });
    macro_rules! bench_probe_tick {
        ($label:expr, $body:expr) => {{
            bench_profile_call($label, 1, "", || {
                let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
                $body(time);
            });
        }};
    }
    bench_probe_tick!("vault.update_vault_meta_tick", |time: i64| {
        let tick_index = u64::try_from(time.div_euclid(tick_ms)).unwrap_or(0);
        world.update_vault_meta_tick(tick_index);
    });
    bench_probe_tick!("vault.refresh_vault_intake_states", |time: i64| {
        black_box(world.refresh_vault_intake_states(time));
    });
    bench_probe_tick!("vault.sync_promo_overhangs_tick", |time: i64| {
        world.sync_promo_overhangs_tick(time);
    });
    bench_probe_tick!("vault.ensure_vault_campaigns", |_time: i64| {
        world.ensure_vault_campaigns();
    });
    bench_probe_tick!("vault.refresh_vault_promos_tick", |_time: i64| {
        black_box(world.refresh_vault_promos_tick());
    });
    bench_probe_tick!("vault.update_vault_house_tick", |time: i64| {
        black_box(world.update_vault_house_tick(time));
    });
    bench_probe_tick!("vault.refresh_provenance_tick", |_time: i64| {
        black_box(world.refresh_provenance_tick(64));
    });
    bench_probe_tick!("vault.prune_vault_quotas", |_time: i64| {
        world.prune_vault_quotas();
    });

    bench_probe_tick!("world_events.on_world_events_tick", |time: i64| {
        world.on_world_events_tick(time);
    });
    bench_probe_tick!("world_events.process_booms_tick", |time: i64| {
        world.process_booms_tick(time);
    });
    bench_probe_tick!("world_events.news_tick", |time: i64| {
        world.news_tick(time);
    });
    bench_probe_tick!("world_events.rivals_tick", |time: i64| {
        world.rivals_tick(time);
    });
    bench_probe_tick!("world_events.analyst_tick", |time: i64| {
        world.analyst_tick(time);
    });
    bench_probe_tick!("world_events.league_tick", |time: i64| {
        world.league_tick(time);
    });
    bench_probe_tick!("world_events.on_realism_tick", |time: i64| {
        world.on_realism_tick(time);
    });
    bench_probe_tick!("world_events.on_market_events_tick", |time: i64| {
        world.on_market_events_tick(time);
    });
    bench_probe_tick!("world_events.signal_diffusion_tick", |time: i64| {
        world.signal_diffusion_tick(time);
    });
    bench_probe_tick!("world_events.recompute_macro_state", |time: i64| {
        world.recompute_macro_state(time);
    });
    bench_probe_tick!("world_events.sync_active_event_kinds", |time: i64| {
        world.sync_active_event_kinds(time);
    });

    bench_probe_tick!("predictions.on_predictions_tick", |time: i64| {
        world.on_predictions_tick(time);
    });
    bench_probe_tick!("regime.on_sim_regime_tick", |time: i64| {
        world.on_sim_regime_tick(time);
    });
    bench_probe_tick!("regime.on_forecasts_tick", |time: i64| {
        world.on_forecasts_tick(time);
    });
    bench_probe_tick!("regime.on_instruments_tick", |time: i64| {
        world.on_instruments_tick(time);
    });
    bench_probe_tick!("watchlist.on_sim_watchlist_tick", |time: i64| {
        world.on_sim_watchlist_tick(time);
    });
    bench_probe_tick!("office.on_office_tick", |time: i64| {
        world.on_office_tick(time);
    });
    bench_probe_tick!("progression.on_progression_tick", |time: i64| {
        world.on_progression_tick(time);
    });
    bench_probe_tick!("maintenance.on_sim_bots_maintenance", |time: i64| {
        world.on_sim_bots_maintenance(time);
    });
    bench_probe_tick!("maintenance.on_agent_business_tick", |time: i64| {
        world.on_agent_business_tick(time);
    });
    bench_probe_tick!("maintenance.on_agent_realism_tick", |time: i64| {
        world.on_agent_realism_tick(time);
    });
    bench_probe_tick!("maintenance.on_agent_lifecycle_tick", |time: i64| {
        world.on_agent_lifecycle_tick(time);
    });
    bench_probe_tick!("maintenance.refresh_agent_reputation", |time: i64| {
        black_box(world.refresh_agent_reputation(time));
    });
    bench_probe_tick!("maintenance.refresh_agent_careers", |time: i64| {
        black_box(world.refresh_agent_careers(time));
    });

    let accounting_actor = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .expect("active bot");
    bench_profile_call(
        "bots.refresh_agent_accounting",
        10,
        &format!("actor={accounting_actor}"),
        || black_box(world.refresh_agent_accounting(&accounting_actor)),
    );
    bench_profile_call(
        "bots.agent_financials",
        10,
        &format!("actor={accounting_actor}"),
        || black_box(world.agent_financials(&accounting_actor)),
    );

    let active_actors: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .collect();
    let mut wanted_candidates: Vec<(String, String, WantedFulfillRequest)> = Vec::new();
    for ad in world.wanted.ads.values() {
        if ad.status != WantedStatus::Open
            || ad.remaining == 0
            || ad.expires_at_ms <= world.world_time_ms
            || ad.criteria.requires_unique()
        {
            continue;
        }
        let Some(sku) = ad.criteria.sku.clone() else {
            continue;
        };
        if !world.catalog.sku(&sku).is_some_and(|meta| meta.stackable)
            || !sku_matches_criteria(&world, &sku, &ad.criteria)
        {
            continue;
        }
        for stack in world.inventory.stacks.values() {
            if stack.owner_id == ad.poster_id
                || !active_actors.contains(&stack.owner_id)
                || stack.sku != sku
                || stack.qty < ad.remaining
                || stack.is_collateral()
                || stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
            {
                continue;
            }
            wanted_candidates.push((
                ad.id.clone(),
                stack.owner_id.clone(),
                WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![engine::wanted::StackLine {
                        sku: sku.clone(),
                        qty: ad.remaining,
                    }],
                },
            ));
            break;
        }
        if wanted_candidates.len() >= 10 {
            break;
        }
    }
    let mut wanted_attempts = 0usize;
    for (ad_id, seller_id, request) in wanted_candidates {
        wanted_attempts += 1;
        let start = Instant::now();
        let result = world.fulfill_wanted_ad_as(&seller_id, &ad_id, &request, world.world_time_ms);
        let elapsed = start.elapsed();
        println!(
            "perf_stage_a_clean: wanted_fulfill attempt={wanted_attempts} elapsed_ms={:.3} ok={} error={:?}",
            to_ms(elapsed),
            result.is_ok(),
            result.as_ref().err()
        );
        if result.is_ok() {
            break;
        }
    }
    if wanted_attempts == 0 {
        println!("perf_stage_a_clean: wanted_fulfill skipped=no_candidate");
    }

    let mut cow_ticks: Vec<Duration> = Vec::with_capacity(5);
    let mut cow_drops: Vec<Duration> = Vec::with_capacity(5);
    for _ in 0..5 {
        let backup = world.clone();
        let start = Instant::now();
        let summary = world.advance_ticks(1);
        let tick_elapsed = start.elapsed();
        assert_eq!(summary.ticks, 1);
        let drop_start = Instant::now();
        drop(backup);
        cow_drops.push(drop_start.elapsed());
        cow_ticks.push(tick_elapsed);
    }
    println!(
        "perf_stage_a_clean: cow_backup ticks=5 tick_mean_ms={:.3} external_backup_drop_mean_ms={:.3} current_tick={}",
        mean_ms(&cow_ticks),
        mean_ms(&cow_drops),
        world.current_tick()
    );

    println!(
        "perf_stage_a_clean: total_elapsed_ms={:.3}",
        to_ms(overall_start.elapsed())
    );
}
