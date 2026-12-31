//! Task T63 deterministic in-repo fuzz/mutation property suite.
//!
//! Bounded seed corpus and iteration caps (override with
//! `VAULT730_FUZZ_ITERATIONS`, clamped to 16..=512) exercise malformed command
//! payloads, boundary numeric values, mutated config JSON and mutated world
//! snapshots. Every case must avoid panics and leave valid worlds/invariants
//! intact; runtime is asserted under an explicit ceiling.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use domain::rng::splitmix64;
use engine::economy::money_supply;
use engine::invariants::{InvariantScope, check_world};
use engine::market::requests::OrderRequest;
use engine::vault::{BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest};
use engine::wanted::{WantedAdRequest, WantedCriteria};
use engine::world::{World, initialize_new_world};
use serde_json::{Value, json};

const T0: i64 = 1_700_006_400_000;
const MAX_ITERATIONS: usize = 512;

fn iteration_budget() -> usize {
    std::env::var("VAULT730_FUZZ_ITERATIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(64)
        .clamp(16, MAX_ITERATIONS)
}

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

fn fuzz_world(seed: u64) -> (World, String, String) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    {
        let config = &mut content.config;
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = small_bands();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 64;
        config.simulation.population.max_archived = 64;
        config.simulation.scheduler.agent_actions_per_tick = 32;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 32;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 32;
        config.simulation.scheduler.fairness_window_ticks = 20;
    }
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    let profile = world
        .create_profile("Fuzz Target", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    // Ensure at least one stack is owned for sell/buyback boundary cases.
    let mut skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .collect();
    skus.sort();
    let sku = skus.into_iter().next().expect("tradable stackable sku");
    let meta = world.catalog.sku(&sku).expect("sku meta").clone();
    world
        .mint_stack(
            &profile,
            &sku,
            4,
            meta.seed_price_cents.saturating_mul(4).max(100),
            "fuzz_fixture",
            None,
            None,
        )
        .expect("mint fixture stack");
    (world, profile, sku)
}

fn assert_world_clean(world: &World, label: &str) {
    let report = check_world(world, &InvariantScope::sampled(world, 16));
    assert!(
        report.passed(),
        "{label}: invariant failures: {:?}",
        report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| (&check.id, &check.failure))
            .collect::<Vec<_>>()
    );
    let supply = money_supply(world);
    assert_eq!(
        supply.conservation_residual_cents, 0,
        "{label}: money conservation residual"
    );
    world
        .validate_supply_ledger()
        .unwrap_or_else(|err| panic!("{label}: invalid supply ledger: {err}"));
    for profile in &world.profiles {
        assert!(
            profile.balances.market_cents >= 0,
            "{label}: negative market"
        );
        assert!(profile.balances.vault_cents >= 0, "{label}: negative vault");
    }
}

fn pick_i64(roll: u64) -> i64 {
    match roll % 8 {
        0 => i64::MIN,
        1 => -1,
        2 => 0,
        3 => 1,
        4 => 1_000_000,
        5 => i64::MAX,
        6 => i64::MAX - 1,
        _ => i64::try_from(roll % 100_000).unwrap_or(0),
    }
}

const OVERSIZED_COLLECTION: usize = 129;

fn collection_len(roll: u64) -> usize {
    match roll % 5 {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 8,
        _ => OVERSIZED_COLLECTION,
    }
}

fn record_collection_len(len: usize, saw_empty: &mut bool, saw_oversized: &mut bool) {
    if len == 0 {
        *saw_empty = true;
    }
    if len >= OVERSIZED_COLLECTION {
        *saw_oversized = true;
    }
}

fn pick_u64(roll: u64) -> u64 {
    match roll % 6 {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => u64::MAX,
        4 => u64::MAX - 1,
        _ => roll % 64,
    }
}

fn pick_string(roll: u64, valid_sku: &str) -> String {
    match roll % 8 {
        0 => String::new(),
        1 => valid_sku.to_string(),
        2 => "nonexistent-sku".to_string(),
        3 => "x".repeat(4096),
        4 => "\u{0000}\u{fffd}".to_string(),
        5 => "../../etc/passwd".to_string(),
        6 => format!("sku-{}", roll % 97),
        _ => format!("{}_stack", roll % 1_000_000),
    }
}

