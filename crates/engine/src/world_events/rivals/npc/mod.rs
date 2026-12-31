//! NPC-vs-NPC competition and rivalry model (T53).
//!
//! Derived strictly from real public activity: recent Global Tape fills and
//! open/derived quotes attributed to active agent accounts. Stats are bounded,
//! persisted for T31/T32/T56/T60, archived when a firm retires/bankrupts, and
//! drive bounded reputation, order-flow (spread) and partner-priority effects.

mod effects;
mod stats;
#[cfg(test)]
mod tests;

pub(crate) use stats::RivalryTapeCache;
