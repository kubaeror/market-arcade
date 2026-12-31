//! Phase D1 engine tests: Vault Shop catalog + trade preview/execute.
//!
//! Covers `TradeDesk` receive valuation (83% FVM + permanent A-1 promo guard),
//! Vault retail promo pricing/effective units, Vault-Balance-only top-up, no
//! excess payout, atomic give/receive transfer, accounting/tape/MIB/progress,
//! validation/non-tradables/locks, conflicts and read-only preview.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "shop_trade/support.rs"]
mod support;

#[path = "shop_trade/catalog_validation.rs"]
mod catalog_validation;

#[path = "shop_trade/preview_guards.rs"]
mod preview_guards;

#[path = "shop_trade/execute_transfers.rs"]
mod execute_transfers;

#[path = "shop_trade/locks_conflicts.rs"]
mod locks_conflicts;
