//! Serializable state for Vault Predictions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum price history points retained per market.
pub const MAX_PREDICTION_PRICE_HISTORY: usize = 300;
/// Maximum Prediction Tape entries retained in the snapshot.
pub const MAX_PREDICTION_TAPE: usize = 1_000;

/// One prediction template parsed from `events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionTemplate {
    pub id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub question_template: String,
    #[serde(default)]
    pub resolve_kind: String,
    #[serde(default)]
    pub resolve_params: Value,
    #[serde(default)]
    pub close_before_resolve_ms: i64,
    #[serde(default)]
    pub duration_range_days: Vec<i64>,
    #[serde(default)]
    pub rules: String,
}

/// Market lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PredictionMarketStatus {
    Open,
    Closed,
    Resolved,
    Void,
}

impl PredictionMarketStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Resolved => "resolved",
            Self::Void => "void",
        }
    }

    #[must_use]
    pub const fn is_tradable(self) -> bool {
        matches!(self, Self::Open)
    }
}

/// Resolver parameters snapshotted at market creation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionResolveParams {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub sku: Option<String>,
    #[serde(default)]
    pub threshold_cents: Option<i64>,
    #[serde(default)]
    pub rival_firm_id: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub regime: Option<String>,
    #[serde(default)]
    pub target_state: Option<String>,
    #[serde(default)]
    pub event_kind: Option<String>,
    #[serde(default)]
    pub rank: Option<u32>,
    /// Snapshot of the exact Armory rotation index targeted at creation.
    #[serde(default)]
    pub armory_rotation_index: Option<u32>,
    /// Snapshot of the league week index targeted at creation.
    #[serde(default)]
    pub league_week_index: Option<u64>,
    /// Snapshot of the observation/resolution window end.
    #[serde(default)]
    pub window_end_ms: Option<i64>,
    /// Source classifier snapshot tag (`sim_regime` for the simulation regime).
    #[serde(default)]
    pub regime_source: Option<String>,
}

/// One price point in a market's bounded history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionPricePoint {
    pub at_ms: i64,
    pub price_yes_cents: i64,
    pub price_no_cents: i64,
    pub yes_reserve_micro: i64,
    pub no_reserve_micro: i64,
}

/// One actor's binary position in a market.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionPosition {
    #[serde(default)]
    pub yes_micro: u64,
    #[serde(default)]
    pub no_micro: u64,
    #[serde(default)]
    pub yes_cost_cents: i64,
    #[serde(default)]
    pub no_cost_cents: i64,
    #[serde(default)]
    pub realized_pnl_cents: i64,
}

impl PredictionPosition {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.yes_micro == 0 && self.no_micro == 0
    }
}

/// Binary CPMM prediction market.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionMarket {
    pub id: String,
    #[serde(default)]
    pub serial: u64,
    pub template_id: String,
    pub resolve_kind: String,
    pub question: String,
    pub description: String,
    pub rules: String,
    pub category: String,
    pub created_at_ms: i64,
    pub close_at_ms: i64,
    pub resolve_at_ms: i64,
    pub status: PredictionMarketStatus,
    pub fee_bps: i64,
    pub yes_reserve_micro: i64,
    pub no_reserve_micro: i64,
    pub pool_cash_cents: i64,
    pub house_bankroll_cents: i64,
    pub price_yes_cents: i64,
    pub last_price_cents: i64,
    pub total_volume_cents: i64,
    pub total_fees_cents: i64,
    pub trade_count: u64,
    pub params: PredictionResolveParams,
    #[serde(default)]
    pub observed_yes: bool,
    #[serde(default)]
    pub saw_full: bool,
    #[serde(default)]
    pub resolved_outcome: Option<bool>,
    #[serde(default)]
    pub resolved_at_ms: Option<i64>,
    #[serde(default)]
    pub resolution_detail: String,
    #[serde(default)]
    pub total_payout_cents: i64,
    #[serde(default)]
    pub price_history: Vec<PredictionPricePoint>,
    #[serde(default)]
    pub positions: BTreeMap<String, PredictionPosition>,
}

impl PredictionMarket {
    #[must_use]
    pub fn no_price_cents(&self) -> i64 {
        (100 - self.price_yes_cents).clamp(1, 99)
    }

    #[must_use]
    pub fn price_for_side(&self, side: OutcomeSide) -> i64 {
        match side {
            OutcomeSide::Yes => self.price_yes_cents,
            OutcomeSide::No => self.no_price_cents(),
        }
    }
}

