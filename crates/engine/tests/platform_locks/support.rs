//! Shared fixtures and helpers for platform-scoped trade-lock tests.

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::market::requests::OrderRequest;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const STICKER: &str = "sticker-34_stack";
pub(super) const OTHER_STICKER: &str = "sticker-103_stack";
pub(super) const TARGET_STACK: &str = "keychain-5_stack";

pub(super) fn setup() -> World {
    let (mut world, _) = common::market_world(T0);
    world.bots.initialized = true;
    world.bots.bots.clear();
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world
}

pub(super) fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

pub(super) fn fund(world: &mut World, profile: &str, market_cents: i64, vault_cents: i64) {
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.market_cents = market_cents;
    profile.balances.vault_cents = vault_cents;
}

pub(super) fn unlock_contact(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let entry = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    entry.unlocked = true;
    entry.level = level;
}

pub(super) fn sell_order(sku: &str, price: i64, qty: i64) -> OrderRequest {
    OrderRequest {
        kind: "limit".to_string(),
        side: "sell".to_string(),
        sku: sku.to_string(),
        price_cents: Some(price),
        qty,
        ..OrderRequest::default()
    }
}

pub(super) fn assert_locked_for<T: std::fmt::Debug>(
    result: Result<T, WorldError>,
    expected_unlock: i64,
) {
    match result {
        Err(WorldError::ItemLocked { unlock_at_ms, .. }) => {
            assert_eq!(unlock_at_ms, expected_unlock);
        }
        Err(other) => panic!("expected ItemLocked, got {other:?}"),
        Ok(ok) => panic!("expected ItemLocked, got {ok:?}"),
    }
}
