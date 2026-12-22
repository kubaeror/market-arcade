//! Deterministic partner/desk inventory and finite-account seeding.
//!
//! Constant pools and data tables live in `data`; shared hashing/catalog
//! helpers live in `util`; each deterministic seeder has its own logic module
//! (`secondary`, `desk`, `partner`). This facade re-exports the public entry
//! points used by world initialization and tests.

mod data;
mod desk;
mod partner;
mod secondary;
mod util;

pub use desk::{backfill_trade_desk_assortment, ensure_trade_desk_assortment};
pub use partner::ensure_partner_bot_assortment;
pub use secondary::seed_secondary_venues;
