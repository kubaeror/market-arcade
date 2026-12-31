//! `SupplyLedger` core invariants, mint hooks, hydration reconciliation and
//! u32 virtual offer slot IDs (Task T41a).

#![allow(clippy::too_many_lines)]

mod common;

#[path = "supply_ledger_core/support.rs"]
mod support;

#[path = "supply_ledger_core/ledger_invariants.rs"]
mod ledger_invariants;

#[path = "supply_ledger_core/baselines_and_flows.rs"]
mod baselines_and_flows;

#[path = "supply_ledger_core/hydration_and_slots.rs"]
mod hydration_and_slots;
