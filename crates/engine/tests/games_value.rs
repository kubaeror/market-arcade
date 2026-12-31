//! Shared intrinsic game valuation and exact-SKU prize minting.
//!
//! The expected-value helpers are closed-form integer rationals over the real
//! engine float distribution (`FloatTailWeights::DEFAULT`) and `pattern_for`
//! rules. The empirical sample test documents the known approximations:
//! unique collision rerolls bias individual samples away from the independent
//! per-draw distribution by a negligible amount, and pattern seeds are drawn
//! from `u32` so modulo buckets carry standard modulo bias.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "games_value/support.rs"]
mod support;

#[path = "games_value/expected_value.rs"]
mod expected_value;

#[path = "games_value/prize_minting.rs"]
mod prize_minting;

#[path = "games_value/references_and_eligibility.rs"]
mod references_and_eligibility;
