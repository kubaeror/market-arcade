//! Shared constants, fixtures and helpers for Vault Shop trade tests.

use domain::enums::Difficulty;
use engine::exchange::{ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest};
use engine::vault::HOUSE_RETAIL_ACTOR;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const STICKER: &str = "sticker-34_stack";
pub(super) const HIGH_STICKER: &str = "sticker-103_stack";
pub(super) const CHEAP: &str = "skin-24736fc09703_fn_normal";
pub(super) const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";
pub(super) const KEY: &str = "key-1385_stack";

pub(super) fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_promo_serial = 1;
    world.world_time_ms = T0;
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

pub(super) fn fund(world: &mut World, profile: &str, vault: i64, market: i64) {
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.vault_cents = vault;
    profile.balances.market_cents = market;
}

pub(super) fn house_stack_qty(world: &World, sku: &str) -> u64 {
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum()
}

pub(super) fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            sku,
            qty,
            price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            "vault_initial",
            None,
            None,
        )
        .expect("house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
}

pub(super) fn house_instance_id(world: &World, sku: &str) -> String {
    world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku)
        .map(|instance| instance.id.clone())
        .expect("house instance")
}

pub(super) fn profile_stack_ids(world: &World, owner: &str, sku: &str) -> Vec<String> {
    let mut ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == owner && stack.sku == sku)
        .map(|stack| stack.id.clone())
        .collect();
    ids.sort();
    ids
}

pub(super) fn give_stack_request(
    sku: &str,
    qty: u64,
    receive_sku: &str,
    receive_qty: u64,
) -> ShopTradeRequest {
    ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: sku.to_string(),
            qty,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(receive_sku.to_string()),
            qty: Some(receive_qty),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    }
}
