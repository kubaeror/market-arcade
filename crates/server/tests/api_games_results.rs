//! Phase-B games result-action HTTP tests: read-only preview, atomic
//! idempotent Sell-below-to-Vault execution, error extras, exact stack-lot
//! identity and docs route parity.
#![allow(clippy::too_many_lines)]

mod common;

#[path = "api_games_results/support.rs"]
mod support;

#[path = "api_games_results/results.rs"]
mod results;

#[path = "api_games_results/batch_atomicity.rs"]
mod batch_atomicity;

#[path = "api_games_results/auto_sell.rs"]
mod auto_sell;
