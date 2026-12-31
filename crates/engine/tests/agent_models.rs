//! Task T43 heterogeneous agent models, attention, learning and read hooks.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;

use domain::content::config::SimulationAgentModelsConfig;
use domain::enums::{Difficulty, Venue, Wallet};
use engine::economy::{ExternalFundingKind, fund_external_contribution, money_supply};
use engine::market::{OrderSide, OrderStatus};
use engine::mib::MibSignal;
use engine::sim::bots::{
    AgentBehaviorProfile, AgentModelInputs, AgentModelState, AgentOrderSide, AgentSignalKind,
    AgentSignalMemory, MAX_AGENT_MODEL_STATE_BYTES, MAX_PERSISTED_LEARNING_STEPS,
    MAX_PERSISTED_SIGNAL_ENTRIES, MAX_SIGNAL_SKU_LEN, agent_model_private_noise_bps,
    compute_agent_order_intention, compute_agent_reservation_quote,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn cfg_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(0)
}

fn enabled_world(seed: u64) -> World {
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

fn world_with_agent_models_enabled(enabled: bool) -> World {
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

fn legacy_world() -> World {
    world_with_agent_models_enabled(true)
}

fn isolated_market_maker_world(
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

fn worst_case_model_state(observed_tick: u64) -> AgentModelState {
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

fn base_inputs() -> AgentModelInputs {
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

#[test]
fn behavior_profiles_derive_deterministically_from_traits_and_respect_caps() {
    let config = SimulationAgentModelsConfig {
        max_model_weight_bps: 8_000,
        max_belief_deviation_bps: 600,
        learning_rate_bps: 400,
        memory_horizon_ticks: 500,
        attention_budget_per_tick: 8,
        max_attention_candidates: 16,
        max_signal_memory_entries: 4,
        ..SimulationAgentModelsConfig::default()
    };

    let value = AgentBehaviorProfile::derive(
        "flipper",
        &["value_hunter".to_string(), "risk_averse".to_string()],
        "conservative",
        "firm_flipper_1",
        &config,
    );
    let value_again = AgentBehaviorProfile::derive(
        "flipper",
        &["value_hunter".to_string(), "risk_averse".to_string()],
        "conservative",
        "firm_flipper_1",
        &config,
    );
    let momentum = AgentBehaviorProfile::derive(
        "flipper",
        &["momentum_reader".to_string(), "risk_seeking".to_string()],
        "aggressive",
        "firm_flipper_1",
        &config,
    );
    assert_eq!(
        value, value_again,
        "profile derivation must be deterministic"
    );
    assert_ne!(value, momentum, "traits must change behavior profile");
    assert!(value.value_weight_bps > value.momentum_weight_bps);
    assert!(momentum.momentum_weight_bps > momentum.value_weight_bps);
    assert!(value.risk_aversion_bps > momentum.risk_aversion_bps);
    assert!(value.private_signal_bias.abs() <= 600);
    assert!(momentum.private_signal_bias.abs() <= 600);
    for profile in [&value, &momentum] {
        assert!(profile.value_weight_bps >= 0 && profile.value_weight_bps <= 8_000);
        assert!(profile.momentum_weight_bps >= 0 && profile.momentum_weight_bps <= 8_000);
        assert!(profile.risk_aversion_bps >= 0 && profile.risk_aversion_bps <= 10_000);
        assert!(profile.horizon_ticks > 0 && profile.horizon_ticks <= 500);
        assert!(profile.attention_limit >= 1 && profile.attention_limit <= 8);
        assert!(profile.learning_rate_bps >= 0 && profile.learning_rate_bps <= 400);
        assert!(profile.contrarian_bps >= 0 && profile.contrarian_bps <= 10_000);
    }

    // Contrarian value traits invert momentum exposure.
    let contrarian = AgentBehaviorProfile::derive(
        "flipper",
        &["contrarian".to_string(), "value_hunter".to_string()],
        "balanced",
        "firm_flipper_2",
        &config,
    );
    assert!(contrarian.contrarian_bps > momentum.contrarian_bps);
}

#[test]
fn value_and_momentum_models_react_differently_to_the_same_shock() {
    let config = SimulationAgentModelsConfig::default();
    let value_profile = AgentBehaviorProfile::derive(
        "flipper",
        &["value_hunter".to_string()],
        "balanced",
        "firm_flipper_value",
        &config,
    );
    let momentum_profile = AgentBehaviorProfile::derive(
        "flipper",
        &["momentum_reader".to_string()],
        "balanced",
        "firm_flipper_momentum",
        &config,
    );
    let state = AgentModelState::default();
    let base = base_inputs();
    let value_before = compute_agent_reservation_quote(&value_profile, &state, &base, &config);
    let momentum_before =
        compute_agent_reservation_quote(&momentum_profile, &state, &base, &config);

    let mut shocked = base.clone();
    shocked.momentum_bps = 2_000;
    shocked.mid_offset_bps = 2_000;
    let value_after = compute_agent_reservation_quote(&value_profile, &state, &shocked, &config);
    let momentum_after =
        compute_agent_reservation_quote(&momentum_profile, &state, &shocked, &config);

    let value_delta = (value_after.fair_cents - value_before.fair_cents).abs();
    let momentum_delta = (momentum_after.fair_cents - momentum_before.fair_cents).abs();
    assert!(
        momentum_delta > value_delta,
        "momentum agent must react more to momentum shock: value {value_delta}, momentum {momentum_delta}"
    );
    assert_ne!(
        value_after.fair_cents, momentum_after.fair_cents,
        "value and momentum agents must value the same state differently"
    );
    assert!(
        value_after.fair_cents > momentum_before.fair_cents,
        "value agent anchors closer to the fundamental anchor"
    );
    assert!(value_after.bid_cents > 0 && value_after.ask_cents > value_after.bid_cents);
    assert!(momentum_after.bid_cents > 0 && momentum_after.ask_cents > momentum_after.bid_cents);
}

#[test]
fn inventory_skew_risk_and_horizon_caps_are_respected() {
    let config = SimulationAgentModelsConfig::default();
    let mut profile = AgentBehaviorProfile::derive(
        "market_maker",
        &["inventory_skew_aware".to_string()],
        "balanced",
        "firm_mm_risk",
        &config,
    );
    let state = AgentModelState::default();
    let mut inputs = base_inputs();
    inputs.inventory_units = 10;
    inputs.target_units = 2;
    let overweight = compute_agent_reservation_quote(&profile, &state, &inputs, &config);
    assert!(overweight.skew_bps < 0);
    assert!(overweight.skew_bps.abs() <= 2_500);
    assert!(overweight.bid_cents < overweight.ask_cents);

    inputs.inventory_units = 0;
    let underweight = compute_agent_reservation_quote(&profile, &state, &inputs, &config);
    assert!(underweight.skew_bps > 0);
    assert!(underweight.bid_cents > overweight.fair_cents.min(overweight.bid_cents));
    assert!(underweight.ask_cents > overweight.ask_cents);

    inputs.inventory_units = 2;
    let neutral = compute_agent_reservation_quote(&profile, &state, &inputs, &config);
    let mut high_risk_aversion = profile.clone();
    high_risk_aversion.risk_aversion_bps = 8_000;
    profile.risk_aversion_bps = 1_000;
    let cautious = compute_agent_reservation_quote(&high_risk_aversion, &state, &inputs, &config);
    let aggressive = compute_agent_reservation_quote(&profile, &state, &inputs, &config);
    assert!(cautious.risk_cap_bps < aggressive.risk_cap_bps);
    assert!(cautious.spread_bps >= aggressive.spread_bps);
    let cautious_order = compute_agent_order_intention(
        &high_risk_aversion,
        &state,
        &inputs,
        &config,
        AgentOrderSide::Buy,
        8,
    )
    .expect("cautious intention");
    let aggressive_order =
        compute_agent_order_intention(&profile, &state, &inputs, &config, AgentOrderSide::Buy, 8)
            .expect("aggressive intention");
    assert!(cautious_order.qty >= 1 && cautious_order.qty <= 8);
    assert!(aggressive_order.qty >= cautious_order.qty);
    assert!(aggressive_order.qty <= 8);
    assert_eq!(
        cautious_order.reservation.horizon_ticks,
        profile.horizon_ticks
    );
    assert_eq!(neutral.horizon_ticks, profile.horizon_ticks);
    assert!(neutral.horizon_ticks <= config.memory_horizon_ticks);
}

#[test]
fn heterogeneous_news_reaction_private_noise_and_attention_are_bounded() {
    let config = SimulationAgentModelsConfig::default();
    let state = AgentModelState::default();
    let mut value_profile = AgentBehaviorProfile::derive(
        "flipper",
        &["value_hunter".to_string(), "news_sensitive".to_string()],
        "balanced",
        "firm_news_value",
        &config,
    );
    let mut momentum_profile = AgentBehaviorProfile::derive(
        "flipper",
        &["momentum_reader".to_string(), "fast_reaction".to_string()],
        "balanced",
        "firm_news_momentum",
        &config,
    );
    // Isolate attention response while preserving different weights/bias.
    value_profile.attention_limit = 16;
    momentum_profile.attention_limit = 4;
    let base = base_inputs();
    let mut with_news = base.clone();
    with_news.public_signal_bps = 1_600;
    let value_quiet = compute_agent_reservation_quote(&value_profile, &state, &base, &config);
    let value_news = compute_agent_reservation_quote(&value_profile, &state, &with_news, &config);
    let momentum_quiet = compute_agent_reservation_quote(&momentum_profile, &state, &base, &config);
    let momentum_news =
        compute_agent_reservation_quote(&momentum_profile, &state, &with_news, &config);
    let value_move = (value_news.fair_cents - value_quiet.fair_cents).abs();
    let momentum_move = (momentum_news.fair_cents - momentum_quiet.fair_cents).abs();
    assert!(value_move > 0 && momentum_move > 0);
    assert_ne!(
        value_move, momentum_move,
        "attention caps must scale public signal response"
    );
    assert!(value_news.signal_bps.abs() <= cfg_i64(config.max_belief_deviation_bps));
    assert!(momentum_news.signal_bps.abs() <= cfg_i64(config.max_belief_deviation_bps));

    let noise_a1 = agent_model_private_noise_bps(730, "firm_a", "sku_1", 12, &config);
    let noise_a2 = agent_model_private_noise_bps(730, "firm_a", "sku_1", 12, &config);
    let noise_b = agent_model_private_noise_bps(730, "firm_b", "sku_1", 12, &config);
    assert_eq!(noise_a1, noise_a2, "private noise must be deterministic");
    assert!(noise_a1.abs() <= cfg_i64(config.max_belief_deviation_bps));
    assert!(noise_b.abs() <= cfg_i64(config.max_belief_deviation_bps));
    assert!(
        noise_a1 != noise_b
            || agent_model_private_noise_bps(730, "firm_c", "sku_1", 13, &config)
                != agent_model_private_noise_bps(730, "firm_d", "sku_1", 13, &config),
        "private noise must vary by agent/stream"
    );
}

#[test]
fn world_agents_respond_heterogeneously_to_news_and_queue_state_is_bounded() {
    let mut world = legacy_world();
    let ids: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "flipper")
        .map(|bot| bot.id.clone())
        .take(2)
        .collect();
    assert!(ids.len() >= 2, "need two flipper firms");
    let value_id = ids[0].clone();
    let momentum_id = ids[1].clone();
    if let Some(bot) = world.bots.bots.get_mut(&value_id) {
        bot.strategy_traits = vec!["value_hunter".to_string(), "news_sensitive".to_string()];
    }
    if let Some(bot) = world.bots.bots.get_mut(&momentum_id) {
        bot.strategy_traits = vec!["momentum_reader".to_string(), "risk_seeking".to_string()];
    }
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("stackable sku");

    let value_before = world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote");
    let momentum_before = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote");
    assert_eq!(
        value_before,
        world
            .agent_reservation_price(&value_id, &sku)
            .expect("repeat"),
        "world reservation read must be deterministic"
    );
    world
        .rules
        .simulation
        .agent_models
        .max_signal_memory_entries = 3;
    let config = world.rules.simulation.agent_models.clone();
    let current_tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);

    // Public news signal becomes visible homogeneously; traits/attention make reactions differ.
    world.mib.collected.push(MibSignal::AttentionSignal {
        sku: Some(sku.clone()),
        score_bps: 4_000,
        reason: "test_news_shock".to_string(),
        related_id: None,
    });
    let value_after = world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote after news");
    let momentum_after = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote after news");
    let value_move = (value_after.fair_cents - value_before.fair_cents).abs();
    let momentum_move = (momentum_after.fair_cents - momentum_before.fair_cents).abs();
    assert!(value_move > 0 && momentum_move > 0);
    assert_ne!(value_move, momentum_move);
    assert!(
        (value_after.signal_bps).abs() <= cfg_i64(config.max_belief_deviation_bps)
            && (momentum_after.signal_bps).abs() <= cfg_i64(config.max_belief_deviation_bps)
    );

    // Future signals cannot be injected; current signals enter the bounded persisted queue.
    assert!(
        !world.record_agent_signal(
            &value_id,
            &sku,
            900,
            AgentSignalKind::News,
            current_tick + 5
        ),
        "future signal ticks must be rejected"
    );
    assert_eq!(
        world
            .agent_model_state(&value_id)
            .expect("state")
            .signal_memory
            .len(),
        0
    );
    let before_future_noise = world
        .agent_reservation_price(&value_id, &sku)
        .expect("quote before future signal");
    for index in 0..32 {
        assert!(world.record_agent_signal(
            &value_id,
            &sku,
            200 + i64::from(index) * 10,
            AgentSignalKind::News,
            current_tick
        ));
    }
    let state = world.agent_model_state(&value_id).expect("state");
    let cap = usize::from(config.max_signal_memory_entries).clamp(1, MAX_PERSISTED_SIGNAL_ENTRIES);
    assert!(
        state.signal_memory.len() <= cap,
        "signal queue cap exceeded: {} > {cap}",
        state.signal_memory.len()
    );
    assert!(
        state
            .signal_memory
            .iter()
            .all(|entry| { entry.delta_bps.abs() <= 2_000 && entry.observed_tick <= current_tick })
    );
    let bytes = world.agent_model_state_bytes(&value_id).expect("bytes");
    assert!(
        bytes <= MAX_AGENT_MODEL_STATE_BYTES,
        "state bytes {bytes} exceed budget {MAX_AGENT_MODEL_STATE_BYTES}"
    );
    assert!(state.learned_bias_bps.abs() <= cfg_i64(config.max_belief_deviation_bps));
    let after_record = world
        .agent_reservation_price(&value_id, &sku)
        .expect("quote after queued signal");
    assert_ne!(before_future_noise.fair_cents, after_record.fair_cents);

    // Uncollected pending MIB signals (future/uncollected news) must not influence models.
    let before_pending = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("quote before pending");
    world.emit_mib(MibSignal::AttentionSignal {
        sku: Some(sku.clone()),
        score_bps: 5_000,
        reason: "uncollected_future_news".to_string(),
        related_id: None,
    });
    let after_pending = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("quote after pending");
    assert_eq!(
        before_pending, after_pending,
        "uncollected pending signals must not be visible to agent models"
    );
}

#[test]
fn learning_changes_future_behavior_deterministically_within_bounds() {
    let mut first = legacy_world();
    let mut second = first.clone();
    let firm_id = first
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "flipper")
        .map(|bot| bot.id.clone())
        .expect("flipper");
    let sku = first
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && first.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let tick = u64::try_from(first.world_time_ms / first.rules.tick_ms.max(1)).unwrap_or(0);
    let before_quote = first
        .agent_reservation_price(&firm_id, &sku)
        .expect("before quote");
    let before_state = first.agent_model_state(&firm_id).expect("state").clone();
    assert_eq!(before_state.learning_steps, 0);

    assert!(first.record_agent_realized_outcome(&firm_id, &sku, 1_500, tick));
    assert!(second.record_agent_realized_outcome(&firm_id, &sku, 1_500, tick));
    assert!(!first.record_agent_realized_outcome(&firm_id, &sku, 1_500, tick + 10));

    let first_state = first.agent_model_state(&firm_id).expect("state").clone();
    let second_state = second.agent_model_state(&firm_id).expect("state").clone();
    assert_eq!(first_state, second_state, "learning must be deterministic");
    assert_eq!(first_state.learning_steps, 1);
    assert!(first_state.learned_bias_bps > 0);
    assert!(
        first_state.learned_bias_bps.abs()
            <= cfg_i64(first.rules.simulation.agent_models.max_belief_deviation_bps)
    );
    let after_quote = first
        .agent_reservation_price(&firm_id, &sku)
        .expect("after quote");
    assert_ne!(
        before_quote.fair_cents, after_quote.fair_cents,
        "learned belief must change future reservation prices"
    );
    assert!(after_quote.fair_cents >= before_quote.fair_cents);

    // Repeated outcomes must stay bounded by the configured belief cap.
    let max_dev = cfg_i64(first.rules.simulation.agent_models.max_belief_deviation_bps);
    for _ in 0..400 {
        let _ = first.record_agent_realized_outcome(&firm_id, &sku, 2_000, tick);
    }
    let saturated = first.agent_model_state(&firm_id).expect("state");
    assert!(saturated.learned_bias_bps.abs() <= max_dev);
    assert_eq!(saturated.learned_bias_bps, max_dev);
    let quote = first
        .agent_reservation_price(&firm_id, &sku)
        .expect("saturated quote");
    assert!(quote.signal_bps.abs() <= max_dev);
    assert!(quote.signal_bps > 0);

    // Negative outcomes learn in the opposite direction and remain bounded.
    let mut loser = legacy_world();
    let loser_id = loser
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "flipper")
        .map(|bot| bot.id.clone())
        .expect("flipper");
    let loser_tick = u64::try_from(loser.world_time_ms / loser.rules.tick_ms.max(1)).unwrap_or(0);
    for _ in 0..400 {
        let _ = loser.record_agent_realized_outcome(&loser_id, &sku, -2_000, loser_tick);
    }
    let loser_state = loser.agent_model_state(&loser_id).expect("state");
    let loser_max = cfg_i64(loser.rules.simulation.agent_models.max_belief_deviation_bps);
    assert!(loser_state.learned_bias_bps.abs() <= loser_max);
    assert_eq!(loser_state.learned_bias_bps, -loser_max);
    assert!(loser_state.learning_steps >= 400);

    // Empty SKU is the explicit aggregate-only outcome path: it updates
    // learned beliefs but never writes per-SKU signal memory.
    let mut aggregate = legacy_world();
    let aggregate_id = aggregate
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let aggregate_tick =
        u64::try_from(aggregate.world_time_ms / aggregate.rules.tick_ms.max(1)).unwrap_or(0);
    assert!(aggregate.record_agent_realized_outcome(&aggregate_id, "", 1_000, aggregate_tick));
    let aggregate_state = aggregate
        .agent_model_state(&aggregate_id)
        .expect("aggregate state");
    assert_eq!(aggregate_state.learning_steps, 1);
    assert!(aggregate_state.learned_bias_bps > 0);
    assert!(aggregate_state.signal_memory.is_empty());
}

#[test]
fn same_archetype_market_makers_place_different_orders_under_identical_state() {
    let make_world = |traits: [&str; 3]| isolated_market_maker_world(true, traits);
    let (mut value_world, value_id, value_actor, sku) =
        make_world(["value_hunter", "patient_entry", "risk_averse"]);
    let (mut momentum_world, momentum_id, momentum_actor, _) =
        make_world(["momentum_reader", "fast_reaction", "risk_seeking"]);
    let value_profile = value_world
        .agent_behavior_profile(&value_id)
        .expect("value profile");
    let momentum_profile = momentum_world
        .agent_behavior_profile(&momentum_id)
        .expect("momentum profile");
    assert_ne!(value_profile, momentum_profile);
    let value_quote = value_world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote");
    let momentum_quote = momentum_world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote");
    assert_ne!(
        value_quote, momentum_quote,
        "different traits must produce different model reservation quotes"
    );
    let open_orders = |world: &World, actor_id: &str| {
        let mut orders: Vec<(String, i64, u64)> = world
            .market
            .orders
            .values()
            .filter(|order| {
                order.owner_id == actor_id
                    && order.sku == sku
                    && order.status.is_open()
                    && order.status != OrderStatus::Cancelled
            })
            .map(|order| {
                (
                    format!("{:?}", order.side),
                    order.price_cents.unwrap_or(0),
                    order.qty,
                )
            })
            .collect();
        orders.sort();
        orders
    };
    // Seed liquidity directly at the identical initial state so the order
    // comparison observes model-driven quotes without a later fractional-cent
    // reference tick sweeping a since-stale quote off the book.
    value_world.bots_seed_initial_liquidity(value_world.world_time_ms);
    momentum_world.bots_seed_initial_liquidity(momentum_world.world_time_ms);
    let value_orders = open_orders(&value_world, &value_actor);
    let momentum_orders = open_orders(&momentum_world, &momentum_actor);
    value_world.advance_ticks(8);
    momentum_world.advance_ticks(8);
    let value_after = value_world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote after");
    let momentum_after = momentum_world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote after");
    assert_ne!(
        value_after, momentum_after,
        "traits must keep producing different quotes after ticks"
    );
    assert_ne!(
        value_after.bid_cents, momentum_after.bid_cents,
        "quotes: value {value_after:?} momentum {momentum_after:?}"
    );
    assert!(
        !value_orders.is_empty(),
        "value market maker must quote {sku} under {value_id}"
    );
    assert!(
        !momentum_orders.is_empty(),
        "momentum market maker must quote {sku} under {momentum_id}"
    );
    assert_ne!(
        value_orders, momentum_orders,
        "same archetype/state with different traits must place different quotes/orders"
    );
    assert!(
        value_orders
            .iter()
            .any(|(side, _, _)| side == &format!("{:?}", OrderSide::Buy))
    );
    assert!(
        momentum_world
            .agent_reservation_price(&momentum_id, &sku)
            .is_some()
    );
    let _ = value_world.agent_order_intention(&value_id, &sku, AgentOrderSide::Buy, 4);
}

#[test]
fn multi_byte_skus_and_worst_case_state_stay_within_budget() {
    let mut world = legacy_world();
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let boundary_sku = format!("{}😀", "a".repeat(MAX_SIGNAL_SKU_LEN - 1));
    let cjk_sku = "皮肤".repeat(40);
    let emoji_sku = "😀".repeat(40);
    let mixed_sku = format!("{}é{}", "皮".repeat(30), "😀".repeat(10));
    for (sku, kind) in [
        (boundary_sku.as_str(), AgentSignalKind::News),
        (cjk_sku.as_str(), AgentSignalKind::Analyst),
        (emoji_sku.as_str(), AgentSignalKind::Private),
        (mixed_sku.as_str(), AgentSignalKind::Flow),
    ] {
        assert!(world.record_agent_signal(&firm_id, sku, 500, kind, tick));
    }
    let state = world.agent_model_state(&firm_id).expect("state");
    assert!(
        state
            .signal_memory
            .iter()
            .any(|entry| { entry.sku == "a".repeat(MAX_SIGNAL_SKU_LEN - 1) })
    );
    for entry in &state.signal_memory {
        assert!(entry.sku.len() <= MAX_SIGNAL_SKU_LEN);
        assert!(entry.sku.is_char_boundary(entry.sku.len()));
        assert!(std::str::from_utf8(entry.sku.as_bytes()).is_ok());
    }
    assert!(world.agent_model_state_bytes(&firm_id).expect("bytes") <= MAX_AGENT_MODEL_STATE_BYTES);

    let config = world.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    let huge_tick = u64::MAX / 2;
    let mut worst = worst_case_model_state(huge_tick);
    worst.enforce_caps(&config, huge_tick);
    assert!(worst.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(worst.signal_memory.len() < MAX_PERSISTED_SIGNAL_ENTRIES);
    assert!(worst.learning_steps <= MAX_PERSISTED_LEARNING_STEPS);
    assert_eq!(worst.last_decision_tick, Some(huge_tick));
    assert!(worst.learned_bias_bps.abs() <= max_dev);
    assert!(worst.learned_value_weight_delta_bps.abs() <= 1_000);
    let mut idempotent = worst.clone();
    idempotent.enforce_caps(&config, huge_tick);
    assert_eq!(idempotent, worst, "hydration clamping must be idempotent");

    let mut value = world.to_snapshot_value().expect("snapshot");
    let current_tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let raw_state = serde_json::to_value(worst_case_model_state(current_tick)).expect("state json");
    if let Some(bot) = value
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|bots| bots.get_mut(&firm_id))
        .and_then(serde_json::Value::as_object_mut)
    {
        bot.insert("model_state".to_string(), raw_state);
    }
    let hydrated = World::from_snapshot_value(value.clone()).expect("hydrate worst case");
    let hydrated_again = World::from_snapshot_value(value).expect("hydrate worst case again");
    let hydrated_state = hydrated
        .agent_model_state(&firm_id)
        .expect("hydrated state");
    assert_eq!(
        hydrated_state,
        hydrated_again.agent_model_state(&firm_id).expect("state")
    );
    assert!(hydrated_state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(hydrated_state.signal_memory.len() < MAX_PERSISTED_SIGNAL_ENTRIES);
    assert!(hydrated_state.learning_steps <= MAX_PERSISTED_LEARNING_STEPS);
    assert_eq!(hydrated_state.last_decision_tick, Some(current_tick));
    assert!(hydrated_state.learned_bias_bps.abs() <= max_dev);
    assert_eq!(
        hydrated.agent_model_state_bytes(&firm_id),
        Some(hydrated_state.serialized_bytes())
    );
}

#[test]
fn snapshot_hydration_truncates_overlong_multi_byte_skus_safely() {
    let world = legacy_world();
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let current_tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let overlong_skus = [
        format!("a{}😀", "a".repeat(MAX_SIGNAL_SKU_LEN - 2)),
        format!("b{}😀", "皮".repeat(40)),
        format!("c{}", "😀".repeat(40)),
        format!("d{}é{}", "皮".repeat(30), "😀".repeat(10)),
        format!("e{}{}", "a".repeat(55), "😀".repeat(10)),
        format!("f{}", "é".repeat(50)),
    ];
    let raw_state = AgentModelState {
        learned_bias_bps: 999_999,
        learned_value_weight_delta_bps: -999_999,
        learning_steps: u32::MAX,
        signal_memory: overlong_skus
            .iter()
            .enumerate()
            .map(|(index, sku)| AgentSignalMemory {
                sku: sku.clone(),
                delta_bps: 99_999,
                observed_tick: current_tick,
                kind: if index % 2 == 0 {
                    AgentSignalKind::News
                } else {
                    AgentSignalKind::Private
                },
            })
            .collect(),
        last_decision_tick: Some(u64::MAX),
    };
    assert!(
        overlong_skus
            .iter()
            .all(|sku| sku.len() > MAX_SIGNAL_SKU_LEN && !sku.is_ascii())
    );
    let mut value = world.to_snapshot_value().expect("snapshot");
    if let Some(bot) = value
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|bots| bots.get_mut(&firm_id))
        .and_then(serde_json::Value::as_object_mut)
    {
        bot.insert(
            "model_state".to_string(),
            serde_json::to_value(raw_state).expect("state json"),
        );
    }
    let hydrated = World::from_snapshot_value(value.clone()).expect("hydrate multi-byte state");
    let hydrated_again = World::from_snapshot_value(value).expect("hydrate multi-byte again");
    let state = hydrated.agent_model_state(&firm_id).expect("state");
    assert_eq!(
        state,
        hydrated_again.agent_model_state(&firm_id).expect("state"),
        "multi-byte hydration must be deterministic"
    );
    assert_eq!(state.signal_memory.len(), overlong_skus.len());
    assert_eq!(
        state.signal_memory[0].sku,
        "a".repeat(MAX_SIGNAL_SKU_LEN - 1)
    );
    for entry in &state.signal_memory {
        assert!(entry.sku.len() <= MAX_SIGNAL_SKU_LEN);
        assert!(entry.sku.is_char_boundary(entry.sku.len()));
        assert!(std::str::from_utf8(entry.sku.as_bytes()).is_ok());
        assert!(entry.delta_bps.abs() <= 2_000);
    }
    assert!(state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(state.learning_steps <= MAX_PERSISTED_LEARNING_STEPS);
    assert_eq!(state.last_decision_tick, Some(current_tick));
    let config = hydrated.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    assert!(state.learned_bias_bps.abs() <= max_dev);
    assert!(state.learned_value_weight_delta_bps.abs() <= 1_000);
    assert_eq!(
        hydrated.agent_model_state_bytes(&firm_id),
        Some(state.serialized_bytes())
    );
}

#[test]
fn write_path_byte_budget_prunes_deterministically() {
    let run_sequence = || {
        let mut world = legacy_world();
        let firm_id = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active())
            .map(|bot| bot.id.clone())
            .expect("bot");
        let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
        let skus: Vec<String> = (0..MAX_PERSISTED_SIGNAL_ENTRIES)
            .map(|index| {
                let mut sku = "\"".repeat(MAX_SIGNAL_SKU_LEN - 1);
                sku.push(char::from(b'0' + u8::try_from(index).unwrap_or(0)));
                sku
            })
            .collect();
        assert!(skus.iter().all(|sku| sku.len() == MAX_SIGNAL_SKU_LEN));
        for (index, sku) in skus.iter().enumerate() {
            assert!(world.record_agent_signal(
                &firm_id,
                sku,
                500 + i64::try_from(index).unwrap_or(0),
                AgentSignalKind::News,
                tick
            ));
            let bytes = world.agent_model_state_bytes(&firm_id).expect("bytes");
            assert!(
                bytes <= MAX_AGENT_MODEL_STATE_BYTES,
                "write {index} bytes {bytes} exceed budget"
            );
        }
        let state = world.agent_model_state(&firm_id).expect("state").clone();
        let config = world.rules.simulation.agent_models.clone();
        let mut idempotent = state.clone();
        idempotent.enforce_caps(&config, tick);
        assert_eq!(
            idempotent, state,
            "write-path budget enforcement is idempotent"
        );
        (state, world)
    };
    let (first_state, first_world) = run_sequence();
    let (second_state, second_world) = run_sequence();
    assert_eq!(
        first_state, second_state,
        "write-path pruning must be deterministic"
    );
    assert_eq!(
        first_world.to_snapshot_value().expect("snapshot"),
        second_world.to_snapshot_value().expect("snapshot")
    );
    assert!(first_state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(
        first_state.signal_memory.len() < MAX_PERSISTED_SIGNAL_ENTRIES,
        "worst-case writes must trigger oldest-entry pruning"
    );
    assert!(first_state.signal_memory.iter().all(|entry| {
        entry.sku.len() <= MAX_SIGNAL_SKU_LEN
            && entry.sku.is_char_boundary(entry.sku.len())
            && entry.delta_bps.abs() <= 2_000
    }));
    let newest_sku = format!("{}5", "\"".repeat(MAX_SIGNAL_SKU_LEN - 1));
    assert!(
        first_state
            .signal_memory
            .iter()
            .any(|entry| entry.sku == newest_sku),
        "newest worst-case write must be retained"
    );
    let oldest_sku = format!("{}0", "\"".repeat(MAX_SIGNAL_SKU_LEN - 1));
    assert!(
        !first_state
            .signal_memory
            .iter()
            .any(|entry| entry.sku == oldest_sku),
        "oldest worst-case entries must be pruned first"
    );
}

#[test]
fn disabled_agent_models_keep_legacy_behavior_and_empty_state() {
    let (mut value_world, value_id, value_actor, sku) =
        isolated_market_maker_world(false, ["value_hunter", "patient_entry", "risk_averse"]);
    let (mut momentum_world, momentum_id, momentum_actor, _) =
        isolated_market_maker_world(false, ["momentum_reader", "fast_reaction", "risk_seeking"]);
    assert!(
        value_world
            .agent_reservation_price(&value_id, &sku)
            .is_none(),
        "disabled model read hooks must not expose model quotes"
    );
    assert!(
        value_world.agent_forecast_inputs(&value_id, &sku).is_none(),
        "disabled model forecast hook must be absent"
    );
    value_world.advance_ticks(8);
    momentum_world.advance_ticks(8);
    let open_orders = |world: &World, actor_id: &str| {
        let mut orders: Vec<(String, i64, u64)> = world
            .market
            .orders
            .values()
            .filter(|order| {
                order.owner_id == actor_id
                    && order.sku == sku
                    && order.status.is_open()
                    && order.status != OrderStatus::Cancelled
            })
            .map(|order| {
                (
                    format!("{:?}", order.side),
                    order.price_cents.unwrap_or(0),
                    order.qty,
                )
            })
            .collect();
        orders.sort();
        orders
    };
    // Seed liquidity directly at the post-advance state so a fractional-cent
    // reference tick does not stale-cancel the just-placed quote before this
    // legacy-behavior comparison.
    value_world.bots_seed_initial_liquidity(value_world.world_time_ms);
    momentum_world.bots_seed_initial_liquidity(momentum_world.world_time_ms);
    let value_orders = open_orders(&value_world, &value_actor);
    let momentum_orders = open_orders(&momentum_world, &momentum_actor);
    assert!(!value_orders.is_empty(), "disabled MM must still quote");
    assert_eq!(
        value_orders, momentum_orders,
        "disabled mode must ignore trait profiles/attention"
    );
    for bot in value_world.bots.bots.values() {
        assert!(
            bot.model_state.is_empty(),
            "disabled mode must not persist model state for {}",
            bot.id
        );
    }
    let tick =
        u64::try_from(value_world.world_time_ms / value_world.rules.tick_ms.max(1)).unwrap_or(0);
    assert!(!value_world.record_agent_signal(&value_id, &sku, 250, AgentSignalKind::News, tick));
    assert!(!value_world.record_agent_realized_outcome(&value_id, &sku, 500, tick));
    assert!(
        value_world
            .agent_model_state(&value_id)
            .expect("state")
            .is_empty()
    );
    let mut disabled_snapshot = value_world.to_snapshot_value().expect("snapshot");
    if let Some(bot) = disabled_snapshot
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|bots| bots.get_mut(&value_id))
        .and_then(serde_json::Value::as_object_mut)
    {
        bot.insert(
            "model_state".to_string(),
            serde_json::to_value(worst_case_model_state(tick)).expect("state"),
        );
    }
    let hydrated =
        World::from_snapshot_value(disabled_snapshot).expect("disabled snapshot hydrates");
    assert!(
        hydrated
            .agent_model_state(&value_id)
            .expect("state")
            .is_empty(),
        "disabled hydration must drop persisted model state"
    );
    let (mut enabled_world, enabled_id, _, enabled_sku) =
        isolated_market_maker_world(true, ["value_hunter", "patient_entry", "risk_averse"]);
    assert!(
        enabled_world
            .agent_reservation_price(&enabled_id, &enabled_sku)
            .is_some()
    );
    enabled_world.advance_ticks(8);
    assert!(
        enabled_world
            .bots
            .bots
            .values()
            .any(|bot| !bot.model_state.is_empty())
    );
    let _ = momentum_id;
}

#[test]
fn zero_belief_deviation_caps_profiles_and_state() {
    let config = SimulationAgentModelsConfig {
        max_belief_deviation_bps: 0,
        ..SimulationAgentModelsConfig::default()
    };
    let profile = AgentBehaviorProfile::derive(
        "flipper",
        &["news_sensitive".to_string(), "risk_seeking".to_string()],
        "aggressive",
        "firm_zero_bias",
        &config,
    );
    assert_eq!(profile.private_signal_bias, 0);
    let mut state = AgentModelState {
        learned_bias_bps: 12_345,
        ..AgentModelState::default()
    };
    state.enforce_caps(&config, 10);
    assert_eq!(state.learned_bias_bps, 0);
    state.learned_bias_bps = 999;
    let mut inputs = base_inputs();
    inputs.public_signal_bps = 1_600;
    inputs.private_noise_bps = 400;
    let quote = compute_agent_reservation_quote(&profile, &state, &inputs, &config);
    assert_eq!(quote.signal_bps, 0);
    assert!(quote.bid_cents > 0 && quote.ask_cents > quote.bid_cents);
}

#[test]
fn live_tick_pruning_expires_signals_and_preserves_snapshot_roundtrip() {
    let mut world = world_with_agent_models_enabled(true);
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let sku = "expired_signal_regression_sku";
    assert!(world.record_agent_signal(&firm_id, sku, 900, AgentSignalKind::Private, tick));
    assert!(
        world
            .agent_model_state(&firm_id)
            .expect("state")
            .signal_memory
            .iter()
            .any(|entry| entry.sku == sku),
        "recorded signal must be visible before it expires"
    );
    let config = world.rules.simulation.agent_models.clone();
    let decay_ticks = u64::from(config.signal_decay_ticks)
        .min(u64::from(config.memory_horizon_ticks))
        .max(1);
    world.advance_ticks(decay_ticks + 2);
    let state = world.agent_model_state(&firm_id).expect("state");
    assert!(
        state.signal_memory.iter().all(|entry| entry.sku != sku),
        "live ticks must prune signals past the decay horizon"
    );
    assert!(
        state.signal_memory.iter().all(|entry| {
            entry.observed_tick <= tick + decay_ticks + 2
                && tick + decay_ticks + 2 - entry.observed_tick <= decay_ticks
        }),
        "live signal memory must stay inside the decay window"
    );
    let value = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    let reencoded = decoded.to_snapshot_value().expect("reencode snapshot");
    assert_eq!(
        value, reencoded,
        "live pruning keeps snapshot decode/reencode canonical"
    );
    assert_eq!(
        world.agent_model_state(&firm_id),
        decoded.agent_model_state(&firm_id),
        "model state must survive snapshot roundtrip after live pruning"
    );
}

#[test]
fn live_tick_pruning_clears_archived_bot_signals_and_skips_when_disabled() {
    // Archived/former rows persisted in the bot registry must still have
    // stale signal memory pruned on live ticks (matching hydration).
    let mut archived_world = world_with_agent_models_enabled(true);
    let archived_id = archived_world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(archived_world.world_time_ms / archived_world.rules.tick_ms.max(1))
        .unwrap_or(0);
    let sku = "archived_stale_signal_sku";
    {
        let bot = archived_world
            .bots
            .bots
            .get_mut(&archived_id)
            .expect("archived bot row");
        bot.status = "former".to_string();
        bot.model_state = AgentModelState {
            signal_memory: vec![AgentSignalMemory {
                sku: sku.to_string(),
                delta_bps: 500,
                observed_tick: tick,
                kind: AgentSignalKind::Private,
            }],
            ..AgentModelState::default()
        };
    }
    assert!(
        !archived_world.bots.bots[&archived_id].is_active(),
        "fixture row must be archived/inactive"
    );
    let config = archived_world.rules.simulation.agent_models.clone();
    let decay_ticks = u64::from(config.signal_decay_ticks)
        .min(u64::from(config.memory_horizon_ticks))
        .max(1);
    archived_world.advance_ticks(decay_ticks + 2);
    let archived_state = archived_world
        .agent_model_state(&archived_id)
        .expect("archived state");
    assert!(
        archived_state.signal_memory.is_empty(),
        "archived bot stale signals must be pruned on live ticks"
    );

    // Disabled config makes the live pruning pass a strict no-op: an already
    // recorded state is left untouched even past the decay horizon.
    let mut disabled_world = world_with_agent_models_enabled(true);
    let firm_id = disabled_world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(disabled_world.world_time_ms / disabled_world.rules.tick_ms.max(1))
        .unwrap_or(0);
    assert!(disabled_world.record_agent_signal(
        &firm_id,
        "disabled_tick_signal_sku",
        500,
        AgentSignalKind::News,
        tick
    ));
    let state_before = disabled_world
        .agent_model_state(&firm_id)
        .expect("state before disabled ticks")
        .clone();
    disabled_world
        .rules
        .make_mut()
        .simulation
        .agent_models
        .enabled = false;
    let config = disabled_world.rules.simulation.agent_models.clone();
    let decay_ticks = u64::from(config.signal_decay_ticks)
        .min(u64::from(config.memory_horizon_ticks))
        .max(1);
    disabled_world.advance_ticks(decay_ticks + 2);
    assert_eq!(
        disabled_world.agent_model_state(&firm_id),
        Some(&state_before),
        "disabled-config ticks must leave existing model state untouched"
    );
}

#[test]
fn decision_tick_enforces_model_byte_budget_and_snapshot_roundtrip() {
    let (mut world, firm_id, _, _) =
        isolated_market_maker_world(true, ["value_hunter", "patient_entry", "risk_averse"]);
    let tick_ms = world.rules.tick_ms.max(1);
    let tick = u64::try_from(world.world_time_ms / tick_ms).unwrap_or(0);
    let config = world.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    let near_budget_state = |quote_padding: usize| {
        let mut remaining = quote_padding;
        let signal_memory = (0..MAX_PERSISTED_SIGNAL_ENTRIES)
            .map(|index| {
                let quotes = remaining.min(MAX_SIGNAL_SKU_LEN - 1);
                remaining -= quotes;
                let mut sku = "\"".repeat(quotes);
                sku.push_str(&"a".repeat(MAX_SIGNAL_SKU_LEN - quotes - 1));
                sku.push(char::from(b'0' + u8::try_from(index).unwrap_or(0)));
                AgentSignalMemory {
                    sku,
                    delta_bps: 2_000,
                    observed_tick: tick,
                    kind: AgentSignalKind::Private,
                }
            })
            .collect();
        AgentModelState {
            learned_bias_bps: max_dev,
            learned_value_weight_delta_bps: engine::sim::bots::MAX_LEARNED_WEIGHT_DELTA_BPS,
            learning_steps: 400,
            signal_memory,
            last_decision_tick: None,
        }
    };
    let state = (0..=MAX_SIGNAL_SKU_LEN * MAX_PERSISTED_SIGNAL_ENTRIES)
        .find_map(|quotes| {
            let candidate = near_budget_state(quotes);
            let mut with_decision = candidate.clone();
            with_decision.last_decision_tick = Some(tick);
            (candidate.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES
                && with_decision.serialized_bytes() > MAX_AGENT_MODEL_STATE_BYTES)
                .then_some(candidate)
        })
        .expect("construct state just below the byte budget");
    assert!(state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert_eq!(state.signal_memory.len(), MAX_PERSISTED_SIGNAL_ENTRIES);
    world.bots.bots.get_mut(&firm_id).expect("bot").model_state = state;
    for step in 1..=12_u64 {
        let tick_end_ms = i64::try_from(tick + step)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        world.world_time_ms = tick_end_ms;
        world.on_sim_bots_actions(tick_end_ms);
        if world
            .agent_model_state(&firm_id)
            .expect("state")
            .last_decision_tick
            .is_some()
        {
            break;
        }
    }
    let state = world.agent_model_state(&firm_id).expect("state");
    assert!(
        state.last_decision_tick.is_some(),
        "isolated market maker must record a decision"
    );
    assert!(
        state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES,
        "decision tick must keep live model state within the byte budget"
    );
    let value = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    let reencoded = decoded.to_snapshot_value().expect("reencode snapshot");
    assert_eq!(
        value, reencoded,
        "budget-enforced live state keeps snapshot decode/reencode canonical"
    );
}

#[test]
fn generated_population_profiles_are_distinct_bounded_and_snapshot_safe() {
    let mut first = enabled_world(730);
    let mut second = enabled_world(730);
    let mut titles: BTreeSet<(i64, i64, i64, i64)> = BTreeSet::new();
    for bot in first.bots.bots.values().filter(|bot| bot.is_active()) {
        let profile = first.agent_behavior_profile(&bot.id).expect("profile");
        let config = &first.rules.simulation.agent_models;
        assert!(profile.value_weight_bps <= cfg_i64(config.max_model_weight_bps));
        assert!(profile.momentum_weight_bps <= cfg_i64(config.max_model_weight_bps));
        assert!(profile.risk_aversion_bps <= 10_000);
        assert!(profile.attention_limit >= 1);
        assert!(profile.horizon_ticks <= config.memory_horizon_ticks);
        assert!(profile.private_signal_bias.abs() <= cfg_i64(config.max_belief_deviation_bps));
        assert!(profile.learning_rate_bps <= cfg_i64(config.learning_rate_bps));
        titles.insert((
            profile.value_weight_bps,
            profile.momentum_weight_bps,
            profile.risk_aversion_bps,
            profile.private_signal_bias,
        ));
    }
    assert!(
        titles.len() >= 8,
        "generated agents must use heterogeneous profiles, got {} distinct",
        titles.len()
    );
    // Visibility helpers bound focus and attention per agent.
    let sample = first
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let focus = first.agent_focus_skus(&sample);
    let profile = first.agent_behavior_profile(&sample).expect("profile");
    assert!(focus.len() <= usize::from(profile.attention_limit));
    assert!(
        focus.len() <= usize::from(first.rules.simulation.agent_models.max_focus_skus_per_agent)
    );

    // Run real activity, then verify conservation, determinism and bounded model state.
    first.advance_ticks(24);
    second.advance_ticks(24);
    assert_eq!(
        first.to_snapshot_value().expect("first snapshot"),
        second.to_snapshot_value().expect("second snapshot"),
        "same seed must produce identical agent model state"
    );
    let supply = money_supply(&first);
    assert_eq!(supply.conservation_residual_cents, 0);
    first.validate_supply_ledger().expect("ledger reconciles");
    let config = first.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    let max_signal =
        usize::from(config.max_signal_memory_entries).clamp(1, MAX_PERSISTED_SIGNAL_ENTRIES);
    let mut total_bytes = 0usize;
    let mut nonempty = 0usize;
    for bot in first.bots.bots.values().filter(|bot| bot.is_active()) {
        let state = first.agent_model_state(&bot.id).expect("state");
        assert!(state.learned_bias_bps.abs() <= max_dev);
        assert!(state.signal_memory.len() <= max_signal);
        assert!(
            state
                .signal_memory
                .iter()
                .all(|entry| { entry.delta_bps.abs() <= 2_000 && entry.sku.len() <= 64 })
        );
        let bytes = first.agent_model_state_bytes(&bot.id).expect("bytes");
        assert!(bytes <= MAX_AGENT_MODEL_STATE_BYTES);
        total_bytes = total_bytes.saturating_add(bytes);
        if !state.is_empty() {
            nonempty += 1;
        }
    }
    assert!(nonempty > 0, "agent activity must persist model state");
    let active = first.bots.active_count();
    assert!(total_bytes <= active.saturating_mul(MAX_AGENT_MODEL_STATE_BYTES));
    let metrics = first.agent_model_metrics();
    assert_eq!(metrics.active_agents, active);
    assert_eq!(metrics.agents_with_state, nonempty);
    assert!(metrics.total_state_bytes <= metric_bytes_cap(active));
    eprintln!(
        "agent model state measurement: active={} with_state={} signals={} total_bytes={} max_bytes={}",
        metrics.active_agents,
        metrics.agents_with_state,
        metrics.total_signal_entries,
        metrics.total_state_bytes,
        metrics.max_state_bytes
    );
    let view = first.agent_model_read_view(&sample).expect("read view");
    assert_eq!(view.firm_id, sample);
    assert!(view.state_bytes <= MAX_AGENT_MODEL_STATE_BYTES);

    // Snapshot roundtrip preserves the bounded state.
    let mut value = first.to_snapshot_value().expect("snapshot");
    let snapshot_bytes = serde_json::to_vec(&value).map_or(0, |bytes| bytes.len());
    eprintln!("agent model snapshot bytes: {snapshot_bytes}");
    let decoded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    for bot in first.bots.bots.values().filter(|bot| bot.is_active()) {
        assert_eq!(
            first.agent_model_state(&bot.id),
            decoded.agent_model_state(&bot.id),
            "model state must survive snapshot roundtrip for {}",
            bot.id
        );
    }
    // Hydration clamps hand-edited/legacy over-cap model state and defaults
    // missing `model_state` fields cleanly.
    let active_ids: Vec<String> = first
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .collect();
    let corrupt_id = active_ids[0].clone();
    let legacy_id = active_ids[1].clone();
    let corrupt_state = serde_json::json!({
        "learned_bias_bps": 99_999_999_i64,
        "learned_value_weight_delta_bps": -99_999_999_i64,
        "learning_steps": 7,
        "signal_memory": [
            {
                "sku": "x".repeat(300),
                "delta_bps": 99_999,
                "observed_tick": 0,
                "kind": "news"
            }
        ],
        "last_decision_tick": 1
    });
    if let Some(bots) = value
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
    {
        if let Some(bot) = bots
            .get_mut(&corrupt_id)
            .and_then(serde_json::Value::as_object_mut)
        {
            bot.insert("model_state".to_string(), corrupt_state);
        }
        if let Some(bot) = bots
            .get_mut(&legacy_id)
            .and_then(serde_json::Value::as_object_mut)
        {
            bot.remove("model_state");
        }
    }
    let hydrated = World::from_snapshot_value(value).expect("decode corrupted/legacy model state");
    let clamped = hydrated.agent_model_state(&corrupt_id).expect("state");
    assert!(clamped.learned_bias_bps.abs() <= max_dev);
    assert!(
        clamped.learned_value_weight_delta_bps.abs()
            <= engine::sim::bots::MAX_LEARNED_WEIGHT_DELTA_BPS
    );
    assert!(clamped.signal_memory.len() <= max_signal);
    assert!(clamped.signal_memory.iter().all(|entry| {
        entry.sku.len() <= engine::sim::bots::MAX_SIGNAL_SKU_LEN && entry.delta_bps.abs() <= 2_000
    }));
    let defaulted = hydrated.agent_model_state(&legacy_id).expect("state");
    assert!(defaulted.is_empty());
}

fn metric_bytes_cap(active: usize) -> usize {
    active.saturating_mul(MAX_AGENT_MODEL_STATE_BYTES)
}

#[test]
fn forecast_and_signal_hooks_expose_bounded_inputs_without_lookahead() {
    let mut world = legacy_world();
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "analyst")
        .or_else(|| world.bots.bots.values().find(|bot| bot.is_active()))
        .map(|bot| bot.id.clone())
        .expect("bot");
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let inputs = world
        .agent_forecast_inputs(&firm_id, &sku)
        .expect("forecast hook");
    assert!(inputs.fvm_cents > 0);
    assert!(inputs.fundamental_anchor_cents > 0);
    assert!(inputs.volatility_bps >= 0);
    assert!(inputs.spread_hint_bps > 0);
    let config = world.rules.simulation.agent_models.clone();
    let state = AgentModelState::default();
    let profile = world
        .agent_effective_behavior_profile(&firm_id)
        .expect("profile");
    let quote = compute_agent_reservation_quote(&profile, &state, &inputs, &config);
    assert_eq!(
        Some(quote),
        world.agent_reservation_price(&firm_id, &sku),
        "world read helper must agree with pure model"
    );
    let view = world.agent_model_read_view(&firm_id).expect("view");
    assert_eq!(view.profile, profile);
    assert!(view.signal_queue_len <= MAX_PERSISTED_SIGNAL_ENTRIES);
    let total = world.agent_model_state_bytes_total();
    assert!(
        total
            <= world
                .bots
                .active_count()
                .saturating_mul(MAX_AGENT_MODEL_STATE_BYTES)
    );

    // Future-dated world events are not consulted by the model hook.
    let before = world.agent_forecast_inputs(&firm_id, &sku).expect("inputs");
    let future_ms = world.world_time_ms.saturating_add(86_400_000);
    if let Some(event) = world.world_events.events.first_mut() {
        event.start_at_ms = future_ms;
        event.end_at_ms = future_ms.saturating_add(3_600_000);
    }
    let after = world.agent_forecast_inputs(&firm_id, &sku).expect("inputs");
    assert_eq!(
        before, after,
        "future events must not leak into model inputs"
    );
    let inputs_again = world.agent_forecast_inputs(&firm_id, &sku).expect("inputs");
    assert_eq!(after, inputs_again, "forecast hook must be deterministic");
    let _ = Venue::Market;
}
