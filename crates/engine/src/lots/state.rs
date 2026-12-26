//! Unified Lot House data model: Bundle Buy-Now, Collector Auctions and
//! Liquidation lots.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{LockKind, LockScope};
use serde::{Deserialize, Serialize};

use crate::venues::StackLine;

/// Lot kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LotKind {
    /// Public bundle buy-now lot.
    BundleBuyNow,
    /// Consignment collector auction.
    CollectorAuction,
    /// Liquidation lot created from failed firm inventory.
    Liquidation,
}

impl LotKind {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BundleBuyNow => "bundle_buy_now",
            Self::CollectorAuction => "collector_auction",
            Self::Liquidation => "liquidation",
        }
    }

    /// Tape/pedigree venue for settled sales.
    #[must_use]
    pub const fn venue(self) -> domain::enums::Venue {
        match self {
            Self::BundleBuyNow => domain::enums::Venue::Bundle,
            Self::CollectorAuction => domain::enums::Venue::Auction,
            Self::Liquidation => domain::enums::Venue::Liquidation,
        }
    }

    /// Source label written on acquired items.
    #[must_use]
    pub const fn source_label(self) -> &'static str {
        match self {
            Self::BundleBuyNow => "bundle",
            Self::CollectorAuction => "auction",
            Self::Liquidation => "liquidation",
        }
    }
}

/// Lot lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LotStatus {
    /// Open and actionable.
    Live,
    /// Sold and settled.
    Settled,
    /// Expired/unsold with no sale.
    Unsold,
    /// Cancelled before sale.
    Cancelled,
}

impl LotStatus {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Settled => "settled",
            Self::Unsold => "unsold",
            Self::Cancelled => "cancelled",
        }
    }
}

/// One escrowed lot position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotItem {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units (1 for unique instances).
    pub qty: u64,
    /// Original stack cost basis (preserved on returns).
    #[serde(default)]
    pub cost_basis_cents: i64,
    /// Preserved provenance origin source for stack positions.
    #[serde(default)]
    pub origin_source: String,
    /// Promo-purchase marker preserved on lot returns.
    #[serde(default)]
    pub promo_purchase: bool,
    /// Trade-lock expiry preserved for escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock_at_ms: Option<i64>,
    /// Trade-lock kind preserved for escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_kind: Option<LockKind>,
    /// Trade-lock platform scope preserved for escrow returns (`Both` legacy
    /// default omitted on serialize to preserve snapshot bytes).
    #[serde(default, skip_serializing_if = "LockScope::is_both")]
    pub lock_scope: LockScope,
    /// Current acquisition source label preserved for escrow returns.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Locker assignment preserved for escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locker_id: Option<String>,
    /// Credit collateral marker preserved for escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collateral_id: Option<String>,
    /// Original acquisition timestamp preserved for escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquired_at_ms: Option<i64>,
}

/// Bid lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LotBidStatus {
    /// Currently highest bid.
    Active,
    /// Outbid and refunded.
    Outbid,
    /// Winning bid consumed at settlement.
    Won,
    /// Refunded without winning (reserve not met or buy-now).
    Refunded,
}

impl LotBidStatus {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Outbid => "outbid",
            Self::Won => "won",
            Self::Refunded => "refunded",
        }
    }
}

/// One bid on an auction/liquidation lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotBid {
    /// Bid id (`bid_000001`).
    pub id: String,
    /// Bidder profile/actor id.
    pub bidder_id: String,
    /// Bid amount in Vault cents.
    pub amount_cents: i64,
    /// Bid game time.
    pub at_ms: i64,
    /// Bid status.
    pub status: LotBidStatus,
}

/// One allocated line in a lot settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotAllocation {
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units.
    pub qty: u64,
    /// Allocated sale price in cents (sums to the hammer/price).
    pub price_cents: i64,
}

/// Settlement record for a sold lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotSettlement {
    /// Lot id.
    pub lot_id: String,
    /// Buyer id.
    pub buyer_id: String,
    /// Seller/owner id.
    pub seller_id: String,
    /// Hammer / buy-now price in cents.
    pub hammer_cents: i64,
    /// Commission in cents.
    pub commission_cents: i64,
    /// Seller proceeds in cents.
    pub seller_proceeds_cents: i64,
    /// Listing fee paid at creation (non-refundable).
    pub listing_fee_cents: i64,
    /// Per-item allocations.
    pub allocations: Vec<LotAllocation>,
    /// Public tape print ids.
    pub tape_ids: Vec<u64>,
    /// Resolved public buyer label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_label: Option<String>,
    /// Resolved public seller label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seller_label: Option<String>,
    /// Signed Vault Balance change for the buyer (negative hammer paid).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the seller (positive net proceeds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seller_balance_delta_cents: Option<i64>,
    /// Settlement game time.
    pub at_ms: i64,
}

