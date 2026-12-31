//! Shared fixtures and helpers for heterogeneous agent model tests.

use domain::enums::{Difficulty, Wallet};
use engine::economy::{ExternalFundingKind, fund_external_contribution};
use engine::sim::bots::{
    AgentModelInputs, AgentModelState, AgentSignalKind, AgentSignalMemory,
    MAX_PERSISTED_SIGNAL_ENTRIES, MAX_SIGNAL_SKU_LEN,
};
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;

pub(super) fn cfg_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(0)
}

pub(super) fn enabled_world(seed: u64) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = [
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
    .map(|archetype| (archetype.to_string(), 2_u32))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 64;
    content.config.simulation.population.max_archived = 64;
    let config = content.config.clone();
    engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world")
}

pub(super) fn world_with_agent_models_enabled(enabled: bool) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.agent_models.enabled = enabled;
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world
        .create_profile("AgentModelTester", Difficulty::Standard, None, T0)
        .expect("profile");
    world.ensure_bots_initialized(T0);
    world
}

pub(super) fn legacy_world() -> World {
    world_with_agent_models_enabled(true)
}

pub(super) fn isolated_market_maker_world(
    enabled: bool,
    traits: [&str; 3],
) -> (World, String, String, String) {
    let mut world = world_with_agent_models_enabled(enabled);
    let mm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.id.clone())
        .expect("market maker");
    world.bots.bots.retain(|id, _| id == &mm_id);
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable
                && world.is_sku_tradable(sku)
                && !world.market.orders.values().any(|order| order.sku == **sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("sku without seeded orders");
    let actor_id;
    {
        let bot = world.bots.bots.get_mut(&mm_id).expect("market maker");
        actor_id = bot.actor_id.clone();
        bot.focus_skus = vec![sku.clone()];
        bot.strategy_traits = traits
            .iter()
            .map(|trait_id| (*trait_id).to_string())
            .collect();
        bot.weekly_budget_cents = 500_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    let now = world.world_time_ms;
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promo_overhangs.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.events.clear();
    world.world_events.active_booms.clear();
    world.world_events.boom_history.clear();
    // Saturate the clearance promo slots on an unrelated SKU so vault tick
    // cannot randomly cap this SKU's model bids during the comparison.
    world.rules.promos.max_concurrent = 1;
    world.rules.promos.max_clearance_concurrent = 1;
    if let Some(other) = world
        .catalog
        .skus
        .iter()
        .find(|(other, meta)| {
            other.as_str() != sku.as_str()
                && meta.stackable
                && world.is_sku_tradable(other.as_str())
        })
        .map(|(other, _)| other.clone())
    {
        let _ = world.create_vault_promo(
            &other,
            "clearance",
            1_000,
            10,
            now,
            now.saturating_add(86_400_000),
        );
    }
    fund_external_contribution(
        &mut world,
        &actor_id,
        Wallet::Market,
        100_000_000,
        ExternalFundingKind::EntrantCapital,
        Some("agent_model_test_funding".to_string()),
        "agent model test funding",
        now,
    )
    .expect("fund isolated market maker");
    let unit_price = world
        .catalog
        .sku(&sku)
        .map_or(100, |meta| meta.seed_price_cents.max(1));
    world
        .mint_stack(
            &actor_id,
            &sku,
            2,
            unit_price.saturating_mul(2),
            "agent_model_test_stock",
            None,
            None,
        )
        .expect("mint identical test stock");
    world.bots.initialized_tick = Some(u64::MAX);
    (world, mm_id, actor_id, sku)
}

pub(super) fn worst_case_model_state(observed_tick: u64) -> AgentModelState {
    AgentModelState {
        learned_bias_bps: i64::MAX,
        learned_value_weight_delta_bps: i64::MIN,
        learning_steps: u32::MAX,
        signal_memory: (0..MAX_PERSISTED_SIGNAL_ENTRIES)
            .map(|index| {
                let mut sku = "\u{0001}".repeat(MAX_SIGNAL_SKU_LEN - 1);
                sku.push(char::from(b'0' + u8::try_from(index).unwrap_or(0)));
                AgentSignalMemory {
                    sku,
                    delta_bps: i32::MAX,
                    observed_tick,
                    kind: AgentSignalKind::Private,
                }
            })
            .collect(),
        last_decision_tick: Some(u64::MAX),
    }
}

pub(super) fn base_inputs() -> AgentModelInputs {
    AgentModelInputs {
        fvm_cents: 10_000,
        fundamental_anchor_cents: 12_000,
        reference_cents: 11_000,
        mid_offset_bps: 0,
        momentum_bps: 0,
        volatility_bps: 400,
        spread_hint_bps: 100,
        supply_pressure_bps: 0,
        public_signal_bps: 0,
        private_noise_bps: 0,
        inventory_units: 2,
        target_units: 2,
        regime_risk_multiplier_bps: 10_000,
        fundamentals_enabled: true,
    }
}
