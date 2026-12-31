//! Task T15: config-gated credit insurance/guarantee pool, premium/claim
//! lifecycle, insolvency bounds and defaulted-collateral lot auction reuse.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "credit_insurance/support.rs"]
mod support;

#[path = "credit_insurance/policy_lifecycle.rs"]
mod policy_lifecycle;

#[path = "credit_insurance/default_auctions.rs"]
mod default_auctions;
