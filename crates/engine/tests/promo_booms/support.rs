//! Shared constants, fixtures and helpers for promo campaign and boom tests.

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use engine::world::{World, initialize_new_world};

use crate::common;

pub(super) const T0: i64 = 7 * 86_400_000 * 1000;

pub(super) fn load() -> (Catalog, ContentBundle) {
    let data_dir = common::curated_data_dir();
    common::load_catalog_and_content(&data_dir)
}

pub(super) fn new_world_at(seed: u64, now_ms: i64) -> World {
    let (catalog, content) = load();
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, seed, now_ms).expect("world initializes")
}

pub(super) fn new_world() -> World {
    new_world_at(730, T0)
}

pub(super) fn clear_booms_for_test(world: &mut World) {
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.boom_history.clear();
    world.world_events.last_boom_started_ms = None;
    world.world_events.next_boom_due_ms = None;
    world.world_events.boom_cooldowns.clear();
    world.world_events.boom_bootstrapped = true;
    world.rules.booms.cadence_ms = 10_000_000_000;
    world.rules.booms.bust_chance_bps = 0;
    world.sync_active_event_kinds(world.world_time_ms);
}
