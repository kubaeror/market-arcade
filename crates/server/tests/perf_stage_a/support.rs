use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use domain::enums::TradePlatform;
use engine::world::{World, initialize_new_world};
use server::bootstrap::{default_data_dir, load_catalog_data, load_content_data};

pub(super) const DAY_MS: i64 = 86_400_000;
pub(super) const T0: i64 = 7 * DAY_MS * 1000;
pub(super) const TICKS: usize = 900;
pub(super) const SNAPSHOT_AT: [usize; 2] = [100, 900];
pub(super) const SANITY_TIMEOUT_SECS: u64 = 1_800;

pub(super) fn load_world() -> World {
    let data_dir = default_data_dir();
    let catalog = load_catalog_data(&data_dir).expect("catalog");
    let content = load_content_data(&data_dir.join("content")).expect("content");
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    assert_eq!(world.seed, 730, "benchmark world must use seed 730");
    world
}

pub(super) fn to_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

pub(super) fn percentile(sorted: &[Duration], pct: usize) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let rank = (pct.saturating_mul(sorted.len())).div_ceil(100).max(1);
    sorted[(rank - 1).min(sorted.len() - 1)]
}

pub(super) fn mean_ms(slice: &[Duration]) -> f64 {
    if slice.is_empty() {
        return 0.0;
    }
    let total_ms: f64 = slice.iter().map(|duration| to_ms(*duration)).sum();
    let count = f64::from(u32::try_from(slice.len()).unwrap_or(u32::MAX).max(1));
    total_ms / count
}

pub(super) fn select_capacity_eligible_buyback_sku(
    world: &World,
    actor_id: &str,
) -> Option<String> {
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

pub(super) fn report_component_times(name: &str, durations: &[Duration], extra: &str) {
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

pub(super) fn report_snapshot(world: &World, ticks: usize) {
    let value_start = Instant::now();
    let value = world.to_snapshot_value().expect("snapshot value");
    let to_value_ms = to_ms(value_start.elapsed());

    let fingerprint_start = Instant::now();
    let (fingerprint, fingerprint_bytes) =
        server::snapshot::snapshot_fingerprint_with_len(&value).expect("fingerprint snapshot");
    let fingerprint_ms = to_ms(fingerprint_start.elapsed());

    let encode_start = Instant::now();
    let encoded = engine::snapshot::encode_world_snapshot(world).expect("encode world snapshot");
    let encode_ms = to_ms(encode_start.elapsed());

    let decode_start = Instant::now();
    let decoded = engine::snapshot::decode_world_snapshot(&encoded).expect("decode world snapshot");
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

pub(super) fn bench_profile_call<T>(
    label: &str,
    iterations: usize,
    extra: &str,
    mut call: impl FnMut() -> T,
) {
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
