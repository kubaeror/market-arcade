//! Live per-agent accounting projection (Task T12).
//!
//! [`AgentFinancials`] is computed on demand from canonical wallets, escrow
//! ledgers, inventory marks, credit debt and tracked PnL/fee aggregates. The
//! projection is updated immediately on wallet/inventory settlement mutations
//! via [`World::refresh_agent_accounting`] so leaderboard, rival and public
//! profile views never wait for the periodic 72-tick maintenance pass.

mod indexes;
mod projections;
#[cfg(test)]
mod tests;

#[cfg(doc)]
use crate::world::World;

pub use projections::{AgentFinancials, agent_risk_budget, refresh_agent_accounting};

pub(crate) use indexes::AccountingIndexCache;
pub(crate) use projections::AccountingValuationMemo;
