//! Task 12 performance checks (ignored by default). Run in release mode:
//!
//! ```sh
//! cargo test --release -p server --test perf -- --ignored --nocapture
//! ```
//!
//! Reports snapshot JSON size and encode/decode timings, 7-day offline
//! catch-up timing and x1000 one-game-day tick throughput. Results are
//! recorded in `docs/BALANCE.md` and `docs/ARCHITECTURE.md`.

use std::time::{Duration, Instant};

use domain::enums::Difficulty;
use engine::world::{World, initialize_new_world};
use server::bootstrap::{default_data_dir, load_catalog_data, load_content_data};

const DAY_MS: i64 = 86_400_000;
const T0: i64 = 7 * DAY_MS * 1000;

// Release budgets for the production `data/` catalog (38,330 SKUs, seed 730,
// 1,000 active agents). The historical 12 s / 2.5 s / 32 MB budgets in
// `docs/BALANCE.md` R11 were measured on the curated 4,108-SKU engine world;
// once the full source catalog expanded `data/` by ~9.3x, a full-catalog tick
// was already ~65 ms in the earlier A4 stage profile (~131 s per 7-day
// catch-up); that A4 workload reference predates later supply/bot/model load
// and the container-EV/campaign fixes, so it is a lower-bound reference rather
// than a like-for-like target. The full harness measured ~105 s per simulated
// day and the 7-day canonical JSON snapshot is ~59 MB. Budgets are calibrated
// with ~2x headroom over the measured full-catalog release runs (222.6-314.6 s
// catch-up, ~110-156 ms/tick average, and 37.2-56.9 s per day under shared-host
// load) after restoring the container-EV/campaign hot paths, while keeping
// the nightly `rust-slow` step (20 min cap) safe.
const RELEASE_CATCHUP_7D_BUDGET: Duration = Duration::from_secs(600);
const RELEASE_DAY_BUDGET: Duration = Duration::from_secs(120);
const MAX_SNAPSHOT_JSON_BYTES: usize = 96 * 1024 * 1024;

