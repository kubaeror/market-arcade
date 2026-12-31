//! Task 10 Credit / Inventory Lombard tests: accounting identities, LTV and
//! house budget, collateral blocking everywhere, interest accrual/catch-up,
//! margin call/grace/cure, liquidation prints/refund/bad debt, Net Worth and
//! League hooks, and bot limits.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "credit_flow/support.rs"]
mod support;

#[path = "credit_flow/loan_accounting.rs"]
mod loan_accounting;

#[path = "credit_flow/accrual_and_margin.rs"]
mod accrual_and_margin;

#[path = "credit_flow/collateral_paths.rs"]
mod collateral_paths;
