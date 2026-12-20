//! Lot House: unified lots for Bundle Buy-Now, Collector Auctions and
//! Liquidation lots with escrow, bids, anti-snipe, watchers and settlement.

mod auction_create;
mod bids;
mod create;
mod manage;
mod settle;
mod state;
mod view_state;
mod views;

pub use create::{
    CONSIGNMENT_CONTACT_IRIS, CONSIGNMENT_CONTACT_MIRA, CONSIGNMENT_PERK_IRIS,
    CONSIGNMENT_PERK_MIRA, LIQUIDATION_BID_PERK, LIQUIDATION_CONTACT, LIQUIDATION_PREVIEW_PERK,
    SMALL_LIQUIDATION_POSITIONS,
};
pub use state::{
    BundlePreview, CreateAuctionRequest, CreateBundleRequest, CreateLiquidationRequest, Lot,
    LotAllocation, LotBid, LotBidStatus, LotItem, LotKind, LotSettlement, LotStatus, LotsState,
};
pub use view_state::{LotFilter, LotItemView, LotView, MyBidView};

pub use crate::venues::StackLine;
