//! Shared fixtures and helpers for credit-flow integration tests.

use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const DAY: i64 = 86_400_000;

pub(super) fn load_world() -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    world.bots.initialized = true;
    world.bots.bots.clear();
    world
}

pub(super) fn setup_actor(world: &mut World, actor: &str, vault_cents: i64) {
    let account = world
        .venue_accounts
        .accounts
        .entry(actor.to_string())
        .or_default();
    account.vault_cents = vault_cents;
    account.market_cents = 100_000;
    world.market.actor_cash.insert(actor.to_string(), 100_000);
}

pub(super) fn cheap_unique(world: &World) -> String {
    let mut list: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    list.sort();
    list[0].1.clone()
}

pub(super) fn cheap_stack(world: &World) -> String {
    let mut list: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    list.sort();
    list[0].1.clone()
}

pub(super) fn mint_collateral(
    world: &mut World,
    actor: &str,
    sku_unique: &str,
    sku_stack: &str,
) -> (String, String) {
    let instance = world
        .mint_instance(
            actor, sku_unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("instance");
    let stack = world
        .mint_stack(actor, sku_stack, 10, 20_000, "test", None, None)
        .expect("stack");
    (instance, stack)
}

pub(super) fn crash_fvm(world: &mut World, sku: &str, factor_bps: i64) {
    if let Some(state) = world.market.skus.get_mut(sku) {
        let new_ref =
            engine::valuation::mul_div_sat(state.reference_price_cents, factor_bps, 10_000).max(1);
        state.reference_price_cents = new_ref;
        state.reference_anchor_cents = new_ref;
        let new_fvm = engine::valuation::mul_div_sat(state.fvm_cents, factor_bps, 10_000).max(1);
        state.fvm_cents = new_fvm;
        state.fvm_tick_start_cents = new_fvm;
    }
}
