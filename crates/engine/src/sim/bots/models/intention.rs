//! Reservation prices, quotes and order intentions from heterogeneous models.
//!
//! All math is integer cents/bps with deterministic bounded outputs. Inputs
//! combine T40 derived mid/vol/momentum, T42 fundamental anchors, supply
//! pressure, regime risk, bounded public/private signals and per-SKU
//! inventory. No wall clock, OS RNG, network, future event or private tape is
//! consulted.

use domain::content::config::SimulationAgentModelsConfig;

use crate::valuation::mul_div_sat;

use super::momentum::momentum_tilt_bps;
use super::profile::{AgentBehaviorProfile, MAX_INVENTORY_SKEW_BPS};
use super::state::AgentModelState;
use super::value::value_fair_cents;

/// Side of an intended order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentOrderSide {
    /// Buy intent.
    Buy,
    /// Sell intent.
    Sell,
}

/// Deterministic inputs consumed by the reservation-price model for one SKU.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentModelInputs {
    /// Current market FVM in cents.
    pub fvm_cents: i64,
    /// T42 fundamental anchor in cents.
    pub fundamental_anchor_cents: i64,
    /// T40 derived reference/mid in cents.
    pub reference_cents: i64,
    /// T40 reference offset from catalog anchor in bps.
    pub mid_offset_bps: i64,
    /// T40 derived momentum component in bps.
    pub momentum_bps: i64,
    /// T40 derived volatility in bps.
    pub volatility_bps: i64,
    /// T40 advisory spread hint in bps.
    pub spread_hint_bps: i64,
    /// T42 supply-chain pressure in bps.
    pub supply_pressure_bps: i64,
    /// Public news/analyst/regime signal in bps (bounded by caller).
    pub public_signal_bps: i64,
    /// Deterministic private noise in bps (bounded).
    pub private_noise_bps: i64,
    /// Current owned inventory units for the SKU.
    pub inventory_units: u64,
    /// Desired inventory target units for the SKU.
    pub target_units: u64,
    /// Regime risk multiplier in bps (10 000 neutral).
    pub regime_risk_multiplier_bps: i64,
    /// Whether T42 fundamental anchors are enabled.
    pub fundamentals_enabled: bool,
}

/// Bounded agent reservation quote for one SKU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AgentReservationQuote {
    /// Model fair value in cents.
    pub fair_cents: i64,
    /// Reservation bid price in cents.
    pub bid_cents: i64,
    /// Reservation ask price in cents.
    pub ask_cents: i64,
    /// Reservation spread in bps.
    pub spread_bps: i64,
    /// Inventory skew applied to quotes in bps.
    pub skew_bps: i64,
    /// Combined bounded signal/bias in bps.
    pub signal_bps: i64,
    /// Risk capacity in bps (`0` max risk .. `10_000` no risk).
    pub risk_cap_bps: i64,
    /// Horizon in game ticks.
    pub horizon_ticks: u32,
    /// Attention limit in units.
    pub attention_limit: u16,
}

/// One bounded order intention derived from a reservation quote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentOrderIntention {
    /// Order side.
    pub side: AgentOrderSide,
    /// Limit/reservation price in cents.
    pub price_cents: i64,
    /// Risk-scaled quantity (bounded to the caller's base quantity).
    pub qty: u64,
    /// Reservation quote backing this intention.
    pub reservation: AgentReservationQuote,
}

