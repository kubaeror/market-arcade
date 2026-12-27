//! Deterministic per-agent behavior profiles derived from T28 identity traits.
//!
//! Profiles are never persisted as mutable state: they are a pure function of
//! an agent's archetype, bounded T28 strategy traits, risk profile, stable
//! identity key and the validated `simulation.agent_models` caps. Learning is
//! persisted separately in [`super::state::AgentModelState`] and applied on
//! top of the derived profile through [`AgentBehaviorProfile::with_learning`].

use domain::content::config::SimulationAgentModelsConfig;
use serde::{Deserialize, Serialize};

use super::state::AgentModelState;

/// Hard upper bound for an inventory-skew coefficient/offset in bps.
pub const MAX_INVENTORY_SKEW_BPS: i64 = 2_500;
/// Hard upper bound for horizon in game ticks.
pub const MAX_HORIZON_TICKS: u32 = 2_880;
/// Hard lower bound for horizon in game ticks.
pub const MIN_HORIZON_TICKS: u32 = 4;
/// Hard upper bound for per-decision attention units.
pub const MAX_ATTENTION_LIMIT: u16 = 64;
/// Hard upper bound for learning rate in bps.
pub const MAX_LEARNING_RATE_BPS: i64 = 1_000;
/// Hard upper bound for absolute private signal bias in bps.
pub const MAX_PRIVATE_SIGNAL_BIAS_BPS: i64 = 1_500;
/// Hard upper bound for absolute learned value-weight delta in bps.
pub const MAX_LEARNED_WEIGHT_DELTA_BPS: i64 = 1_000;

/// Coarse behavior style used by read hooks and metrics.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum AgentModelStyle {
    /// Balanced blend of fundamental value and momentum.
    #[default]
    Balanced,
    /// Fundamental/value-driven desk.
    Value,
    /// Momentum/trend-driven desk.
    Momentum,
    /// Collection/rarity-driven desk.
    Collector,
    /// Two-sided liquidity provider.
    MarketMaker,
    /// Small low-attention retail participant.
    Casual,
    /// Research/forecast desk.
    Analyst,
}

/// Bounded heterogeneous behavior profile for one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentBehaviorProfile {
    /// Coarse style classification.
    pub style: AgentModelStyle,
    /// Weight on the T42 fundamental anchor vs current FVM in fair value.
    pub value_weight_bps: i64,
    /// Weight on T40 momentum/mid-offset tilt in fair value.
    pub momentum_weight_bps: i64,
    /// Inventory-skew coefficient in bps per excess unit.
    pub inventory_skew_bps: i64,
    /// Risk aversion in bps (`0` aggressive .. `10_000` maximally cautious).
    pub risk_aversion_bps: i64,
    /// Decision/inventory horizon in game ticks.
    pub horizon_ticks: u32,
    /// Maximum SKUs/signals attended per decision.
    pub attention_limit: u16,
    /// Persistent private signal bias in bps.
    pub private_signal_bias: i64,
    /// Learning rate per realized outcome observation in bps.
    pub learning_rate_bps: i64,
    /// Contrarian tendency in bps (`0` follows momentum, `10_000` fades it).
    pub contrarian_bps: i64,
}

