//! Inventory state and helpers: unique skin instances, stackable items,
//! ownership, escrow markers and trade locks.
//!
//! This module is a thin facade over focused submodules: serializable state
//! (`state`), transient owner/SKU index maintenance (`owner_index`), minting
//! and stack returns (`mint`) and ownership queries/cash helpers
//! (`ownership`). Lockers, sell planning, valuation views and watchlist
//! support live in their dedicated sibling modules.

use std::sync::atomic::{AtomicU64, Ordering};

mod mint;
mod owner_index;
mod ownership;
mod state;

mod consolidation;
pub mod lockers;
pub mod queries;
mod sell;
pub mod supply_ledger;
pub mod watchlist;

pub(crate) use mint::StackInsertUndo;
pub use mint::StackMintSpec;
pub use supply_ledger::{
    LazyHouseIssuance, SUPPLY_LEDGER_VERSION, SkuSupply, SkuSupplyFloatView, SupplyLedger,
    SupplyLedgerError, SupplyLedgerSummary, SupplyOwnerBucket, SupplyReconcileReport,
    UniqueInstanceRecord, UniqueInstanceStatus,
};

pub use lockers::{
    ApplyAutoFileResult, AutoFileConditions, AutoFileMove, AutoFileRule, AutoFileRuleInput,
    AutoFileRuleUpdate, DeleteLockerResult, MoveInventoryRequest, MoveInventoryResult,
    StackMoveRequest,
};
pub use queries::{
    InventoryInstanceView, InventorySnapshot, InventoryStackView, LockerSummaryView,
};
pub use sell::{SellPlan, StackTake};
pub use state::{AppliedSticker, InventoryState, ItemInstance, ItemStack, StackLot};
pub use watchlist::WatchlistToggleResult;

static FULL_INVENTORY_ROLLBACK_CLONES: AtomicU64 = AtomicU64::new(0);

/// Deterministic counter of full-inventory rollback clone calls. Supply-chain
/// rollback paths use targeted undo records and keep this at zero.
#[must_use]
pub fn full_inventory_rollback_clone_count() -> u64 {
    FULL_INVENTORY_ROLLBACK_CLONES.load(Ordering::Relaxed)
}

/// Resets [`full_inventory_rollback_clone_count`] (test/diagnostic use only).
pub fn reset_full_inventory_rollback_clone_count() {
    FULL_INVENTORY_ROLLBACK_CLONES.store(0, Ordering::Relaxed);
}

/// Legacy full-inventory rollback clone helper, counted for regression tests;
/// new rollback paths must use targeted undo records instead.
#[allow(dead_code)]
pub(crate) fn clone_inventory_for_rollback(inventory: &InventoryState) -> InventoryState {
    FULL_INVENTORY_ROLLBACK_CLONES.fetch_add(1, Ordering::Relaxed);
    inventory.clone()
}
