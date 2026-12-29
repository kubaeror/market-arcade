//! Order source classification coverage for `World::classify_order_source`.

mod common;

use domain::enums::Difficulty;
use engine::market::{MarketMakerVenueState, OrderSource};
use engine::sim::bots::BotFirm;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn world_with_bots() -> World {
    let (mut world, _catalog) = common::market_world(T0);
    world.ensure_bots_initialized(T0);
    world
}

fn active_bot_actor(world: &World) -> String {
    world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .expect("seeded active bot")
        .actor_id
        .clone()
}

fn manual_bot(firm_id: &str, actor_id: &str) -> BotFirm {
    BotFirm {
        id: firm_id.to_string(),
        actor_id: actor_id.to_string(),
        name: firm_id.to_string(),
        archetype: "flipper".to_string(),
        status: "active".to_string(),
        ..BotFirm::default()
    }
}

#[test]
fn active_indexed_bot_actor_classifies_as_bot() {
    let world = world_with_bots();
    let actor = active_bot_actor(&world);
    assert_eq!(world.classify_order_source(&actor), OrderSource::Bot);
}

#[test]
fn profile_classifies_as_trader() {
    let (mut world, _catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Source Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    assert_eq!(
        world.classify_order_source(&profile.id),
        OrderSource::Trader
    );
}

#[test]
fn market_maker_precedence_wins_over_bot_and_profile() {
    let (mut world, _catalog) = common::market_world(T0);
    let profile = world
        .create_profile("MM Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.market_maker = MarketMakerVenueState {
        seeded: true,
        actor_id: profile.id.clone(),
        ..MarketMakerVenueState::default()
    }
    .into();
    assert_eq!(
        world.classify_order_source(&profile.id),
        OrderSource::BackedMarketMaker
    );

    let world = world_with_bots();
    let actor = active_bot_actor(&world);
    let mut world = world;
    world.market_maker = MarketMakerVenueState {
        seeded: true,
        actor_id: actor.clone(),
        ..MarketMakerVenueState::default()
    }
    .into();
    assert_eq!(
        world.classify_order_source(&actor),
        OrderSource::BackedMarketMaker
    );
}

#[test]
fn venue_account_classifies_as_venue_account() {
    let (mut world, _catalog) = common::market_world(T0);
    let desk = "bot_manual_venue_desk";
    engine::economy::ensure_funded_venue_seed_account(&mut world, desk, T0).expect("venue account");
    assert_eq!(world.classify_order_source(desk), OrderSource::VenueAccount);
}

#[test]
fn former_and_frozen_bot_actors_are_not_bots() {
    let mut world = world_with_bots();
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype != "market_maker")
        .expect("retirable seeded bot")
        .id
        .clone();
    let actor = world.bots.bots[&firm_id].actor_id.clone();
    assert!(world.retire_agent(&firm_id, T0 + 1_000));
    assert!(!world.bots.bots.contains_key(&firm_id));
    assert!(world.bots.former_agents.contains_key(&firm_id));
    assert!(world.bots.frozen_agents.contains_key(&firm_id));

    // Retired actors remain in the alias index but the indexed firm is gone
    // from `bots.bots`, so the indexed missing-firm branch must reject Bot and
    // fall through to the explicit venue-account outcome.
    assert!(world.profile(&actor).is_none());
    assert!(world.venue_accounts.accounts.contains_key(&actor));
    assert_eq!(
        world.classify_order_source(&actor),
        OrderSource::VenueAccount
    );
    assert_ne!(world.classify_order_source(&actor), OrderSource::Bot);
}

#[test]
fn manually_inserted_unindexed_bot_still_classifies_as_bot() {
    let (mut world, _catalog) = common::market_world(T0);
    let actor = "bot_manual_unindexed_actor";
    world
        .bots
        .bots
        .insert("firm_manual".to_string(), manual_bot("firm_manual", actor));
    assert_eq!(world.classify_order_source(actor), OrderSource::Bot);

    let custom_actor = "manual_custom_actor";
    world.bots.bots.insert(
        "firm_manual_custom".to_string(),
        manual_bot("firm_manual_custom", custom_actor),
    );
    assert_eq!(world.classify_order_source(custom_actor), OrderSource::Bot);
}

#[test]
fn unknown_actor_classifies_as_trader() {
    let (world, _catalog) = common::market_world(T0);
    assert_eq!(
        world.classify_order_source("unknown_actor_without_account"),
        OrderSource::Trader
    );
}
