//! Task T35: account-backed sharded liquidity desks, derived quotes, finite
//! capacity/reservations, atomic settlement, TTL/revision conflicts, legacy
//! retirement and warm-up prints.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "market_liquidity/support.rs"]
mod support;

#[path = "market_liquidity/coverage.rs"]
mod coverage;

#[path = "market_liquidity/quotes_and_fills.rs"]
mod quotes_and_fills;

#[path = "market_liquidity/scenarios.rs"]
mod scenarios;
