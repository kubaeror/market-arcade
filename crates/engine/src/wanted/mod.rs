//! Wanted Board: buyer ads with criteria, Vault escrow, partial fills, expiry
//! and deterministic matching/fulfillment.

mod ads;
mod fulfill;
mod manage;
mod query;
mod state;

pub use ads::{instance_matches_criteria, sku_matches_criteria};
pub use query::{WantedFilter, stack_line};
pub(crate) use state::WantedSkuIndexCache;
pub use state::{
    WantedAd, WantedAdRequest, WantedAdView, WantedCriteria, WantedFill, WantedFulfillRequest,
    WantedFulfillResult, WantedInventoryMatch, WantedState, WantedStatus,
};

pub use crate::venues::StackLine;
