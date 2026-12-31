//! P1-2 / H-1 snapshot persistence efficiency tests: serialization off the
//! world lock, coalesced tick cadence, stale-save safety, retries/readiness,
//! shutdown drain, snapshot parity/size and concurrent request/tick stress.

#![allow(
    clippy::items_after_statements,
    clippy::similar_names,
    clippy::too_many_lines
)]

mod common;

#[path = "api_persistence_efficiency/support.rs"]
mod support;

#[path = "api_persistence_efficiency/tick_persist.rs"]
mod tick_persist;

#[path = "api_persistence_efficiency/mutations_and_recovery.rs"]
mod mutations_and_recovery;
