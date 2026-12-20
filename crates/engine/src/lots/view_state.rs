//! Lot House view and filter state types.

use serde::{Deserialize, Serialize};

use super::state::{LotBid, LotBidStatus, LotKind, LotSettlement, LotStatus};

/// Lot item view (with FVM estimate when preview is visible).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotItemView {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units.
    pub qty: u64,
    /// Estimated FVM in cents.
    pub fvm_cents: i64,
}

/// Lot view with liquidation preview gating and viewer watcher flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotView {
    /// Lot id.
    pub id: String,
    /// Kind.
    pub kind: LotKind,
    /// Status.
    pub status: LotStatus,
    /// Owner actor id.
    pub owner_id: String,
    /// Owner profile id when known.
    #[serde(default)]
    pub owner_profile_id: Option<String>,
    /// Title.
    pub title: String,
    /// Description.
    pub description: String,
    /// Position count (always visible).
    pub item_count: usize,
    /// Unit count (always visible).
    pub unit_count: u64,
    /// Contents (empty + `preview_locked`) when liquidation preview is gated.
    pub items: Vec<LotItemView>,
    /// Whether preview contents are hidden by Elias trust.
    pub preview_locked: bool,
    /// Required Elias trust for preview (liquidation only).
    #[serde(default)]
    pub preview_requires_trust: Option<u8>,
    /// Required Elias trust to bid/buy this liquidation lot.
    #[serde(default)]
    pub bid_requires_trust: Option<u8>,
    /// Whether the viewer can preview contents.
    pub can_preview: bool,
    /// Bundle price.
    #[serde(default)]
    pub price_cents: Option<i64>,
    /// Start price.
    pub start_price_cents: i64,
    /// Reserve price (only visible when viewer can preview; otherwise null).
    #[serde(default)]
    pub reserve_price_cents: Option<i64>,
    /// Buy-now price.
    #[serde(default)]
    pub buy_now_cents: Option<i64>,
    /// Current price / highest bid / asking price.
    pub current_price_cents: i64,
    /// Minimum increment.
    pub min_increment_cents: i64,
    /// Minimum next bid (auction/liquidation).
    #[serde(default)]
    pub min_next_bid_cents: Option<i64>,
    /// Highest bidder id (public).
    #[serde(default)]
    pub highest_bidder_id: Option<String>,
    /// Highest bid cents.
    #[serde(default)]
    pub highest_bid_cents: Option<i64>,
    /// Creation time.
    pub created_at_ms: i64,
    /// End time.
    pub end_at_ms: i64,
    /// Anti-snipe extensions.
    pub extensions: u8,
    /// Bid count.
    pub bid_count: usize,
    /// Bid history (included on detail when `include_bids`).
    #[serde(default)]
    pub bids: Vec<LotBid>,
    /// Watcher count.
    pub watcher_count: usize,
    /// Whether the viewer watches this lot.
    pub watching: bool,
    /// Listing fee.
    pub listing_fee_cents: i64,
    /// Source label.
    pub source: String,
    /// Reason when closed.
    #[serde(default)]
    pub reason: Option<String>,
    /// Settlement record when sold.
    #[serde(default)]
    pub settlement: Option<LotSettlement>,
    /// Closed timestamp.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
}

/// One bid row for "My bids".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyBidView {
    /// Lot id.
    pub lot_id: String,
    /// Bid id.
    pub bid_id: String,
    /// Bid amount.
    pub amount_cents: i64,
    /// Bid status.
    pub status: LotBidStatus,
    /// Bid time.
    pub at_ms: i64,
    /// Lot kind.
    pub kind: LotKind,
    /// Lot title.
    pub title: String,
    /// Lot status.
    pub lot_status: LotStatus,
    /// Current price.
    pub current_price_cents: i64,
    /// Lot end time.
    pub end_at_ms: i64,
}

/// Lots query filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LotFilter {
    /// Kind key (`bundle_buy_now`, `collector_auction`, `liquidation`) or
    /// short aliases.
    pub kind: Option<String>,
    /// Status key.
    pub status: Option<String>,
    /// Owner profile id.
    pub owner: Option<String>,
    /// Only lots watched by the viewer.
    pub watching: bool,
    /// Title/description/sku text query (lowercase).
    pub search: Option<String>,
}