/// One unified lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lot {
    /// Stable lot id (`lot_000001`).
    pub id: String,
    /// Kind.
    pub kind: LotKind,
    /// Status.
    pub status: LotStatus,
    /// Owner actor id (escrow source/seller).
    pub owner_id: String,
    /// Owner profile id when the seller is a local profile.
    #[serde(default)]
    pub owner_profile_id: Option<String>,
    /// Title (required for auctions/liquidations, optional for bundles).
    #[serde(default)]
    pub title: String,
    /// Plain-text description.
    #[serde(default)]
    pub description: String,
    /// Escrowed contents.
    pub items: Vec<LotItem>,
    /// Bundle whole-lot price in cents (also current price for bundles).
    #[serde(default)]
    pub price_cents: Option<i64>,
    /// Auction/liquidation start price in cents.
    pub start_price_cents: i64,
    /// Optional reserve price in cents.
    #[serde(default)]
    pub reserve_price_cents: Option<i64>,
    /// Optional buy-now price in cents.
    #[serde(default)]
    pub buy_now_cents: Option<i64>,
    /// Current price / minimum next bid reference in cents.
    pub current_price_cents: i64,
    /// Minimum bid increment at current price (cents).
    pub min_increment_cents: i64,
    /// Highest bid id.
    #[serde(default)]
    pub highest_bid_id: Option<String>,
    /// Highest bidder id.
    #[serde(default)]
    pub highest_bidder_id: Option<String>,
    /// Highest bid cents.
    #[serde(default)]
    pub highest_bid_cents: Option<i64>,
    /// Creation game time.
    pub created_at_ms: i64,
    /// End game time.
    pub end_at_ms: i64,
    /// Anti-snipe extensions applied.
    #[serde(default)]
    pub extensions: u8,
    /// Bids oldest first.
    #[serde(default)]
    pub bids: Vec<LotBid>,
    /// Profiles watching this lot.
    #[serde(default)]
    pub watchers: BTreeSet<String>,
    /// Listing fee charged (auctions).
    #[serde(default)]
    pub listing_fee_cents: i64,
    /// Source metadata (`liquidation:<firm>` etc).
    #[serde(default)]
    pub source: String,
    /// Cancellation/unsold reason.
    #[serde(default)]
    pub reason: Option<String>,
    /// Settlement details when sold.
    #[serde(default)]
    pub settlement: Option<LotSettlement>,
    /// Settled/unsold/cancelled game time.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
}

impl Lot {
    /// Whether the lot is live.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.status == LotStatus::Live
    }

    /// Number of item positions.
    #[must_use]
    pub fn position_count(&self) -> usize {
        self.items.len()
    }
}

/// Preview response for a bundle lot request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundlePreview {
    /// Sum of FVM of all positions.
    pub fvm_total_cents: i64,
    /// Suggested whole-lot price (`FVM × discount bps`).
    pub suggested_price_cents: i64,
    /// Discount bps used for suggestion.
    pub suggested_discount_bps: i64,
    /// Number of positions.
    pub item_count: usize,
    /// Total units.
    pub unit_count: u64,
    /// Computed duration in game ms.
    pub duration_ms: i64,
    /// Warning when the requested price deviates strongly from FVM.
    #[serde(default)]
    pub price_warning: Option<String>,
}

/// Bundle lot request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateBundleRequest {
    /// Unique instances to include.
    #[serde(default)]
    pub instances: Vec<String>,
    /// Stack lines to include.
    #[serde(default)]
    pub stacks: Vec<StackLine>,
    /// Whole-lot price in cents.
    #[serde(default)]
    pub price_cents: i64,
    /// Duration in game days (1–14).
    #[serde(default)]
    pub duration_days: u64,
    /// Optional title.
    #[serde(default)]
    pub title: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
}

/// Collector auction consignment request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateAuctionRequest {
    /// Title (plain text, max 80 chars).
    #[serde(default)]
    pub title: String,
    /// Description (plain text, max 400 chars).
    #[serde(default)]
    pub description: String,
    /// Unique instances to consign.
    #[serde(default)]
    pub instances: Vec<String>,
    /// Stack lines to consign.
    #[serde(default)]
    pub stacks: Vec<StackLine>,
    /// Starting price in cents.
    #[serde(default)]
    pub start_price_cents: i64,
    /// Optional reserve price.
    #[serde(default)]
    pub reserve_price_cents: Option<i64>,
    /// Optional buy-now price.
    #[serde(default)]
    pub buy_now_cents: Option<i64>,
    /// Duration in game ms (one of config auction durations).
    #[serde(default)]
    pub duration_ms: i64,
}

/// Liquidation lot creation request (Task 11 hook).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateLiquidationRequest {
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Unique instances to liquidate.
    #[serde(default)]
    pub instances: Vec<String>,
    /// Stack lines to liquidate.
    #[serde(default)]
    pub stacks: Vec<StackLine>,
    /// Starting price in cents.
    #[serde(default)]
    pub start_price_cents: i64,
    /// Optional reserve price.
    #[serde(default)]
    pub reserve_price_cents: Option<i64>,
    /// Optional buy-now price.
    #[serde(default)]
    pub buy_now_cents: Option<i64>,
    /// Duration in game ms.
    #[serde(default)]
    pub duration_ms: i64,
    /// Source firm/label.
    #[serde(default)]
    pub source: String,
}

/// Lot House subsystem state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LotsState {
    /// Lots by id.
    #[serde(default)]
    pub lots: BTreeMap<String, Lot>,
    /// Next lot serial.
    #[serde(default = "one")]
    pub next_lot_serial: u64,
    /// Next bid serial.
    #[serde(default = "one")]
    pub next_bid_serial: u64,
    /// Last processed venues tick index.
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    /// Lots already notified as ending soon (idempotency keys).
    #[serde(default)]
    pub ending_notified: BTreeSet<String>,
}

pub use super::view_state::{LotFilter, LotItemView, LotView, MyBidView};

const fn one() -> u64 {
    1
}