#[test]
fn malformed_command_corpus_never_panics_or_breaks_invariants() {
    let started = Instant::now();
    let iterations = iteration_budget();

    // Explicit malformed JSON strings/values across request schemas.
    let malformed_json = [
        "",
        "null",
        "[]",
        "\"string\"",
        "{}",
        "{\"qty\":1e999}",
        "{\"qty\":-9223372036854775808}",
        "{\"qty\":9223372036854775807,\"kind\":\"limit\",\"side\":\"buy\",\"price_cents\":-1}",
        "{\"kind\":\"\\u0000\\u0000\",\"side\":\"sideways\",\"sku\":\"\",\"price_cents\":null}",
        "{\"items\":[{\"qty\":-1,\"sku\":\"\"}],\"expected_total_cents\":9223372036854775807}",
    ];
    for raw in malformed_json {
        for field in ["order", "checkout", "buyback", "wanted"] {
            let outcome: Result<(), String> = catch_unwind(AssertUnwindSafe(|| match field {
                "order" => {
                    let _ = serde_json::from_str::<OrderRequest>(raw);
                }
                "checkout" => {
                    let _ = serde_json::from_str::<CheckoutRequest>(raw);
                }
                "buyback" => {
                    let _ = serde_json::from_str::<BuybackRequest>(raw);
                }
                _ => {
                    let _ = serde_json::from_str::<WantedAdRequest>(raw);
                }
            }))
            .map_err(|_| format!("panic parsing malformed {field} payload: {raw}"));
            assert!(outcome.is_ok(), "{}", outcome.unwrap_err());
        }
    }

    let (mut world, profile, sku) = fuzz_world(730);
    let mut rejected = 0u32;
    let mut accepted = 0u32;
    let mut saw_empty_collection = false;
    let mut saw_oversized_collection = false;
    for step in 0..iterations {
        // Real mutable splitmix64 stream: every draw advances state, so
        // independent fields/collections are not correlated copies.
        let mut rng_state = 0xF00D_u64 ^ (step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = || {
            rng_state = rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            splitmix64(rng_state)
        };
        let command = step % 4;
        let outcome: Result<bool, String> = catch_unwind(AssertUnwindSafe(|| {
            let before = world.clone();
            match command {
                0 => {
                    let instance_ids = (next() % 2 == 0).then(|| {
                        let len = collection_len(next());
                        if len == 0 {
                            saw_empty_collection = true;
                        }
                        if len >= OVERSIZED_COLLECTION {
                            saw_oversized_collection = true;
                        }
                        (0..len)
                            .map(|index| match index % 4 {
                                0 => String::new(),
                                1 => "inst_\u{0}".to_string(),
                                2 => "i".repeat(2048),
                                _ => format!("inst_{index}"),
                            })
                            .collect::<Vec<_>>()
                    });
                    let request = OrderRequest {
                        kind: pick_string(next(), ""),
                        side: pick_string(next(), "buy"),
                        sku: pick_string(next(), &sku),
                        price_cents: (next() % 2 == 0).then(|| pick_i64(next())),
                        qty: pick_i64(next()),
                        tip_qty: (next() % 2 == 0).then(|| pick_i64(next())),
                        instance_ids,
                        max_price_per_unit_cents: (next() % 2 == 0).then(|| pick_i64(next())),
                        min_price_per_unit_cents: (next() % 2 == 0).then(|| pick_i64(next())),
                        quote_id: (next() % 2 == 0).then(|| pick_string(next(), "quote_1")),
                        trigger_price_cents: (next() % 2 == 0).then(|| pick_i64(next())),
                        trigger_on: (next() % 2 == 0).then(|| pick_string(next(), "last")),
                        trail_offset_bps: (next() % 2 == 0).then(|| pick_i64(next())),
                        peg_offset_bps: (next() % 2 == 0).then(|| pick_i64(next())),
                    };
                    let preview = world.preview_order(&profile, &request);
                    assert!(
                        world == before,
                        "preview_order must not mutate world at step {step}"
                    );
                    let placed = world.place_order(&profile, &request, world.world_time_ms);
                    if placed.is_err() {
                        assert!(
                            world == before,
                            "rejected place_order must not mutate world at step {step}"
                        );
                    }
                    Ok(preview.is_ok() || placed.is_ok())
                }
                1 => {
                    let len = collection_len(next());
                    record_collection_len(
                        len,
                        &mut saw_empty_collection,
                        &mut saw_oversized_collection,
                    );
                    let lines = (0..len)
                        .map(|_| CheckoutLineRequest {
                            instance_id: (next() % 2 == 0).then(|| pick_string(next(), "inst")),
                            sku: (next() % 2 == 0).then(|| pick_string(next(), &sku)),
                            qty: (next() % 2 == 0).then(|| pick_u64(next())),
                            expected_unit_price_cents: (next() % 2 == 0).then(|| pick_i64(next())),
                        })
                        .collect();
                    let request = CheckoutRequest {
                        items: lines,
                        expected_total_cents: (next() % 2 == 0).then(|| pick_i64(next())),
                        accept_changed: next() % 2 == 0,
                    };
                    let preview = world.preview_checkout(&profile, &request);
                    assert!(
                        world == before,
                        "preview_checkout must not mutate world at step {step}"
                    );
                    let executed = world.execute_checkout(&profile, &request, world.world_time_ms);
                    if executed.is_err() {
                        assert!(
                            world == before,
                            "rejected execute_checkout must not mutate world at step {step}"
                        );
                    }
                    Ok(preview.is_ok() || executed.is_ok())
                }
                2 => {
                    let len = collection_len(next());
                    record_collection_len(
                        len,
                        &mut saw_empty_collection,
                        &mut saw_oversized_collection,
                    );
                    let lines = (0..len)
                        .map(|_| BuybackLineRequest {
                            instance_id: (next() % 2 == 0).then(|| pick_string(next(), "inst")),
                            sku: (next() % 2 == 0).then(|| pick_string(next(), &sku)),
                            qty: (next() % 2 == 0).then(|| pick_u64(next())),
                            stack_id: None,
                        })
                        .collect();
                    let request = BuybackRequest { items: lines };
                    let preview = world.preview_buyback(&profile, &request);
                    assert!(
                        world == before,
                        "preview_buyback must not mutate world at step {step}"
                    );
                    let executed = world.execute_buyback(&profile, &request, world.world_time_ms);
                    if executed.is_err() {
                        assert!(
                            world == before,
                            "rejected execute_buyback must not mutate world at step {step}"
                        );
                    }
                    Ok(preview.is_ok() || executed.is_ok())
                }
                _ => {
                    let request = WantedAdRequest {
                        criteria: WantedCriteria {
                            sku: (next() % 2 == 0).then(|| pick_string(next(), &sku)),
                            base_id: (next() % 2 == 0).then(|| pick_string(next(), "base")),
                            wear: (next() % 2 == 0).then(|| pick_string(next(), "fn")),
                            edition: (next() % 2 == 0).then(|| pick_string(next(), "normal")),
                            float_min_micro: (next() % 2 == 0).then(|| pick_i64(next())),
                            float_max_micro: (next() % 2 == 0).then(|| pick_i64(next())),
                            pattern_tier: (next() % 2 == 0).then(|| pick_string(next(), "tier1")),
                            min_stickers: (next() % 2 == 0)
                                .then(|| u8::try_from(next() % 256).unwrap_or(0)),
                            required_sticker_sku: (next() % 2 == 0)
                                .then(|| pick_string(next(), "sticker")),
                            certified_only: next() % 2 == 0,
                            featured_only: next() % 2 == 0,
                            crafted_only: next() % 2 == 0,
                        },
                        quantity: pick_u64(next()),
                        price_per_unit_cents: pick_i64(next()),
                        partial_fill: next() % 2 == 0,
                        duration_ms: (next() % 2 == 0).then(|| pick_i64(next())),
                        title: pick_string(next(), "wanted"),
                    };
                    let created = world.create_wanted_ad(&profile, &request, world.world_time_ms);
                    if let Ok(ref ad) = created {
                        let _ = world.cancel_wanted_ad(&profile, &ad.id, world.world_time_ms);
                    } else {
                        assert!(
                            world == before,
                            "rejected create_wanted_ad must not mutate world at step {step}"
                        );
                    }
                    Ok(created.is_ok())
                }
            }
        }))
        .unwrap_or_else(|_| panic!("panic executing malformed command step {step}"));
        match outcome {
            Ok(true) => accepted = accepted.saturating_add(1),
            Ok(false) => rejected = rejected.saturating_add(1),
            Err(err) => panic!("fuzz step {step}: {err}"),
        }
        if step % 8 == 7 {
            world.advance_ticks(1);
            assert_world_clean(&world, &format!("fuzz step {step}"));
        }
    }
    assert_world_clean(&world, "fuzz command corpus final");
    assert!(
        saw_empty_collection && saw_oversized_collection,
        "command corpus must explicitly exercise empty and oversized collections"
    );
    assert!(
        rejected > 0,
        "malformed command corpus must include rejected inputs (accepted={accepted}, rejected={rejected})"
    );
    assert!(
        started.elapsed().as_secs() < 120,
        "fuzz command corpus exceeded 120s bound: {:?}",
        started.elapsed()
    );
}

#[test]
fn mutated_config_and_state_inputs_never_panic_or_break_hydration() {
    let started = Instant::now();
    let iterations = iteration_budget();

    // Random/mutated config JSON inputs: either cleanly rejected or accepted
    // and validated deterministically; never panic.
    let base_config_text =
        std::fs::read_to_string(common::curated_data_dir().join("content/config.json"))
            .expect("read curated config");
    let base_config_value: Value = serde_json::from_str(&base_config_text).expect("config value");
    let base_config: GameConfig =
        serde_json::from_value(base_config_value.clone()).expect("config");
    assert!(base_config.validate().is_ok(), "curated config valid");

    let mut config_accepted = 0usize;
    let mut config_rejected = 0usize;
    for step in 0..iterations {
        let roll = splitmix64(0x00C0_FFEE_u64 ^ (step as u64).wrapping_mul(0xD1B5_4A32_D192_ED03));
        let mut mutated = base_config_value.clone();
        mutate_value(&mut mutated, roll, 0);
        let result = catch_unwind(AssertUnwindSafe(|| {
            let parsed: Result<GameConfig, _> = serde_json::from_value(mutated);
            match parsed {
                Ok(config) => {
                    let _ = config.validate();
                    true
                }
                Err(_) => false,
            }
        }));
        match result {
            Ok(true) => config_accepted += 1,
            Ok(false) => config_rejected += 1,
            Err(panic_payload) => {
                panic!("panic parsing mutated config at step {step}: {panic_payload:?}");
            }
        }
    }
    assert!(
        config_rejected > 0,
        "config mutation fuzzing must reject malformed configs (accepted={config_accepted})"
    );

    // Mutated/corrupted world snapshot JSON inputs: invalid states reject
    // cleanly; any accepted hydrated world stays invariant-clean and reloads.
    let (world, _profile, _sku) = fuzz_world(731);
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut state_accepted = 0usize;
    let mut state_rejected = 0usize;
    for step in 0..iterations {
        let roll = splitmix64(0x5EED_u64 ^ (step as u64).wrapping_mul(0xA24B_AED4_963E_E407));
        let mut mutated = snapshot.clone();
        mutate_value(&mut mutated, roll, 0);
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            match World::from_snapshot_value(mutated) {
                Ok(world) => {
                    world
                        .validate_invariants()
                        .expect("hydrated state passes intrinsic invariants");
                    assert_eq!(
                        money_supply(&world).conservation_residual_cents,
                        0,
                        "accepted current-schema hydrated state must conserve money"
                    );
                    world.validate_supply_ledger().unwrap_or_else(|err| {
                        panic!("hydrated state invalid supply ledger: {err}")
                    });
                    for profile in &world.profiles {
                        assert!(
                            profile.balances.market_cents >= 0 && profile.balances.vault_cents >= 0,
                            "hydrated state must not contain negative balances"
                        );
                    }
                    let reloaded = World::from_snapshot_value(
                        world
                            .to_snapshot_value()
                            .expect("reserialize hydrated world"),
                    )
                    .expect("reloaded hydrated world");
                    assert_eq!(
                        normalized_reload(&world),
                        normalized_reload(&reloaded),
                        "hydrated world must round-trip stably"
                    );
                    true
                }
                Err(_) => false,
            }
        }));
        match outcome {
            Ok(true) => state_accepted += 1,
            Ok(false) => state_rejected += 1,
            Err(panic_payload) => {
                panic!("panic hydrating mutated snapshot at step {step}: {panic_payload:?}");
            }
        }
    }
    assert!(
        state_rejected > 0,
        "state mutation fuzzing must reject malformed states (accepted={state_accepted})"
    );
    assert!(
        started.elapsed().as_secs() < 120,
        "fuzz config/state suite exceeded 120s bound: {:?}",
        started.elapsed()
    );
}

