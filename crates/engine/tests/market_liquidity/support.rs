//! Shared fixtures and helpers for derived liquidity desk tests.

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::market::requests::OrderRequest;
use engine::world::{World, initialize_new_world};

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;

pub(super) fn enabled_world_with(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = true;
    content.config.simulation.population.bands = [
        ("market_maker", 6_u32),
        ("flipper", 6),
        ("sniper", 3),
        ("collector_fund", 3),
        ("whale", 2),
        ("casual_cohort", 4),
        ("unboxer_alchemist", 3),
        ("analyst", 2),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 512;
    content.config.simulation.population.max_archived = 512;
    configure(&mut content.config);
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

pub(super) fn enabled_world(seed: u64) -> (World, domain::catalog::Catalog) {
    let (world, catalog, _) = enabled_world_with(seed, |_| {});
    (world, catalog)
}

pub(super) fn tradable_skus(world: &World) -> Vec<String> {
    let mut skus: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    skus.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    skus.into_iter().map(|(_, sku)| sku).collect()
}

pub(super) fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    for (wallet, field, target, reference) in [
        (
            domain::enums::Wallet::Market,
            "market",
            1_000_000_000_i64,
            "test_market_liquidity_market",
        ),
        (
            domain::enums::Wallet::Vault,
            "vault",
            1_000_000_000_i64,
            "test_market_liquidity_vault",
        ),
    ] {
        let current = world.profile(&id).map_or(0, |profile| {
            if field == "market" {
                profile.balances.market_cents
            } else {
                profile.balances.vault_cents
            }
        });
        if target > current {
            engine::economy::fund_external_contribution(
                world,
                &id,
                wallet,
                target - current,
                engine::economy::ExternalFundingKind::EntrantCapital,
                Some(reference.to_string()),
                "test liquidity profile funding",
                T0,
            )
            .expect("fund test profile");
        }
    }
    id
}

pub(super) fn stackable_ask_sku(world: &World) -> String {
    tradable_skus(world)
        .into_iter()
        .find(|sku| {
            world.sku_is_stackable(sku)
                && world
                    .liquidity_book(sku)
                    .is_ok_and(|book| book.executable && !book.asks.is_empty())
        })
        .expect("stackable SKU with derived ask liquidity")
}

pub(super) fn market_order(side: &str, sku: &str, qty: i64, confirm: i64) -> OrderRequest {
    OrderRequest {
        kind: "market".to_string(),
        side: side.to_string(),
        sku: sku.to_string(),
        qty,
        max_price_per_unit_cents: (side == "buy").then_some(confirm),
        min_price_per_unit_cents: (side == "sell").then_some(confirm),
        ..OrderRequest::default()
    }
}
