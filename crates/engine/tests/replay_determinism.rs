//! Task T63 cross-platform deterministic replay fingerprint.
//!
//! The same fixed seed/commands/ticks must produce the same canonical
//! fingerprint on every platform/architecture. CI runs this test on Linux,
//! macOS and Windows runners, uploads the emitted fingerprint artifact and
//! compares them with `scripts/compare_replay_fingerprints.sh`.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Instant;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::world::{World, initialize_new_world};
use serde_json::Value;

const T0: i64 = 1_700_006_400_000;
const SEED: u64 = 730;
const TICKS: u64 = 12;
const SCENARIO: &str = "economy-depth-replay-v1";

fn small_bands() -> BTreeMap<String, u32> {
    [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 2_u32))
    .collect()
}

fn configure(config: &mut GameConfig) {
    config.simulation.population.enabled = true;
    config.simulation.population.include_founders = false;
    config.simulation.population.bands = small_bands();
    config.simulation.population.stress_multiplier_bps = 10_000;
    config.simulation.population.max_active = 64;
    config.simulation.population.max_archived = 64;
    config.simulation.scheduler.agent_actions_per_tick = 64;
    config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
    config
        .simulation
        .scheduler
        .max_actions_per_archetype_per_tick = 64;
    config.simulation.scheduler.max_actions_per_venue_per_tick = 64;
    config.simulation.scheduler.fairness_window_ticks = 20;
}

fn build_world(seed: u64, configure_override: impl FnOnce(&mut GameConfig)) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    configure_override(&mut content.config);
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world.speed = 1000;
    world
        .create_profile("Replay Fingerprint", Difficulty::Standard, None, T0)
        .expect("profile");
    world
}

fn normalized_snapshot(world: &World) -> Value {
    let mut value = world.to_snapshot_value().expect("snapshot");
    value["revision"] = serde_json::json!(0);
    if let Some(entries) = value["tape"]["entries"].as_array_mut() {
        for entry in entries {
            entry["revision"] = serde_json::json!(0);
        }
    }
    value
}

/// Canonical JSON with recursively sorted object keys (no platform/order
/// dependence) plus 64-bit FNV-1a for a compact portable hex fingerprint.
fn canonical_string(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).expect("key json"));
                out.push(':');
                canonical_string(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                canonical_string(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&serde_json::to_string(other).expect("value json")),
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn fingerprint(world: &World) -> String {
    let value = normalized_snapshot(world);
    let mut canonical = String::new();
    canonical_string(&value, &mut canonical);
    format!("{:016x}", fnv1a64(canonical.as_bytes()))
}

fn run_replay(seed: u64, ticks: u64, extra: impl FnOnce(&mut GameConfig)) -> (World, String) {
    let mut world = build_world(seed, extra);
    world.advance_ticks(ticks);
    let fp = fingerprint(&world);
    (world, fp)
}

fn write_artifact(fingerprint_hex: &str) {
    let Ok(path) = std::env::var("REPLAY_FINGERPRINT_OUT") else {
        return;
    };
    if path.trim().is_empty() {
        return;
    }
    let path = std::path::PathBuf::from(path);
    let path = if path.is_absolute() {
        path
    } else {
        // Cargo runs integration tests with cwd at the crate root; resolve
        // workspace-relative artifact paths from the repository root.
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path)
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create fingerprint artifact dir");
    }
    let schema_version = engine::world::WORLD_SCHEMA_VERSION;
    assert!(schema_version >= 1, "world schema version is positive");
    let content = format!(
        "scenario={SCENARIO}\nseed={SEED}\nticks={TICKS}\nschema_version={schema_version}\nfingerprint={fingerprint_hex}\ntarget_os={}\ntarget_arch={}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    assert!(
        content
            .lines()
            .any(|line| line == format!("schema_version={schema_version}")),
        "artifact must carry the derived world schema version"
    );
    std::fs::write(&path, content).expect("write replay fingerprint artifact");
}

#[test]
fn replay_fingerprint_is_deterministic_platform_portable_and_mismatch_sensitive() {
    let started = Instant::now();
    let (first, fp_first) = run_replay(SEED, TICKS, |_| {});
    let (second, fp_second) = run_replay(SEED, TICKS, |_| {});
    assert_eq!(
        fp_first, fp_second,
        "same seed/commands/ticks must yield identical replay fingerprint"
    );
    assert_eq!(
        normalized_snapshot(&first),
        normalized_snapshot(&second),
        "normalized snapshots must match"
    );
    assert_eq!(fp_first.len(), 16);
    assert!(fp_first.chars().all(|c| c.is_ascii_hexdigit()));

    // Chunked replay (3 + 4 + 5 ticks) must reach the same fingerprint.
    let mut chunked = build_world(SEED, |_| {});
    chunked.advance_ticks(3);
    chunked.advance_ticks(4);
    chunked.advance_ticks(5);
    assert_eq!(
        fp_first,
        fingerprint(&chunked),
        "chunked replay must produce identical fingerprint"
    );

    // Mismatch sensitivity: different seed or one extra tick changes the
    // fingerprint, so CI artifact comparison detects divergence.
    let (_, fp_other_seed) = run_replay(SEED + 1, TICKS, |_| {});
    assert_ne!(
        fp_first, fp_other_seed,
        "different seed must change fingerprint"
    );
    let (_, fp_more_ticks) = run_replay(SEED, TICKS + 1, |_| {});
    assert_ne!(
        fp_first, fp_more_ticks,
        "different tick count must change fingerprint"
    );

    // A tampered snapshot must fail replay-hydration equality rather than
    // silently producing the same fingerprint.
    let mut tampered = first.to_snapshot_value().expect("tampered base");
    tampered["world_time_ms"] = serde_json::json!(
        tampered["world_time_ms"]
            .as_i64()
            .unwrap_or(0)
            .saturating_add(1)
    );
    let original_roundtrip =
        World::from_snapshot_value(first.to_snapshot_value().expect("reload base"))
            .expect("original snapshot reloads");
    assert_eq!(fingerprint(&original_roundtrip), fp_first);
    let tampered_world = World::from_snapshot_value(tampered);
    assert!(
        tampered_world.is_err()
            || tampered_world.is_ok_and(|world| fingerprint(&world) != fp_first),
        "tampered replay input must not match baseline fingerprint"
    );

    write_artifact(&fp_first);
    let elapsed = started.elapsed();
    assert!(
        elapsed.as_secs() < 180,
        "replay determinism test exceeded 180s bound: {elapsed:?}"
    );
    let mut line = String::new();
    writeln!(
        line,
        "REPLAY_FINGERPRINT scenario={SCENARIO} seed={SEED} ticks={TICKS} fingerprint={fp_first} elapsed_ms={}",
        elapsed.as_millis()
    )
    .expect("format");
    print!("{line}");
}
