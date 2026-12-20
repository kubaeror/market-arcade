//! Offline Report: bounded per-profile summary of what happened during an
//! offline catch-up (balances, P&L, fills, expiries, alerts, news, regimes,
//! liquidations, quiet leaks and locker/armory events).

mod report;
mod types;

pub use types::*;
