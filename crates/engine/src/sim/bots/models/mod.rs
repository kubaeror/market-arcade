//! Heterogeneous per-agent valuation, strategy and private-signal models (T43).
//!
//! Profiles are derived deterministically from T28 identity traits/archetype
//! and serialized only as bounded per-agent model state. Strategy modules
//! cover value, momentum, market-maker, collector/unboxer, casual and analyst
//! behavior; read hooks are exposed for T44 forecast/hedging, T50 metrics,
//! T53 signal delivery and T58 state budgets.

pub mod analyst;
pub mod casual;
pub mod collector;
pub mod intention;
pub mod market_maker;
pub mod momentum;
pub mod profile;
pub mod signals;
pub mod state;
pub mod value;

pub use intention::{
    AgentModelInputs, AgentOrderIntention, AgentOrderSide, AgentReservationQuote,
    compute_agent_order_intention, compute_agent_reservation_quote,
};
pub use profile::{
    AgentBehaviorProfile, AgentModelStyle, MAX_ATTENTION_LIMIT, MAX_HORIZON_TICKS,
    MAX_INVENTORY_SKEW_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS, MAX_LEARNING_RATE_BPS,
    MAX_PRIVATE_SIGNAL_BIAS_BPS, MIN_HORIZON_TICKS,
};
pub use signals::{
    AgentPublicSignalBoard, MAX_SIGNAL_BOARD_ENTRIES, SIGNAL_BOARD_SCAN_LIMIT,
    agent_model_private_noise_bps,
};
pub use state::{
    AgentModelMetrics, AgentModelReadView, AgentModelState, AgentSignalKind, AgentSignalMemory,
    MAX_AGENT_MODEL_STATE_BYTES, MAX_PERSISTED_LEARNING_STEPS, MAX_PERSISTED_SIGNAL_ENTRIES,
    MAX_SIGNAL_SKU_LEN, MAX_STORED_SIGNAL_DELTA_BPS,
};
