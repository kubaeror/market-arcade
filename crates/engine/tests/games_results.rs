//! Engine atomic batch Sell-below-to-Vault result actions and exact stack-lot
//! buyback delegation.
#![allow(clippy::too_many_lines)]

mod common;

#[path = "games_results/support.rs"]
mod support;

#[path = "games_results/batch_quotes.rs"]
mod batch_quotes;

#[path = "games_results/batch_lots.rs"]
mod batch_lots;

#[path = "games_results/batch_validation.rs"]
mod batch_validation;

#[path = "games_results/auto_sell.rs"]
mod auto_sell;
