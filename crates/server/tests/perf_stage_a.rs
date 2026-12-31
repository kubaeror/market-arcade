//! Stage A performance benchmark (ignored by default). Run in release mode:
//!
//! ```sh
//! cargo test --release --locked -p server --test perf_stage_a -- --ignored --nocapture
//! ```
//!
//! Uses the full repository `data/` catalog/content with seed 730 (config
//! population enabled = 1000 active agents), a Standard profile with an active
//! session, 900 single ticks, tick latency percentiles/trend and snapshot
//! sizes/timings at ~100 and ~900 ticks.

#[path = "perf_stage_a/support.rs"]
mod support;

#[path = "perf_stage_a/tick_stage.rs"]
mod tick_stage;

#[path = "perf_stage_a/scheduler_accounting.rs"]
mod scheduler_accounting;

#[path = "perf_stage_a/vault_profile.rs"]
mod vault_profile;

#[path = "perf_stage_a/market_audit.rs"]
mod market_audit;

#[path = "perf_stage_a/clean_audit.rs"]
mod clean_audit;