#[test]
fn hydrated_snapshot_with_storage_ledger_mismatch_is_rejected() {
    let (world, _profile, _sku) = fuzz_world(733);
    let mut broken = world.to_snapshot_value().expect("snapshot");
    broken["inventory"]["stacks"] = json!({});
    let err = World::from_snapshot_value(broken)
        .expect_err("inconsistent supply ledger/storage must be rejected");
    assert!(
        err.to_string().contains("supply ledger"),
        "unexpected rejection: {err}"
    );
}

#[test]
fn legacy_untracked_house_reserve_exemption_is_explicit_and_current_residual_rejected() {
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/snapshots");
    for name in ["v2_current.json", "v1_pre_bump.json"] {
        let text = std::fs::read_to_string(fixtures.join(name)).expect("read legacy fixture");
        let value: Value = serde_json::from_str(&text).expect("parse legacy fixture");
        let migrated = engine::world::migrate_snapshot(value).expect("migrate legacy fixture");
        let legacy = World::from_snapshot_value(migrated).expect("legacy empty fixture allowed");
        let supply = money_supply(&legacy);
        assert_ne!(
            supply.conservation_residual_cents, 0,
            "{name}: legacy fixture exercises untracked house reserve allowance"
        );
        assert!(legacy.profiles.is_empty());
        assert!(legacy.bots.bots.is_empty());
        assert_eq!(supply.house_cents, supply.total_cents);
        assert_eq!(supply.external_net_inflow_cents, 0);
    }

    // A populated current-schema world hydrates normally; corrupting tracked
    // external inflow (or any wallet/economy balance) is rejected explicitly.
    let (world, _profile, _sku) = fuzz_world(732);
    assert_eq!(money_supply(&world).conservation_residual_cents, 0);
    let mut broken = world.to_snapshot_value().expect("snapshot");
    let inflow = broken["economy"]["external_net_inflow_cents"]
        .as_i64()
        .expect("tracked external inflow field");
    broken["economy"]["external_net_inflow_cents"] = json!(inflow.saturating_add(1));
    let err = World::from_snapshot_value(broken).expect_err("current residual must be rejected");
    assert!(
        err.to_string().contains("money conservation residual"),
        "unexpected rejection: {err}"
    );
}

