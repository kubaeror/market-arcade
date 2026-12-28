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
use std::time::{Duration, Instant};

use domain::enums::Difficulty;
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