impl Default for AgentBehaviorProfile {
    fn default() -> Self {
        Self {
            style: AgentModelStyle::Balanced,
            value_weight_bps: 5_000,
            momentum_weight_bps: 2_000,
            inventory_skew_bps: 120,
            risk_aversion_bps: 5_000,
            horizon_ticks: 96,
            attention_limit: 8,
            private_signal_bias: 0,
            learning_rate_bps: 250,
            contrarian_bps: 0,
        }
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn mix(seed: u64, label: &str, a: u64, b: u64) -> u64 {
    domain::rng::splitmix64(
        seed ^ fnv1a(label.as_bytes())
            ^ domain::rng::splitmix64(a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b),
    )
}

fn signed_bounded(hash: u64, bound: i64) -> i64 {
    if bound <= 0 {
        return 0;
    }
    let span = u64::try_from(bound.saturating_mul(2).saturating_add(1)).unwrap_or(u64::MAX);
    i64::try_from(hash % span).unwrap_or(0) - bound
}

fn archetype_base(archetype: &str) -> AgentBehaviorProfile {
    match archetype {
        "market_maker" => AgentBehaviorProfile {
            style: AgentModelStyle::MarketMaker,
            value_weight_bps: 6_500,
            momentum_weight_bps: 1_500,
            inventory_skew_bps: 260,
            risk_aversion_bps: 4_200,
            horizon_ticks: 96,
            attention_limit: 12,
            private_signal_bias: 80,
            learning_rate_bps: 300,
            contrarian_bps: 1_500,
        },
        "flipper" => AgentBehaviorProfile {
            style: AgentModelStyle::Balanced,
            value_weight_bps: 4_500,
            momentum_weight_bps: 3_500,
            inventory_skew_bps: 180,
            risk_aversion_bps: 5_200,
            horizon_ticks: 48,
            attention_limit: 14,
            private_signal_bias: 120,
            learning_rate_bps: 350,
            contrarian_bps: 0,
        },
        "sniper" => AgentBehaviorProfile {
            style: AgentModelStyle::Momentum,
            value_weight_bps: 3_500,
            momentum_weight_bps: 4_500,
            inventory_skew_bps: 160,
            risk_aversion_bps: 4_800,
            horizon_ticks: 24,
            attention_limit: 16,
            private_signal_bias: 180,
            learning_rate_bps: 400,
            contrarian_bps: 0,
        },
        "collector_fund" => AgentBehaviorProfile {
            style: AgentModelStyle::Collector,
            value_weight_bps: 7_200,
            momentum_weight_bps: 900,
            inventory_skew_bps: 140,
            risk_aversion_bps: 3_600,
            horizon_ticks: 384,
            attention_limit: 10,
            private_signal_bias: 90,
            learning_rate_bps: 250,
            contrarian_bps: 2_500,
        },
        "whale" => AgentBehaviorProfile {
            style: AgentModelStyle::Collector,
            value_weight_bps: 5_600,
            momentum_weight_bps: 2_400,
            inventory_skew_bps: 320,
            risk_aversion_bps: 3_000,
            horizon_ticks: 192,
            attention_limit: 12,
            private_signal_bias: 60,
            learning_rate_bps: 250,
            contrarian_bps: 1_000,
        },
        "casual_cohort" => AgentBehaviorProfile {
            style: AgentModelStyle::Casual,
            value_weight_bps: 2_800,
            momentum_weight_bps: 2_800,
            inventory_skew_bps: 90,
            risk_aversion_bps: 7_000,
            horizon_ticks: 96,
            attention_limit: 6,
            private_signal_bias: 40,
            learning_rate_bps: 180,
            contrarian_bps: 0,
        },
        "unboxer_alchemist" => AgentBehaviorProfile {
            style: AgentModelStyle::Collector,
            value_weight_bps: 6_500,
            momentum_weight_bps: 1_400,
            inventory_skew_bps: 200,
            risk_aversion_bps: 4_500,
            horizon_ticks: 144,
            attention_limit: 12,
            private_signal_bias: 80,
            learning_rate_bps: 300,
            contrarian_bps: 0,
        },
        "analyst" => AgentBehaviorProfile {
            style: AgentModelStyle::Analyst,
            value_weight_bps: 5_400,
            momentum_weight_bps: 3_200,
            inventory_skew_bps: 100,
            risk_aversion_bps: 3_200,
            horizon_ticks: 288,
            attention_limit: 16,
            private_signal_bias: 220,
            learning_rate_bps: 350,
            contrarian_bps: 0,
        },
        _ => AgentBehaviorProfile::default(),
    }
}

impl AgentBehaviorProfile {
    /// Derives a deterministic bounded profile from T28 identity traits,
    /// archetype, risk profile and a stable identity key (firm id).
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn derive(
        archetype: &str,
        traits: &[String],
        risk_profile: &str,
        identity_key: &str,
        config: &SimulationAgentModelsConfig,
    ) -> Self {
        let mut profile = archetype_base(archetype.trim());
        let mut value = profile.value_weight_bps;
        let mut momentum = profile.momentum_weight_bps;
        let mut skew = profile.inventory_skew_bps;
        let mut risk = profile.risk_aversion_bps;
        let mut horizon = i64::from(profile.horizon_ticks);
        let mut attention = i64::from(profile.attention_limit);
        let mut bias = profile.private_signal_bias;
        let mut learning = profile.learning_rate_bps;
        let mut contrarian = profile.contrarian_bps;

        match risk_profile.trim() {
            "conservative" => {
                risk = risk.saturating_add(1_000);
                momentum = momentum.saturating_sub(250);
                value = value.saturating_add(350);
            }
            "aggressive" => {
                risk = risk.saturating_sub(1_000);
                momentum = momentum.saturating_add(350);
                value = value.saturating_sub(200);
            }
            _ => {}
        }

        for trait_id in traits.iter().take(usize::from(config.max_traits_per_agent)) {
            match trait_id.as_str() {
                "patient_entry" => {
                    momentum = momentum.saturating_sub(400);
                    horizon = horizon.saturating_add(horizon / 4);
                    attention = attention.saturating_sub(1);
                }
                "fast_reaction" => {
                    momentum = momentum.saturating_add(600);
                    horizon = horizon.saturating_sub(horizon / 4);
                    attention = attention.saturating_add(2);
                }
                "deep_liquidity" => {
                    skew = skew.saturating_add(60);
                    risk = risk.saturating_sub(250);
                }
                "tight_spread" => {
                    risk = risk.saturating_sub(200);
                    skew = skew.saturating_add(40);
                }
                "risk_averse" => {
                    risk = risk.saturating_add(1_400);
                    momentum = momentum.saturating_sub(300);
                    value = value.saturating_add(200);
                }
                "risk_seeking" => {
                    risk = risk.saturating_sub(1_200);
                    momentum = momentum.saturating_add(400);
                    skew = skew.saturating_add(60);
                }
                "momentum_reader" | "trend_follower" => {
                    momentum = momentum.saturating_add(1_200);
                    value = value.saturating_sub(700);
                }
                "value_hunter" => {
                    value = value.saturating_add(1_200);
                    momentum = momentum.saturating_sub(700);
                }
                "contrarian" => {
                    contrarian = contrarian.saturating_add(6_000);
                    momentum = momentum.saturating_add(400);
                }
                "inventory_skew_aware" => {
                    skew = skew.saturating_add(120);
                }
                "event_driven" | "news_sensitive" => {
                    bias = bias.saturating_add(120);
                    attention = attention.saturating_add(2);
                }
                "float_focused" => {
                    value = value.saturating_add(450);
                    momentum = momentum.saturating_sub(150);
                }
                "pattern_curator" => {
                    value = value.saturating_add(350);
                    horizon = horizon.saturating_add(horizon / 4);
                }
                "volume_scaler" => {
                    momentum = momentum.saturating_add(250);
                    attention = attention.saturating_add(2);
                }
                "cost_disciplined" => {
                    risk = risk.saturating_add(400);
                    momentum = momentum.saturating_sub(100);
                }
                "long_horizon" => {
                    horizon = horizon.saturating_add(horizon / 2);
                    momentum = momentum.saturating_sub(250);
                }
                "opportunistic" => {
                    momentum = momentum.saturating_add(350);
                    horizon = horizon.saturating_sub(horizon / 4);
                }
                "flow_sensitive" => {
                    momentum = momentum.saturating_add(250);
                    attention = attention.saturating_add(1);
                }
                _ => {}
            }
        }

        let key_hash = mix(
            0xA6E7_4300_0000_0001,
            "agent_profile",
            fnv1a(identity_key.as_bytes()),
            fnv1a(archetype.as_bytes()),
        );
        value = value.saturating_add(signed_bounded(key_hash, 300));
        momentum =
            momentum.saturating_add(signed_bounded(mix(key_hash, "momentum_jitter", 2, 0), 300));
        skew = skew.saturating_add(signed_bounded(mix(key_hash, "skew_jitter", 3, 0), 40));
        risk = risk.saturating_add(signed_bounded(mix(key_hash, "risk_jitter", 4, 0), 350));
        horizon = horizon.saturating_add(signed_bounded(mix(key_hash, "horizon_jitter", 5, 0), 8));
        bias = bias.saturating_add(signed_bounded(mix(key_hash, "bias_jitter", 6, 0), 90));
        learning = learning.saturating_add(signed_bounded(mix(key_hash, "learn_jitter", 7, 0), 40));

        let max_weight = i64::try_from(config.max_model_weight_bps)
            .unwrap_or(10_000)
            .clamp(1, 10_000);
        let max_dev = i64::try_from(config.max_belief_deviation_bps)
            .unwrap_or(2_500)
            .clamp(0, 10_000);
        let max_bias = max_dev.min(MAX_PRIVATE_SIGNAL_BIAS_BPS);
        let attention_budget = i64::from(config.attention_budget_per_tick).clamp(1, 64);
        let max_candidates = i64::from(config.max_attention_candidates).clamp(1, 64);
        let max_attention = attention_budget
            .min(max_candidates)
            .min(i64::from(MAX_ATTENTION_LIMIT));
        let max_horizon = config
            .memory_horizon_ticks
            .clamp(MIN_HORIZON_TICKS, MAX_HORIZON_TICKS);

        profile.value_weight_bps = value.clamp(0, max_weight);
        profile.momentum_weight_bps = momentum.clamp(0, max_weight);
        profile.inventory_skew_bps = skew.clamp(0, MAX_INVENTORY_SKEW_BPS);
        profile.risk_aversion_bps = risk.clamp(0, 10_000);
        profile.horizon_ticks = u32::try_from(horizon)
            .unwrap_or(MIN_HORIZON_TICKS)
            .clamp(MIN_HORIZON_TICKS, max_horizon);
        profile.attention_limit = u16::try_from(attention.clamp(1, max_attention)).unwrap_or(1);
        profile.private_signal_bias = bias.clamp(-max_bias, max_bias);
        profile.learning_rate_bps = learning.clamp(
            0,
            i64::try_from(config.learning_rate_bps)
                .unwrap_or(500)
                .clamp(0, MAX_LEARNING_RATE_BPS),
        );
        profile.contrarian_bps = contrarian.clamp(0, 10_000);
        profile.style = classify_style(archetype.trim(), &profile);
        profile
    }

    /// Applies bounded persisted learning deltas to the derived profile.
    #[must_use]
    pub fn with_learning(
        &self,
        state: &AgentModelState,
        config: &SimulationAgentModelsConfig,
    ) -> Self {
        let max_weight = i64::try_from(config.max_model_weight_bps)
            .unwrap_or(10_000)
            .clamp(1, 10_000);
        let delta = state
            .learned_value_weight_delta_bps
            .clamp(-MAX_LEARNED_WEIGHT_DELTA_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS);
        let mut effective = self.clone();
        effective.value_weight_bps = self
            .value_weight_bps
            .saturating_add(delta)
            .clamp(0, max_weight);
        effective.momentum_weight_bps = self.momentum_weight_bps.clamp(0, max_weight);
        effective
    }
}

fn classify_style(archetype: &str, profile: &AgentBehaviorProfile) -> AgentModelStyle {
    match archetype {
        "market_maker" => AgentModelStyle::MarketMaker,
        "collector_fund" | "whale" | "unboxer_alchemist" => AgentModelStyle::Collector,
        "casual_cohort" => AgentModelStyle::Casual,
        "analyst" => AgentModelStyle::Analyst,
        _ => {
            if profile.value_weight_bps >= profile.momentum_weight_bps.saturating_add(1_200) {
                AgentModelStyle::Value
            } else if profile.momentum_weight_bps >= profile.value_weight_bps.saturating_add(1_200)
            {
                AgentModelStyle::Momentum
            } else {
                AgentModelStyle::Balanced
            }
        }
    }
}
