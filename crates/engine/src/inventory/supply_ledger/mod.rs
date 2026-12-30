//! Conserved world-wide item supply ledger (Task T41a).
//!
//! Distinct from [`crate::vault::supply`] (which models `PriceBook` supply
//! tiers). This ledger tracks sparse per-SKU unit accounting:
//!
//! ```text
//! minted_units - burned_units = live_units
//! player_units + agent_units + house_units + venue_units = live_units
//! ```
//!
//! Owner buckets partition live units by economic owner. Escrow, trade locks
//! and collateral markers are *subsets* of an owner bucket and are never added
//! as separate buckets, so they cannot double-count supply. Unique concrete
//! instances are registered globally by instance id (live and burned
//! tombstones) and are a subset (`unique_units`) of live units.
//!
//! T41a establishes the ledger core, central mint hooks and hydration
//! reconciliation. Task T41b completes Vault/house lazy materialization,
//! venue/item mint/burn/transfer wiring, storage coverage and real float/
//! supply read models derived from this ledger.

mod ops;
mod projections;
mod reconcile;
mod state;
mod validate;
mod world_scan;

#[cfg(test)]
use projections::SelectedSkuHasher;

#[allow(unused_imports)]
pub(crate) use ops::SupplyLedgerOverlay;
pub use projections::{SkuSupplyFloatView, SupplyLedgerSummary};
pub use reconcile::SupplyReconcileReport;
pub use state::{
    LAZY_HOUSE_BASELINE_VERSION, LazyHouseIssuance, SUPPLY_LEDGER_VERSION, SkuSupply, SupplyLedger,
    SupplyLedgerError, SupplyOwnerBucket, UniqueInstanceRecord, UniqueInstanceStatus,
};

#[cfg(test)]
#[path = "tests.rs"]
mod overlay_tests;
