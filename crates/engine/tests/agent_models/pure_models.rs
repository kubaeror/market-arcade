//! Pure agent behavior profiles, reservation quotes and belief caps.

use domain::content::config::SimulationAgentModelsConfig;
use engine::sim::bots::{
    AgentBehaviorProfile, AgentModelState, AgentOrderSide, agent_model_private_noise_bps,
    compute_agent_order_intention, compute_agent_reservation_quote,
};

use super::support::{base_inputs, cfg_i64};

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
