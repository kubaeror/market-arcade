//! Inventory state and helpers: unique skin instances, stackable items,
//! ownership, escrow markers and trade locks.
//!
//! This module is a thin facade over focused submodules: serializable state
//! (`state`), transient owner/SKU index maintenance (`owner_index`), minting
//! and stack returns (`mint`) and ownership queries/cash helpers
//! (`ownership`). Lockers, sell planning, valuation views and watchlist
//! support live in their dedicated sibling modules.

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
