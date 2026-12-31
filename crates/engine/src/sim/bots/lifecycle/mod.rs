//! Bounded, deterministic, conserved agent lifecycle (Task T29).
//!
//! Births/replenishment, retirements, bankruptcies and spin-offs are driven
//! exclusively by persisted state, world seed and the T28a
//! `SimulationPopulationConfig` cadences/caps (no wall clock or OS RNG).
//! Every transition keeps the T11/T41a ledgers conserved: births use tracked
//! `ExternalFundingKind::EntrantCapital` via the standard registration path,
//! spin-offs transfer existing cash/inventory with explicit ledger legs and
//! retire/bankrupt release or settle every open obligation before moving the
//! firm into the bounded compact `FormerAgent` archive.

mod archive;
mod birth;
mod identity;
mod replenish;
mod settle;
mod split;
mod tick;
mod transitions;

#[cfg(test)]
use identity::fnv1a;

#[cfg(test)]
mod tests;
