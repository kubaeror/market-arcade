//! Account-backed standing liquidity desks (Task T35).
//!
//! Every tradable Market SKU is covered by a deterministic shard of existing
//! T28 `market_maker` firm accounts. Quotes are derived lazily on demand from
//! a per-desk/SKU [`QuoteMandate`] and never materialize resting [`crate::market::Order`]
//! objects for the whole catalog: `market.orders` therefore does not scale
//! with catalog size. Capacity is finite and backed by real desk wallet cash
//! and T41 lazy issuance capacity; fills materialize concrete units and settle
//! atomically through the standard Market settlement pipeline.

mod book;
mod fills;
mod math;
mod planning;
mod requote;
mod routing;
mod state;
mod validation;

pub use math::is_liquidity_quote_id;
pub(crate) use state::PendingLiquidityFill;
pub use state::{
    LIQUIDITY_DESK_SOURCE, LiquidityBackingSummary, LiquidityBook, LiquidityDesk,
    LiquidityQuoteLevel, LiquidityRequoteReport, LiquidityState, QuoteMandate,
};
