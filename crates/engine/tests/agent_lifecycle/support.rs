//! Shared fixtures, constants and helpers for agent lifecycle integration tests.

use domain::content::config::GameConfig;
use domain::enums::Venue;
use engine::economy::money_supply;
use engine::tape::TapePrintInput;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;

pub(super) fn configured_world(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

pub(super) fn small_enabled_config(_config: &mut GameConfig) {}

pub(super) fn enabled_world(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    configured_world(seed, |config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = [
            "market_maker",
            "flipper",
            "sniper",
            "collector_fund",
            "whale",
            "casual_cohort",
            "unboxer_alchemist",
            "analyst",
        ]
        .into_iter()
        .map(|archetype| (archetype.to_string(), 1_u32))
        .collect();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 60;
        config.simulation.population.max_archived = 64;
        config.simulation.population.birth_cadence_ticks = 1;
        config.simulation.population.retire_cadence_ticks = 2;
        config.simulation.population.replenish_delay_ticks = 2;
        config.simulation.population.max_births_per_tick = 2;
        config.simulation.population.max_retirements_per_tick = 1;
        configure(config);
    })
}

pub(super) fn assert_conserved(world: &mut World, label: &str) {
    let supply = money_supply(world);
    assert_eq!(
        supply.conservation_residual_cents, 0,
        "{label}: cash conservation residual"
    );
    assert_eq!(
        supply.total_cents, supply.external_net_inflow_cents,
        "{label}: total cash equals tracked external inflow"
    );
    world
        .validate_supply_ledger()
        .unwrap_or_else(|err| panic!("{label}: supply ledger invalid: {err:?}"));
}

pub(super) fn first_active_generated(world: &World, prefix: &str) -> engine::sim::bots::BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id.starts_with(prefix)
                && world.bot_balances_cents(&bot.actor_id).0.gt(&0)
                && world.bot_balances_cents(&bot.actor_id).1.gt(&0)
        })
        .or_else(|| {
            world.bots.bots.values().find(|bot| {
                bot.is_active()
                    && bot.id.starts_with(prefix)
                    && world.bot_balances_cents(&bot.actor_id).0 > 0
            })
        })
        .or_else(|| world.bots.bots.values().find(|bot| bot.is_active()))
        .unwrap_or_else(|| panic!("no active bot with prefix {prefix}"))
        .clone()
}

pub(super) fn tape_print(buyer: &str, seller: &str, price: i64) -> TapePrintInput {
    TapePrintInput {
        sku: "crate-4090_stack".to_string(),
        qty: 1,
        unit_price_cents: price,
        gross_cents: price,
        venue: Venue::Market,
        buyer_id: buyer.to_string(),
        seller_id: seller.to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    }
}

pub(super) fn stackable_tradable_sku(world: &World) -> String {
    world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("stackable tradable sku")
}
