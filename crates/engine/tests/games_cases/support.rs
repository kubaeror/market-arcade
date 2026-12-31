//! Shared fixtures and helpers for game cases integration tests.

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{GameCaseDef, GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::progression::time::DAY_MS;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 10 * DAY_MS;

pub(super) type FullData = (Catalog, ContentBundle, PriceBook, GamesArtifact);

pub(super) fn full_data() -> &'static FullData {
    static FULL: OnceLock<FullData> = OnceLock::new();
    FULL.get_or_init(|| {
        let dir = common::repository_data_dir();
        let catalog_text =
            std::fs::read_to_string(dir.join("catalog.json")).expect("read full catalog.json");
        let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
        let (_, content) = common::load_catalog_and_content(&dir);
        let pricebook_text =
            std::fs::read_to_string(dir.join("pricebook.json")).expect("read full pricebook.json");
        let book = parse_pricebook(&pricebook_text).expect("full pricebook parses");
        let games_text =
            std::fs::read_to_string(dir.join("games.json")).expect("read full games.json");
        let artifact = parse_games_artifact(&games_text).expect("games artifact parses");
        (catalog, content, book, artifact)
    })
}

pub(super) fn full_world_at(now_ms: i64) -> (World, String) {
    let (catalog, content, book, artifact) = full_data();
    let sha = "a".repeat(64);
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        &content,
        &config,
        730,
        now_ms,
        Some((book, &sha)),
    )
    .expect("full world initializes");
    world
        .attach_games_catalog(artifact.clone())
        .expect("games catalog attaches");
    let profile = world
        .create_profile("Games Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

pub(super) fn case_def(world: &World, case_id: &str) -> GameCaseDef {
    world
        .games_catalog
        .case(case_id)
        .cloned()
        .unwrap_or_else(|| panic!("case {case_id} exists"))
}

pub(super) fn clear_events(world: &mut World) {
    let now = world.world_time_ms;
    world.world_events.active_booms.clear();
    for event in &mut world.world_events.events {
        if event.end_at_ms > now {
            event.end_at_ms = now;
        }
    }
    world.world_events.boom_history.clear();
}
