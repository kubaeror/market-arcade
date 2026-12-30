//! T58 full harness probes: boom lifecycle bounds, machine-readable report
//! output and 1k/2k compressed snapshot budgets.

use std::path::Path;
use std::time::Instant;

use domain::content::config::GameConfig;
use engine::world::initialize_new_world;
use importer::harness::{
    HARNESS_SEED, HarnessOptions, HarnessPopulation, check_harness_invariants_full, load_data,
    run_boom_scenario, run_harness,
};

const T0: i64 = 1_700_006_400_000;

fn data_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn curated_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

#[test]
#[ignore = "release full-catalog boom lifecycle; run with --release -- --ignored"]
fn sticker_boom_lifecycle_bounds() {
    let (catalog, content) = load_data(&data_dir()).expect("load data");
    match run_boom_scenario(&catalog, &content, HARNESS_SEED) {
        Ok(metrics) => {
            assert!((800..=8_500).contains(&metrics.peak_reference_rise_bps));
            assert!(metrics.end_reference_move_bps.abs() <= 1_000);
            assert!(metrics.supply_injected_qty > 0);
            let event_mix = metrics
                .notes
                .split("event_mix=")
                .nth(1)
                .expect("boom metrics record live event-mix counts");
            let counts: Vec<usize> = event_mix
                .split(':')
                .map(|value| value.parse::<usize>().expect("event-mix count"))
                .collect();
            assert!(
                counts.len() == 4 && counts[..3].iter().all(|count| *count > 0),
                "boom scenario must preserve scheduled flash/macro/world event templates: {event_mix}"
            );
            eprintln!(
                "boom ok: rise={} pre={} peak={} end={} fvm_peak={} supply={} event_mix={event_mix}",
                metrics.peak_reference_rise_bps,
                metrics.pre_reference_cents,
                metrics.peak_reference_cents,
                metrics.end_reference_cents,
                metrics.peak_fvm_rise_bps,
                metrics.supply_injected_qty
            );
        }
        Err(err) => panic!("boom scenario failed: {err}"),
    }
}

#[test]
#[ignore = "release full-catalog harness JSON summary; run with --release -- --ignored"]
fn machine_readable_harness_summary_serializes_invariant_matrix() {
    let report = run_harness(&HarnessOptions {
        data_dir: data_dir(),
        long: false,
        days: Some(1),
        json: true,
        population: HarnessPopulation::Committed,
    })
    .expect("full-catalog harness runs");
    let json = serde_json::to_value(&report).expect("report json");
    assert_eq!(json["days"], 1);
    let matrix = json["invariant_matrix"]
        .as_object()
        .expect("invariant matrix object");
    assert!(matrix.contains_key("money_conservation"));
    assert!(matrix.contains_key("supply_ledger_consistency"));
    assert!(matrix.contains_key("account_isolation_and_eligibility"));
    assert!(matrix.contains_key("tape_and_ledger_attribution"));
    assert!(
        matrix
            .values()
            .all(|check| check["passed"].as_bool() == Some(true)),
        "all aggregated invariant matrix rows must pass: {matrix:?}"
    );
    let agent = &json["agents"][0];
    assert_eq!(agent["snapshot_roundtrip_equal"].as_bool(), Some(true));
    assert!(agent["snapshot_compressed_bytes"].as_u64().unwrap_or(0) > 0);
    assert!(agent["snapshot_uncompressed_bytes"].as_u64().unwrap_or(0) > 0);
    assert!(agent["deep"]["wealth_gini_bps"].as_i64().is_some());
}

#[test]
#[ignore = "day 1 full-catalog all-tradable invariant sweep; run with --release -- --ignored"]
fn full_catalog_all_tradable_invariant_sweep_covers_every_sku() {
    let started = Instant::now();
    let (catalog, content) = load_data(&data_dir()).expect("load full data");
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, HARNESS_SEED, T0)
        .expect("full catalog world");
    world.advance_ticks(1);
    let report = check_harness_invariants_full(&world).expect("full-catalog invariant sweep");
    let elapsed_ms = started.elapsed().as_millis();
    assert!(
        report.passed(),
        "all-tradable full-catalog invariant sweep failed"
    );
    assert_eq!(
        report.checks_run,
        engine::invariants::INVARIANT_REGISTRY.len()
    );
    assert!(
        report.scope_skus > 1_000,
        "full-catalog sweep must cover full tradable universe, got {}",
        report.scope_skus
    );
    let budget_ms = if cfg!(debug_assertions) {
        600_000
    } else {
        180_000
    };
    assert!(
        elapsed_ms < budget_ms,
        "full-catalog sweep took {elapsed_ms} ms (budget {budget_ms} ms)"
    );
    eprintln!(
        "{}",
        serde_json::json!({
            "scenario": "full_catalog_all_tradable_sweep",
            "scope_skus": report.scope_skus,
            "checks_run": report.checks_run,
            "checks_passed": report.checks_passed,
            "total_samples": report.total_samples,
            "elapsed_ms": elapsed_ms,
        })
    );
}

fn build_scale_world(stress: bool) -> (engine::world::World, Instant) {
    let started = Instant::now();
    let (catalog, mut content) = load_data(&curated_dir()).expect("curated data");
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = true;
    content.config.simulation.population.stress_multiplier_bps = 20_000;
    if stress {
        content.config.simulation.population.bands =
            domain::content::config::default_population_bands()
                .into_iter()
                .map(|(archetype, count)| (archetype, count.saturating_mul(2)))
                .collect();
        content.config.simulation.population.max_active = 4_000;
        content.config.simulation.population.max_archived = 4_000;
    }
    let config: GameConfig = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("scale world");
    (world, started)
}

#[test]
#[ignore = "nightly release 1k/2k compressed snapshot budgets; run with --release -- --ignored"]
fn population_1k_2k_compressed_snapshot_budgets_release() {
    for (label, expected, stress) in [
        ("1k_default", 1_000_usize, false),
        ("2k_stress", 2_000_usize, true),
    ] {
        let (world, started) = build_scale_world(stress);
        let build_ms = started.elapsed().as_millis();
        let bands = world.active_agent_band_counts();
        assert_eq!(bands.values().sum::<usize>(), expected, "{label}: bands");
        let encode_start = Instant::now();
        let encoded = engine::snapshot::encode_world_snapshot(&world).expect("encode");
        let encode_ms = encode_start.elapsed().as_millis();
        let meta = engine::snapshot::inspect_snapshot(&encoded).expect("inspect");
        let encoded_again = engine::snapshot::encode_world_snapshot(&world).expect("re-encode");
        assert_eq!(encoded, encoded_again, "{label}: deterministic envelope");
        assert!(
            encoded.len()
                < usize::try_from(engine::snapshot::SNAPSHOT_SIZE_TARGET_BYTES).unwrap_or(0),
            "{label}: compressed {} bytes must stay < 32 MiB",
            encoded.len()
        );
        let budget_ms = if cfg!(debug_assertions) {
            600_000
        } else {
            120_000
        };
        assert!(
            build_ms < budget_ms,
            "{label}: build {build_ms} ms exceeds {budget_ms} ms"
        );
        eprintln!(
            "{}",
            serde_json::json!({
                "scenario": label,
                "population": expected,
                "build_ms": build_ms,
                "encode_ms": encode_ms,
                "snapshot_compressed_bytes": encoded.len(),
                "snapshot_uncompressed_bytes": meta.uncompressed_len,
                "bands": bands,
            })
        );
    }
}