/// Binary outcome side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeSide {
    Yes,
    No,
}

impl OutcomeSide {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "yes" => Some(Self::Yes),
            "no" => Some(Self::No),
            _ => None,
        }
    }
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
        }
    }
}

/// One Prediction Tape entry (public, separate from Global Tape).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionTapeEntry {
    pub id: u64,
    pub at_ms: i64,
    pub market_id: String,
    pub actor_id: String,
    pub kind: String,
    pub side: Option<OutcomeSide>,
    pub action: String,
    pub shares_micro: u64,
    pub amount_cents: i64,
    pub fee_cents: i64,
    pub price_cents: i64,
    pub price_yes_cents: i64,
    #[serde(default)]
    pub outcome: Option<bool>,
    #[serde(default)]
    pub note: String,
}

/// Trade preview/result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionTradePreview {
    pub market_id: String,
    pub side: OutcomeSide,
    pub action: String,
    pub amount_cents: i64,
    pub shares_micro: u64,
    pub avg_price_cents: i64,
    pub fee_cents: i64,
    pub total_debit_cents: i64,
    pub net_credit_cents: i64,
    pub new_price_yes_cents: i64,
    pub max_payout_cents: i64,
    pub balance_after_cents: i64,
    pub position_cost_after_cents: i64,
    pub cap_cents: i64,
}

/// Trade execution result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionTradeResult {
    pub preview: PredictionTradePreview,
    pub tape: PredictionTapeEntry,
    pub realized_pnl_cents: i64,
    pub position: PredictionPosition,
    pub balance_cents: i64,
    pub market: PredictionMarket,
}

/// Trade request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionTradeRequest {
    pub market_id: String,
    /// `yes` or `no`.
    pub side: String,
    /// `buy` or `sell`.
    pub action: String,
    /// Buy spend into the pool in cents (fee added on top).
    #[serde(default)]
    pub amount_cents: Option<i64>,
    /// Sell quantity in micro-shares.
    #[serde(default)]
    pub shares_micro: Option<u64>,
    /// Sell the whole held position.
    #[serde(default)]
    pub sell_all: bool,
}

/// Stored position view for one actor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionPositionView {
    pub market_id: String,
    pub question: String,
    pub category: String,
    pub status: PredictionMarketStatus,
    pub side: OutcomeSide,
    pub shares_micro: u64,
    pub cost_basis_cents: i64,
    pub value_cents: i64,
    pub unrealized_pnl_cents: i64,
    pub price_cents: i64,
    pub close_at_ms: i64,
    pub resolve_at_ms: i64,
    #[serde(default)]
    pub resolved_outcome: Option<bool>,
}

/// Market view with optional viewer position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionMarketView {
    pub market: PredictionMarket,
    #[serde(default)]
    pub my_position: Option<PredictionPosition>,
    pub my_position_value_cents: i64,
}

/// Full predictions state stored in the snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionsState {
    #[serde(default)]
    pub templates: Vec<PredictionTemplate>,
    #[serde(default)]
    pub markets: BTreeMap<String, PredictionMarket>,
    #[serde(default = "one")]
    pub next_market_serial: u64,
    #[serde(default)]
    pub tape: Vec<PredictionTapeEntry>,
    #[serde(default = "one")]
    pub next_tape_id: u64,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    #[serde(default)]
    pub total_fees_cents: i64,
    #[serde(default)]
    pub total_payouts_cents: i64,
    #[serde(default)]
    pub total_volume_cents: i64,
    #[serde(default)]
    pub resolved_markets: u64,
    #[serde(default)]
    pub void_markets: u64,
    /// Cumulative payouts funded by reserved house bankroll.
    #[serde(default)]
    pub total_house_payouts_cents: i64,
    /// Cumulative residual pool cash returned/booked to House Treasury.
    #[serde(default)]
    pub total_pool_residual_cents: i64,
    /// Cumulative unused bankroll released back to House Treasury.
    #[serde(default)]
    pub total_bankroll_released_cents: i64,
    /// Cumulative obligations that could not be paid due to shortfall.
    #[serde(default)]
    pub total_unpaid_cents: i64,
}

const fn one() -> u64 {
    1
}

impl PredictionsState {
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.markets
            .values()
            .filter(|market| {
                matches!(
                    market.status,
                    PredictionMarketStatus::Open | PredictionMarketStatus::Closed
                )
            })
            .count()
    }
}
