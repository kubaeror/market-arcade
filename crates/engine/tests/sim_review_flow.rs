//! Fix-round Task 11 regression tests: bot cash reconciliation, venue
//! participation, budgets, credit repayment, idempotent hooks, watchlist
//! pruning, regime wiring and league action thresholds.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "sim_review_flow/support.rs"]
mod support;

#[path = "sim_review_flow/bot_venues_and_credit.rs"]
mod bot_venues_and_credit;

#[path = "sim_review_flow/hooks_regime_and_locks.rs"]
mod hooks_regime_and_locks;

#[path = "sim_review_flow/offline_and_catchup.rs"]
mod offline_and_catchup;

#[path = "sim_review_flow/armory_and_restart.rs"]
mod armory_and_restart;
