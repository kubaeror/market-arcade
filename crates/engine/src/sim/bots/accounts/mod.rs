//! Isolated per-firm agent accounts, canonical firm actor resolver, bounded
//! alias indexes and compact former-agent archives.
//!
//! Every registered simulation firm owns a unique canonical actor id
//! (`bot_<firm_id>`, analysts `bot_analyst_<firm_id>`) and its own venue
//! wallets/inventory/orders. Generic legacy venue seed actors
//! (`bot_collector`, `bot_flipper`, `bot_whale`, `bot_sniper`) stay standalone
//! participants and are never aliases of a firm.

mod aliases;
mod indexes;
mod queries;
mod types;

pub(crate) use aliases::{canonical_actor_id, firm_prefix_alias};
pub(super) use aliases::{firm_profile_from_bot, firm_profile_from_former};
pub use types::{AgentAccount, AgentStatus, FormerAgent, FrozenAgentMarker, PendingReplenish};

#[cfg(test)]
use crate::world::World;

#[cfg(test)]
mod tests;
