//! Process-local, snapshot-excluded caches for hot pure read paths.
//!
//! None of these caches affect persisted state, equality or clone semantics:
//! entries are keyed by every input that determines their value and are
//! dropped on `World` clone so trial/rollback worlds never observe shared
//! mutable cache state.

mod keys;
mod market;
mod registry;
#[cfg(test)]
mod tests;
mod valuation;

pub(crate) use registry::TransientCaches;
pub(crate) use valuation::EventShockCache;
