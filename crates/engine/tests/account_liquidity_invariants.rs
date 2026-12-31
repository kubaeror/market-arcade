//! Task T37 cross-venue invariants, anti-arbitrage guards and account-owned
//! liquidity property harness.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "account_liquidity_invariants/support.rs"]
mod support;

#[path = "account_liquidity_invariants/registry_and_derived_books.rs"]
mod registry_and_derived_books;

#[path = "account_liquidity_invariants/promo_caps_and_settlements.rs"]
mod promo_caps_and_settlements;

#[path = "account_liquidity_invariants/randomized_harness.rs"]
mod randomized_harness;
