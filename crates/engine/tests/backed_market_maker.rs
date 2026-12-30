//! Legacy single-actor backed Market Maker retirement tests (Task T35 migration).
//!
//! The previous executable `market_maker_core` venue tests were intentionally
//! replaced by account-backed sharded liquidity desk coverage in
//! `tests/market_liquidity.rs`. This file keeps migration/cleanup coverage for
//! persisted legacy state: the actor never seeds or quotes again, and any
//! surviving open state is cleanly disabled/cancelled on hydration.

mod common;

use engine::market::{MARKET_MAKER_ACTOR_ID, MarketMakerVenueState, MarketMakerVenueStatus};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

#[test]
fn legacy_backed_venue_never_seeds_in_fresh_worlds() {
    let (mut world, _catalog) = common::market_world(T0);
    assert!(
        !world.rules.market_maker.backed_enabled,
        "committed config marks retired legacy backed venue disabled"
    );
    assert!(!world.market_maker_backed_enabled());
    world.rules.market_maker.backed_enabled = true;
    assert!(
        !world.market_maker_backed_enabled(),
        "even a legacy true flag cannot re-enable retired venue"
    );
    world.hydrate_market_maker().expect("hydrate no-op");
    assert!(!world.market_maker.seeded);
    assert_eq!(world.market_maker.status, MarketMakerVenueStatus::Unseeded);
    assert!(world.market_maker.active_skus.is_empty());
    assert!(world.market_maker.quote_order_ids.is_empty());
    assert!(
        world
            .market
            .orders
            .values()
            .all(|order| order.owner_id != MARKET_MAKER_ACTOR_ID)
    );
    let summary = world.market_maker_summary();
    assert!(!summary.enabled);
    assert!(!summary.seeded);
    assert_eq!(summary.actor_id, None);
}

#[test]
fn legacy_persisted_state_is_disabled_and_cleaned_on_hydration() {
    let (mut world, _catalog) = common::market_world(T0);
    let sku = world
        .market
        .seeds
        .keys()
        .next()
        .cloned()
        .expect("seeded SKU");
    world.market_maker = MarketMakerVenueState {
        seeded: true,
        actor_id: MARKET_MAKER_ACTOR_ID.to_string(),
        active_skus: vec![sku],
        quote_order_ids: vec!["legacy_quote".to_string()],
        status: MarketMakerVenueStatus::Active,
        requote_pending: true,
        ..MarketMakerVenueState::default()
    }
    .into();
    world.hydrate_market_maker().expect("legacy cleanup");
    assert!(!world.market_maker.seeded);
    assert_eq!(world.market_maker.status, MarketMakerVenueStatus::Unseeded);
    assert!(world.market_maker.active_skus.is_empty());
    assert!(world.market_maker.quote_order_ids.is_empty());
    assert!(!world.market_maker.requote_pending);
    assert!(!world.market_maker_backed_enabled());
    world
        .requote_market_maker(world.world_time_ms, true)
        .expect("no-op");
    assert!(world.market_maker.active_skus.is_empty());
    let summary = world.market_maker_summary();
    assert!(!summary.enabled);
    assert!(!summary.seeded);
    assert_eq!(summary.actor_id, None);
    assert_eq!(summary.open_orders, 0);
    let mut clone: World = world.clone();
    clone.on_market_maker_tick(world.world_time_ms);
    assert_eq!(clone.market_maker.status, MarketMakerVenueStatus::Unseeded);
}
