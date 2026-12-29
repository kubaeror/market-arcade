//! VAULT730 deterministic game engine.
//!
//! The engine owns the world: state, clock, economy rules, market matching,
//! VAULT730 storefront, inventory, bots, events and progression. It is a pure
//! crate — no HTTP, no database, no external I/O — so the whole simulation is
//! reproducible from `(seed, commands)`.
//!
//! Every state change goes through a pure engine operation that returns a
//! structured result; the server never mutates state directly. The snapshot
//! carries profiles, the single active session, virtual clock and offline
//! catch-up, contact catalogue, append-only ledger, operator codes and
//! subsystem states (with serde defaults for older snapshots).

pub mod auto_buy;
pub mod catalog_index;
pub mod chunked_vec;
pub mod codes;
pub mod contacts;
pub mod cow;
pub(crate) mod transient_cache;
pub use cow::CowSlotIdentity;
pub mod credit;
pub mod economy;
pub mod error;
pub mod event_log;
pub mod exchange;
pub mod games;
pub mod idempotency;
pub mod instruments;
pub mod invariants;
pub mod inventory;
pub mod items;
pub mod ledger;
pub mod lots;
pub mod market;
pub mod market_events;
pub mod mib;
pub mod office;
pub mod predictions;
pub mod profile;
pub mod profile_preferences;
pub mod progression;
pub mod quiet;
pub mod realism;
pub mod scenario;
pub mod sim;
pub mod subsystems;
pub mod tape;
mod tick_checkpoint;
pub mod trade_journal;
pub(crate) mod util;
pub mod valuation;
mod valuation_fvm;
pub mod vault;
pub mod venues;
pub mod venues_alloc;
pub mod wanted;
pub mod world;
pub mod world_events;

pub use codes::{Code, CodeRedeemOutcome, NewCode};
pub use error::{EngineErrorInfo, WorldError};
pub use inventory::{
    InventoryState, ItemInstance, ItemStack, StackLot, StackMintSpec, SupplyLedger,
    SupplyOwnerBucket,
};
pub use ledger::{LedgerEntry, LedgerKind};
pub use profile::{Avatar, Balances, Profile, compute_net_worth_basic};
pub use world::{
    ActiveSession, CatchupRecord, CatchupSummary, SessionEnded, SessionStart, TickSummary, World,
    WorldRules, initialize_new_world,
};
