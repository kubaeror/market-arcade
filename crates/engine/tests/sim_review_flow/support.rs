//! Shared fixtures and constants for simulation review flow tests.

use domain::enums::Difficulty;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const TICK: i64 = 300_000;
pub(super) const DAY: i64 = 86_400_000;

pub(super) fn load_world_with_profile() -> (World, String) {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    let profile = world
        .create_profile("Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}