fn normalized_reload(world: &World) -> Value {
    let mut value = world.to_snapshot_value().expect("snapshot");
    value["revision"] = json!(0);
    if let Some(entries) = value["tape"]["entries"].as_array_mut() {
        for entry in entries {
            entry["revision"] = json!(0);
        }
    }
    value
}

/// Deterministic recursive JSON mutation: bounded depth and bounded values.
fn mutate_value(value: &mut Value, seed: u64, depth: usize) {
    let roll = splitmix64(seed ^ (depth as u64).wrapping_mul(0x94D0_49BB_1331_11EB));
    match value {
        Value::Object(map) => {
            if map.is_empty() || depth >= 6 || roll.is_multiple_of(7) {
                let replacement = match roll % 6 {
                    0 => Value::Null,
                    1 => Value::Bool(roll.is_multiple_of(2)),
                    2 => json!(i64::MIN),
                    3 => json!(i64::MAX),
                    4 => Value::String("x".repeat(2048)),
                    _ => json!(-1),
                };
                *value = replacement;
                return;
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            let index = usize::try_from((roll / 13) % keys.len() as u64).unwrap_or(0);
            let key = &keys[index];
            match roll % 5 {
                0 => {
                    map.remove(key);
                }
                1 => {
                    map.insert(key.clone(), Value::Null);
                }
                2 => {
                    map.insert(key.clone(), json!(i64::MAX));
                }
                3 => {
                    if let Some(child) = map.get_mut(key) {
                        mutate_value(child, seed.rotate_left(7), depth + 1);
                    }
                }
                _ => {
                    map.insert(key.clone(), Value::String("mutated".to_string()));
                }
            }
        }
        Value::Array(items) => {
            if items.is_empty() || depth >= 6 || roll.is_multiple_of(7) {
                *value = match roll % 4 {
                    0 => Value::Null,
                    1 => json!(i64::MIN),
                    2 => json!({}),
                    _ => json!([]),
                };
                return;
            }
            let index = usize::try_from((roll / 11) % items.len() as u64).unwrap_or(0);
            if roll.is_multiple_of(4) {
                items.remove(index);
            } else if let Some(child) = items.get_mut(index) {
                mutate_value(child, seed.rotate_left(11), depth + 1);
            }
        }
        _ => {
            *value = match roll % 5 {
                0 => Value::Null,
                1 => json!(i64::MIN),
                2 => json!(i64::MAX),
                3 => json!({}),
                _ => json!([]),
            };
        }
    }
}