/// Computes the bounded reservation quote for one agent/state/input tuple.
#[must_use]
pub fn compute_agent_reservation_quote(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
) -> AgentReservationQuote {
    let effective = profile.with_learning(state, config);
    let max_weight = i64::try_from(config.max_model_weight_bps)
        .unwrap_or(10_000)
        .clamp(1, 10_000);
    let max_dev = i64::try_from(config.max_belief_deviation_bps)
        .unwrap_or(2_500)
        .clamp(0, 10_000);
    let fvm = inputs.fvm_cents.max(1);

    let core_fair = value_fair_cents(&effective, inputs);
    let momentum_tilt = momentum_tilt_bps(&effective, inputs);

    let supply_pressure = inputs.supply_pressure_bps.clamp(-2_000, 2_000);
    let supply_tilt = mul_div_sat(
        supply_pressure,
        effective.value_weight_bps.clamp(0, max_weight),
        40_000,
    );
    let attention_budget = i64::from(config.attention_budget_per_tick).max(1);
    let attention_scale = mul_div_sat(
        i64::from(profile.attention_limit.max(1)),
        10_000,
        attention_budget,
    )
    .clamp(2_500, 15_000);
    let scaled_public = mul_div_sat(
        inputs.public_signal_bps.clamp(-2_000, 2_000),
        attention_scale,
        10_000,
    );
    let signal_bps = effective
        .private_signal_bias
        .saturating_add(state.learned_bias_bps)
        .saturating_add(scaled_public)
        .saturating_add(inputs.private_noise_bps)
        .saturating_add(supply_tilt)
        .clamp(-max_dev, max_dev);

    let fair_with_momentum = mul_div_sat(
        core_fair.max(1),
        10_000_i64.saturating_add(momentum_tilt),
        10_000,
    )
    .max(1);
    let fair = mul_div_sat(
        fair_with_momentum,
        10_000_i64.saturating_add(signal_bps),
        10_000,
    )
    .clamp((fvm / 2).max(1), fvm.saturating_mul(2).max(1));

    let volatility = inputs.volatility_bps.max(0).clamp(0, 20_000);
    let risk = effective.risk_aversion_bps.clamp(0, 10_000);
    let spread_hint = inputs.spread_hint_bps.clamp(5, 5_000);
    let volatility_spread = mul_div_sat(volatility, risk, 40_000);
    let risk_spread = risk / 40;
    let regime_risk = inputs.regime_risk_multiplier_bps.clamp(1_000, 20_000);
    let regime_guard = mul_div_sat(
        spread_hint,
        (10_000i64.saturating_sub(regime_risk)).max(0),
        10_000,
    );
    let spread_bps = spread_hint
        .saturating_add(volatility_spread)
        .saturating_add(risk_spread)
        .saturating_add(regime_guard)
        .saturating_add(50)
        .clamp(30, 5_000);

    let target = inputs.target_units.max(1);
    let owned = i64::try_from(inputs.inventory_units).unwrap_or(i64::MAX);
    let excess = owned.saturating_sub(i64::try_from(target).unwrap_or(1));
    let raw_skew = excess.saturating_mul(
        -effective
            .inventory_skew_bps
            .clamp(0, MAX_INVENTORY_SKEW_BPS),
    );
    let skew_bps = raw_skew.clamp(-MAX_INVENTORY_SKEW_BPS, MAX_INVENTORY_SKEW_BPS);

    let bid_bps = (10_000i64
        .saturating_sub(spread_bps / 2)
        .saturating_add(skew_bps))
    .clamp(1_000, 11_000);
    let ask_bps = (10_000i64
        .saturating_add(spread_bps / 2)
        .saturating_add(skew_bps))
    .clamp(1_000, 19_000);
    let bid_cents = mul_div_sat(fair.max(1), bid_bps, 10_000).max(1);
    let ask_cents = mul_div_sat(fair.max(1), ask_bps, 10_000).max(bid_cents.saturating_add(1));
    let risk_cap_bps = (10_000i64.saturating_sub(risk)).clamp(1_000, 10_000);

    AgentReservationQuote {
        fair_cents: fair.max(1),
        bid_cents,
        ask_cents,
        spread_bps,
        skew_bps,
        signal_bps,
        risk_cap_bps,
        horizon_ticks: effective.horizon_ticks,
        attention_limit: effective.attention_limit,
    }
}

/// Computes a bounded risk-scaled order intention for one side.
#[must_use]
pub fn compute_agent_order_intention(
    profile: &AgentBehaviorProfile,
    state: &AgentModelState,
    inputs: &AgentModelInputs,
    config: &SimulationAgentModelsConfig,
    side: AgentOrderSide,
    base_qty: u64,
) -> Option<AgentOrderIntention> {
    if base_qty == 0 {
        return None;
    }
    let quote = compute_agent_reservation_quote(profile, state, inputs, config);
    let scaled_qty = mul_div_sat(
        i64::try_from(base_qty).unwrap_or(i64::MAX),
        quote.risk_cap_bps,
        10_000,
    )
    .clamp(1, i64::try_from(base_qty).unwrap_or(1));
    let qty = u64::try_from(scaled_qty).unwrap_or(1).max(1).min(base_qty);
    let price_cents = match side {
        AgentOrderSide::Buy => quote.bid_cents,
        AgentOrderSide::Sell => quote.ask_cents,
    };
    Some(AgentOrderIntention {
        side,
        price_cents: price_cents.max(1),
        qty,
        reservation: quote,
    })
}
