//! Phase MM-3 deeper finite-capital bot behavior tests: attribute-aware
//! sniper trading/relisting, specialist capsule/sticker/charm/agent/
//! collectible opening and trading, collector/whale targeted demand,
//! full-catalog bounded performance/determinism/restart, and anti-abuse.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "bots_deep/support.rs"]
mod support;

#[path = "bots_deep/sniper_trading.rs"]
mod sniper_trading;

#[path = "bots_deep/specialist_trading.rs"]
mod specialist_trading;

#[path = "bots_deep/collector_demand.rs"]
mod collector_demand;

#[path = "bots_deep/container_collateral.rs"]
mod container_collateral;

#[path = "bots_deep/promo_caps_and_bounds.rs"]
mod promo_caps_and_bounds;
