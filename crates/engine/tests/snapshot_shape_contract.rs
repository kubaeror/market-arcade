//! Freezes the top-level JSON snapshot shape before the B4 `World`
//! composition refactor. Any intentional top-level key change must update
//! the frozen sorted list below in the same change.

mod common;

use std::collections::BTreeMap;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::world::{World, initialize_new_world};
use serde_json::Value;

const T0: i64 = 1_700_006_400_000;
const SEED: u64 = 730;
const TICKS: u64 = 12;

/// Sorted top-level keys of the representative snapshot below.
const EXPECTED_TOP_LEVEL_KEYS: &[&str] = &[
    "active_session",
    "active_trade_lock_multiplier_bps",
    "armory_offer_cache",
    "bots",
    "catalog_schema_version",
    "catalog_version",
    "catchup_progress",
    "codes",
    "contacts",
    "content_version",
    "created_at_ms",
    "credit",
    "deadlines",
    "economy",
    "exchange",
    "fundamentals",
    "idempotency",
    "inventory",
    "last_catchup",
    "last_clock_real_ms",
    "last_watchlist_tick",
    "leagues",
    "ledger",
    "liquidity",
    "lots",
    "market",
    "mib",
    "next_ledger_id",
    "next_profile_serial",
    "next_session_serial",
    "office",
    "offline_reports",
    "otc",
    "predictions",
    "profiles",
    "progression",
    "quiet",
    "revision",
    "rng",
    "rules",
    "schema_version",
    "seed",
    "session_ended_at_ms",
    "snapshot_meta",
    "speed",
    "supply_ledger",
    "tape",
    "ticks_processed",
    "trade_journal",
    "trade_lock_notified",
    "vault",
    "venue_accounts",
    "wanted",
    "world_events",
    "world_time_ms",
];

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

fn representative_world() -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, SEED, T0)
        .expect("curated world initializes");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world.speed = 1000;
    world
        .create_profile("Snapshot Shape", Difficulty::Standard, None, T0)
        .expect("profile created");
    world.advance_ticks(TICKS);
    world
}

fn top_level_keys(value: &Value) -> Vec<&str> {
    let object = value.as_object().expect("snapshot is a JSON object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

#[test]
fn snapshot_top_level_shape_and_roundtrip_contract_hold() {
    let world = representative_world();
    let value = world.to_snapshot_value().expect("snapshot serializes");
    let keys = top_level_keys(&value);
    assert_eq!(
        keys, EXPECTED_TOP_LEVEL_KEYS,
        "top-level snapshot keys changed; update the frozen sorted contract list deliberately. actual sorted keys: {keys:?}"
    );

    let decoded = World::from_snapshot_value(value.clone()).expect("snapshot decodes");
    let roundtrip_value = decoded
        .to_snapshot_value()
        .expect("roundtrip snapshot serializes");
    assert_eq!(
        top_level_keys(&roundtrip_value),
        keys,
        "roundtrip changed top-level snapshot keys"
    );
    assert_eq!(
        roundtrip_value, value,
        "roundtrip changed the canonical snapshot value (fingerprint/content drift)"
    );
}
