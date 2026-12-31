//! Shared constants, fixtures and helpers for account-liquidity invariant tests.

use domain::content::config::GameConfig;
use domain::enums::{ContactId, Difficulty, Wallet};
use engine::economy::{ExternalFundingKind, fund_external_contribution};
use engine::invariants::{InvariantScope, check_world};
use engine::vault::HOUSE_RETAIL_ACTOR;
use engine::world::{World, initialize_new_world};

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const DAY: i64 = 86_400_000;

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
        ("flipper", 4),
        ("sniper", 2),
        ("collector_fund", 2),
        ("whale", 1),
        ("casual_cohort", 3),
        ("unboxer_alchemist", 2),
        ("analyst", 1),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 128;
    content.config.simulation.population.max_archived = 128;
    configure(&mut content.config);
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

pub(super) fn small_population_config(config: &mut GameConfig) {
    config.simulation.population.include_founders = false;
    config.simulation.population.bands = [
        ("market_maker", 2_u32),
        ("flipper", 1),
        ("sniper", 1),
        ("collector_fund", 1),
        ("whale", 1),
        ("casual_cohort", 1),
        ("unboxer_alchemist", 1),
        ("analyst", 1),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    config.simulation.population.max_active = 32;
    config.simulation.population.max_archived = 32;
}

pub(super) fn unlock_contact(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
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
            "test_house_pressure",
            None,
            None,
        )
        .expect("mint house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
    let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
}

pub(super) fn assert_scope_ok(world: &World, label: &str) {
    assert_scope_ok_with(world, label, 24);
}

pub(super) fn assert_scope_ok_with(world: &World, label: &str, sample_limit: usize) {
    let scope = InvariantScope::sampled(world, sample_limit);
    let report = check_world(world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {:?}", check.id, check.failure))
            .collect();
        panic!("{label}: invariant failures: {failures:?}");
    }
}

pub(super) fn assert_scope_light(world: &World, label: &str) {
    let mut scope = InvariantScope::sampled(world, 8);
    scope.check_ledger_storage = false;
    let report = check_world(world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {:?}", check.id, check.failure))
            .collect();
        panic!("{label}: invariant failures: {failures:?}");
    }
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

pub(super) fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, world.world_time_ms)
        .expect("profile")
        .id;
    fund_external_contribution(
        world,
        &id,
        Wallet::Market,
        10_000_000_000,
        ExternalFundingKind::ExternalTopUp,
        Some(format!("test_market_funding:{name}")),
        "test market funding",
        world.world_time_ms,
    )
    .expect("fund market");
    fund_external_contribution(
        world,
        &id,
        Wallet::Vault,
        10_000_000_000,
        ExternalFundingKind::ExternalTopUp,
        Some(format!("test_vault_funding:{name}")),
        "test vault funding",
        world.world_time_ms,
    )
    .expect("fund vault");
    id
}
