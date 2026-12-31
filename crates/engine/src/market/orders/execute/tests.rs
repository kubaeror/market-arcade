use std::collections::BTreeMap;

use domain::catalog::parse_catalog;
use domain::content::{CONTENT_FILES, parse_content};

use super::place::{
    FAIL_NEXT_ORDER_AFTER_MUTATION, INJECTED_ORDER_FAILURE_FIRED, PANIC_NEXT_ORDER_AFTER_MUTATION,
};
use crate::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

fn populated_world(seed: u64) -> World {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
    let catalog = parse_catalog(&catalog_text).expect("catalog parses");
    let documents = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = data_dir.join("content").join(format!("{stem}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            (stem.to_string(), text)
        })
        .collect::<BTreeMap<_, _>>();
    let mut content = parse_content(&documents).expect("content parses");
    let bands: BTreeMap<String, u32> = [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "unboxer_alchemist",
        "casual_cohort",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 4_u32))
    .collect();
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = bands;
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 64;
    content.config.simulation.population.max_archived = 64;
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.rules.booms.enabled = false;
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_time_ms = T0;
    world
}

#[test]
fn in_place_tick_order_failure_rolls_back_and_replays_atomically() {
    let mut baseline = populated_world(777);
    baseline.advance_ticks(1);
    let expected = baseline.to_snapshot_value().expect("baseline snapshot");

    let mut injected = populated_world(777);
    INJECTED_ORDER_FAILURE_FIRED.with(|flag| flag.set(false));
    FAIL_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
    injected.advance_ticks(1);

    assert!(
        INJECTED_ORDER_FAILURE_FIRED.with(std::cell::Cell::get),
        "tick must execute at least one in-place order"
    );
    assert!(!injected.tick_in_progress);
    assert!(!injected.tick_safe_mode);
    assert!(!injected.order_mutation_started);
    assert_eq!(
        injected.to_snapshot_value().expect("injected snapshot"),
        expected,
        "failed in-place order must roll back and replay identically"
    );
}

#[test]
fn in_place_tick_order_failure_replays_prior_ticks_in_checkpoint_window() {
    let mut baseline = populated_world(779);
    for _ in 0..5 {
        baseline.advance_ticks(1);
    }
    let expected = baseline.to_snapshot_value().expect("baseline snapshot");

    let mut injected = populated_world(779);
    for _ in 0..4 {
        injected.advance_ticks(1);
    }
    assert!(injected.tick_checkpoint_snapshot.is_some());
    INJECTED_ORDER_FAILURE_FIRED.with(|flag| flag.set(false));
    FAIL_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
    injected.advance_ticks(1);

    assert!(
        INJECTED_ORDER_FAILURE_FIRED.with(std::cell::Cell::get),
        "fifth tick must execute at least one in-place order"
    );
    assert!(!injected.tick_in_progress);
    assert!(!injected.tick_safe_mode);
    assert!(!injected.order_mutation_started);
    assert_eq!(
        injected.to_snapshot_value().expect("injected snapshot"),
        expected,
        "checkpoint rollback must replay prior window ticks before safe retry"
    );
}

#[test]
fn in_place_tick_order_failure_refreshes_checkpoint_after_external_partition_mutation() {
    let mut baseline = populated_world(780);
    baseline.advance_ticks(2);
    let now = baseline.world_time_ms;
    let _ = baseline.create_profile(
        "External Mutation",
        domain::enums::Difficulty::Standard,
        None,
        now,
    );
    baseline.advance_ticks(1);
    let expected = baseline.to_snapshot_value().expect("baseline snapshot");

    let mut injected = populated_world(780);
    injected.advance_ticks(2);
    let now = injected.world_time_ms;
    let _ = injected.create_profile(
        "External Mutation",
        domain::enums::Difficulty::Standard,
        None,
        now,
    );
    INJECTED_ORDER_FAILURE_FIRED.with(|flag| flag.set(false));
    FAIL_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
    injected.advance_ticks(1);

    assert!(INJECTED_ORDER_FAILURE_FIRED.with(std::cell::Cell::get));
    assert_eq!(
        injected.to_snapshot_value().expect("injected snapshot"),
        expected,
        "external CowSlot mutation must invalidate the old checkpoint window"
    );
}

#[test]
fn tick_panic_resets_transient_flags() {
    let mut world = populated_world(778);
    PANIC_NEXT_ORDER_AFTER_MUTATION.with(|flag| flag.set(true));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        world.advance_ticks(1);
    }));
    assert!(outcome.is_err(), "injected panic must unwind");
    assert!(!world.tick_in_progress);
    assert!(!world.tick_safe_mode);
    assert!(!world.order_mutation_started);
}