fn load_world() -> World {
    let data_dir = default_data_dir();
    let catalog = load_catalog_data(&data_dir).expect("catalog");
    let content = load_content_data(&data_dir.join("content")).expect("content");
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_snapshot_catchup_and_x1000_ticks() {
    // Snapshot save/load timing + size after a 7-day simulation.
    let mut catchup_world = load_world();
    catchup_world
        .create_profile("Perf Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    catchup_world.last_clock_real_ms = T0;
    let catchup_start = Instant::now();
    let summary = catchup_world.catch_up_offline(T0 + 7 * DAY_MS);
    let catchup_elapsed = catchup_start.elapsed();
    println!(
        "perf: 7d_offline_catchup_ms={} ticks={} ticks_processed={}",
        catchup_elapsed.as_millis(),
        summary.ticks,
        catchup_world.ticks_processed
    );
    assert_eq!(summary.ticks, 2_016);

    let clone_start = Instant::now();
    let mut cloned = catchup_world.clone();
    for _ in 0..4 {
        cloned = std::hint::black_box(catchup_world.clone());
    }
    let clone_avg_ms = clone_start.elapsed().as_millis() / 5;
    assert_eq!(cloned.revision, catchup_world.revision);
    let value_start = Instant::now();
    let mut snapshot_value = catchup_world.to_snapshot_value().expect("snapshot value");
    for _ in 0..4 {
        snapshot_value = catchup_world.to_snapshot_value().expect("snapshot value");
    }
    let to_value_avg_ms = value_start.elapsed().as_millis() / 5;
    let fingerprint_start = Instant::now();
    let mut fingerprint_bytes = 0_u64;
    for _ in 0..5 {
        let (_, bytes) = server::snapshot::snapshot_fingerprint_with_len(&snapshot_value)
            .expect("fingerprint snapshot");
        fingerprint_bytes = bytes;
    }
    let fingerprint_avg_ms = fingerprint_start.elapsed().as_millis() / 5;
    let encode_start = Instant::now();
    let mut encoded = Vec::new();
    for _ in 0..5 {
        encoded = serde_json::to_vec(&snapshot_value).expect("encode snapshot");
    }
    let encode_avg_ms = encode_start.elapsed().as_millis() / 5;
    assert_eq!(
        u64::try_from(encoded.len()).expect("len fits u64"),
        fingerprint_bytes,
        "streaming fingerprint byte count must match to_vec"
    );
    let codec_start = Instant::now();
    let mut compressed = Vec::new();
    for _ in 0..5 {
        compressed =
            engine::snapshot::encode_world_snapshot(&catchup_world).expect("encode snapshot");
    }
    let codec_avg_ms = codec_start.elapsed().as_millis() / 5;
    println!(
        "perf: snapshot_uncompressed_bytes={} snapshot_compressed_bytes={} snapshot_encode_avg_ms={encode_avg_ms} snapshot_codec_avg_ms={codec_avg_ms} world_clone_avg_ms={clone_avg_ms} snapshot_to_value_avg_ms={to_value_avg_ms} snapshot_fingerprint_avg_ms={fingerprint_avg_ms}",
        encoded.len(),
        compressed.len()
    );
    assert!(
        compressed.len() < 32 * 1024 * 1024,
        "compressed snapshot unexpectedly large: {} bytes",
        compressed.len()
    );
    let decode_start = Instant::now();
    let decoded = engine::snapshot::decode_world_snapshot(&compressed).expect("decode world");
    let decode_ms = decode_start.elapsed().as_millis();
    println!("perf: snapshot_decode_ms={decode_ms}");
    assert_eq!(decoded.revision, catchup_world.revision);
    assert_eq!(decoded.world_time_ms, catchup_world.world_time_ms);
    let persisted_start = Instant::now();
    let store = std::sync::Arc::new(persistence::MemoryWorldStore::new());
    let snapshot = runtime::snapshot::stored_world_from_world(&catchup_world, T0 + 7 * DAY_MS)
        .expect("stored snapshot");
    assert_eq!(snapshot.state, compressed);
    println!(
        "perf: stored_snapshot_bytes={} uncompressed_bytes={}",
        snapshot.state.len(),
        snapshot.uncompressed_bytes
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        use persistence::WorldStore;
        store.save(snapshot).await.expect("memory save");
        let loaded = store.load().await.expect("memory load");
        assert!(loaded.is_some());
    });
    println!(
        "perf: store_save_load_ms={}",
        persisted_start.elapsed().as_millis()
    );

    // x1000 throughput proxy: one game day = 288 ticks.
    let mut throughput_world = load_world();
    throughput_world
        .create_profile("Perf Throughput", Difficulty::Standard, None, T0)
        .expect("profile");
    let day_start = Instant::now();
    throughput_world.advance_ticks(288);
    let day_elapsed = day_start.elapsed();
    println!(
        "perf: x1000_game_day_ms={} ticks_processed={}",
        day_elapsed.as_millis(),
        throughput_world.ticks_processed
    );

    if !cfg!(debug_assertions) {
        assert!(
            catchup_elapsed <= RELEASE_CATCHUP_7D_BUDGET,
            "7-day catch-up exceeded {} s full-catalog release budget ({catchup_elapsed:?})",
            RELEASE_CATCHUP_7D_BUDGET.as_secs()
        );
        assert!(
            day_elapsed <= RELEASE_DAY_BUDGET,
            "one-day tick batch exceeded {} s full-catalog release budget ({day_elapsed:?})",
            RELEASE_DAY_BUDGET.as_secs()
        );
    }
    assert!(
        encoded.len() < MAX_SNAPSHOT_JSON_BYTES,
        "snapshot JSON unexpectedly large: {} bytes",
        encoded.len()
    );
}
