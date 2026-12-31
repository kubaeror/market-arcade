//! Shared fixtures and helpers for information diffusion and NPC rivalry tests.

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::world::{World, initialize_new_world};

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const TICK: i64 = 300_000;
pub(super) const DAY: i64 = 86_400_000;

pub(super) fn enabled_world_with(seed: u64, configure: impl FnOnce(&mut GameConfig)) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = [
        ("market_maker", 4_u32),
        ("flipper", 4),
        ("sniper", 2),
        ("collector_fund", 2),
        ("whale", 2),
        ("casual_cohort", 2),
        ("unboxer_alchemist", 2),
        ("analyst", 2),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 64;
    content.config.simulation.population.max_archived = 64;
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world =
        initialize_new_world(&catalog, &content, &config, seed, T0).expect("world initializes");
    world
        .create_profile("T53 Tester", Difficulty::Standard, None, T0)
        .expect("profile");
    world.ensure_bots_initialized(T0);
    world
}

pub(super) fn enabled_world(seed: u64) -> World {
    enabled_world_with(seed, |_| {})
}

pub(super) fn silence_world_events(world: &mut World) {
    let day = engine::progression::time::day_index(T0);
    world.world_events.content.flash_events.clear();
    world.world_events.content.macro_events.clear();
    world.world_events.content.world_events.clear();
    world.world_events.content.boom_events.clear();
    world.world_events.active_booms.clear();
    world.world_events.boom_history.clear();
    world.world_events.events.clear();
    world.world_events.signals = engine::world_events::SignalBoardState::default();
    world.world_events.last_daily_beat_day = Some(day);
    world.world_events.last_day_index = Some(day);
    world.leagues.last_day_index = Some(day);
    world.world_events.last_director_slot =
        Some(T0.div_euclid(engine::world_events::DIRECTOR_SLOT_MS));
    world.leagues.analyst.consensus_day = day;
    world.world_time_ms = T0;
}

pub(super) fn quiet_world_with(seed: u64, configure: impl FnOnce(&mut GameConfig)) -> World {
    let mut world = enabled_world_with(seed, configure);
    silence_world_events(&mut world);
    world
}

pub(super) fn quiet_world_for_diffusion(seed: u64) -> World {
    quiet_world_with(seed, |config| {
        config.simulation.news_diffusion.min_delay_ticks = 1;
        config.simulation.news_diffusion.max_delay_ticks = 4;
        config.simulation.news_diffusion.noise_bps = 1_500;
    })
}

pub(super) fn first_active_with_archetype(world: &World, archetype: &str) -> String {
    world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == archetype)
        .map(|bot| bot.id.clone())
        .min()
        .expect("active archetype firm")
}

pub(super) fn stackable_sku(world: &World) -> String {
    world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .min()
        .expect("stackable sku")
}
