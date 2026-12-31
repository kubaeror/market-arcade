//! Task T33 config-gated syndicates/factions, inter-faction flow, seasonal
//! narrative arcs and legacy hall read models.
//!
//! Everything here is deterministic metadata derived from persisted seed,
//! game time, active firm metadata and the real public tape/archives. Factions
//! never own a shared account or pooled balance: each member keeps its own
//! isolated ledger account. When `simulation.narratives_enabled` is false no
//! state is read/mutated and read models stay empty.

mod arcs;
mod state;
#[cfg(test)]
mod tests;
mod views;
