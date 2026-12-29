//! Wanted Board data model.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::cow::CowSlotIdentity;
use crate::venues::StackLine;

/// Matching criteria for a Wanted Board ad.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedCriteria {
    /// Exact SKU id.
    #[serde(default)]
    pub sku: Option<String>,
    /// Base item id (matches every wear/edition variant).
    #[serde(default)]
    pub base_id: Option<String>,
    /// Wear code.
    #[serde(default)]
    pub wear: Option<String>,
    /// Edition code.
    #[serde(default)]
    pub edition: Option<String>,
    /// Inclusive minimum float in micro-units.
    #[serde(default)]
    pub float_min_micro: Option<i64>,
    /// Inclusive maximum float in micro-units.
    #[serde(default)]
    pub float_max_micro: Option<i64>,
    /// Exact pattern tier.
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Minimum number of applied stickers.
    #[serde(default)]
    pub min_stickers: Option<u8>,
    /// Require at least one applied sticker with this SKU.
    #[serde(default)]
    pub required_sticker_sku: Option<String>,
    /// Only certified (Curator) instances.
    #[serde(default)]
    pub certified_only: bool,
    /// Only instances featured in Gazette/newsroom.
    #[serde(default)]
    pub featured_only: bool,
    /// Only sticker-crafted instances.
    #[serde(default)]
    pub crafted_only: bool,
}

impl WantedCriteria {
    /// Whether any criterion only unique instances can satisfy.
    #[must_use]
    pub fn requires_unique(&self) -> bool {
        self.wear.is_some()
            || self.edition.is_some()
            || self.float_min_micro.is_some()
            || self.float_max_micro.is_some()
            || self.pattern_tier.is_some()
            || self.min_stickers.is_some()
            || self.required_sticker_sku.is_some()
            || self.certified_only
            || self.featured_only
            || self.crafted_only
    }
}

/// Wanted ad lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WantedStatus {
    /// Open for fulfillment.
    Open,
    /// Fully filled.
    Filled,
    /// Cancelled by the poster.
    Cancelled,
    /// Expired unpaid remainder refunded.
    Expired,
}

impl WantedStatus {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Filled => "filled",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
        }
    }
}

/// One recorded fulfillment of a Wanted ad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedFill {
    /// Fill id (`wfill_000001`).
    pub id: String,
    /// Seller profile/actor id.
    pub seller_id: String,
    /// Units delivered.
    pub qty: u64,
    /// Total paid from escrow in cents.
    pub total_cents: i64,
    /// Unique instances delivered.
    #[serde(default)]
    pub instance_ids: Vec<String>,
    /// Stack lines delivered.
    #[serde(default)]
    pub stacks: Vec<StackLine>,
    /// Fill game time.
    pub at_ms: i64,
}

/// One Wanted Board ad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedAd {
    /// Stable ad id (`wanted_000001`).
    pub id: String,
    /// Poster profile or actor id (buyer).
    pub poster_id: String,
    /// Poster kind (`profile`, `contact`, `bot`).
    pub poster_kind: String,
    /// Poster profile id when the poster is a local profile.
    #[serde(default)]
    pub poster_profile_id: Option<String>,
    /// Short ad title/message.
    #[serde(default)]
    pub title: String,
    /// Matching criteria.
    pub criteria: WantedCriteria,
    /// Units requested at creation.
    pub quantity: u64,
    /// Units still open.
    pub remaining: u64,
    /// Units already filled.
    #[serde(default)]
    pub filled_units: u64,
    /// Price per unit in Vault Balance cents.
    pub price_per_unit_cents: i64,
    /// Whether partial fills are allowed.
    pub partial_fill: bool,
    /// Escrow still held for unfilled units in cents.
    pub escrow_remaining_cents: i64,
    /// Status.
    pub status: WantedStatus,
    /// Creation game time.
    pub created_at_ms: i64,
    /// Expiry game time.
    pub expires_at_ms: i64,
    /// Recorded fills.
    #[serde(default)]
    pub fills: Vec<WantedFill>,
}

/// Create-ad request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedAdRequest {
    /// Matching criteria.
    #[serde(default)]
    pub criteria: WantedCriteria,
    /// Units requested.
    #[serde(default)]
    pub quantity: u64,
    /// Price per unit in Vault Balance cents.
    #[serde(default)]
    pub price_per_unit_cents: i64,
    /// Whether partial fills are allowed.
    #[serde(default)]
    pub partial_fill: bool,
    /// Optional lifetime in game milliseconds (default 24 game hours).
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// Optional title/message.
    #[serde(default)]
    pub title: String,
}

/// Fulfill request from a seller's inventory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedFulfillRequest {
    /// Unique instance ids to deliver.
    #[serde(default)]
    pub instance_ids: Vec<String>,
    /// Stack lines to deliver (stack ids resolve to owned stacks of the SKU).
    #[serde(default)]
    pub stacks: Vec<StackLine>,
}

/// Fulfill result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedFulfillResult {
    /// Ad id.
    pub ad_id: String,
    /// Units delivered.
    pub qty: u64,
    /// Payout to seller in cents.
    pub payout_cents: i64,
    /// Seller commission in cents (0 in v1).
    pub commission_cents: i64,
    /// Realized P&L for the seller in cents.
    pub realized_pnl_cents: i64,
    /// Buyer poster id.
    pub buyer_id: String,
    /// Seller id.
    pub seller_id: String,
    /// Tape print ids.
    pub tape_ids: Vec<u64>,
    /// Remaining open units after this fill.
    pub remaining_units: u64,
    /// Ad status after fill.
    pub status: WantedStatus,
    /// Delivered instance ids.
    #[serde(default)]
    pub delivered_instance_ids: Vec<String>,
    /// Human-readable message.
    pub message: String,
    /// Resolved public label of the buyer (counterparty for the seller).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the seller from this fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the buyer/escrow side from this fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
}

/// One matching inventory candidate for an ad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedInventoryMatch {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units available to fulfill.
    pub qty: u64,
}

/// Public ad view with computed viewer match counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedAdView {
    /// Ad fields.
    #[serde(flatten)]
    pub ad: WantedAd,
    /// Resolved catalog display name for `criteria.sku` when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sku_display_name: Option<String>,
    /// Resolved catalog display name for `criteria.base_id` when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_display_name: Option<String>,
    /// Resolved catalog display name for `criteria.required_sticker_sku`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_sticker_display_name: Option<String>,
    /// Units in the viewer's inventory matching the criteria.
    pub match_units: u64,
    /// Whether the viewer can currently fulfill at least one unit.
    pub for_you: bool,
}

struct WantedSkuIndex {
    identity: CowSlotIdentity,
    by_sku: BTreeMap<String, Vec<String>>,
}

/// Transient SKU -> open automated ad ids cache. Ignored for snapshot and
/// equality semantics; refreshed lazily when the Wanted partition changes.
#[derive(Default)]
pub(crate) struct WantedSkuIndexCache {
    inner: Option<Arc<WantedSkuIndex>>,
}

impl Clone for WantedSkuIndexCache {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl PartialEq for WantedSkuIndexCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for WantedSkuIndexCache {}

impl fmt::Debug for WantedSkuIndexCache {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WantedSkuIndexCache")
    }
}

impl WantedSkuIndexCache {
    pub(crate) fn is_for(&self, identity: &CowSlotIdentity) -> bool {
        self.inner
            .as_deref()
            .is_some_and(|index| index.identity == *identity)
    }

    pub(crate) fn ids_for(&self, identity: &CowSlotIdentity, sku: &str) -> Option<&[String]> {
        let index = self.inner.as_deref()?;
        if index.identity != *identity {
            return None;
        }
        Some(index.by_sku.get(sku).map_or(&[][..], |ids| ids.as_slice()))
    }

    pub(crate) fn replace(
        &mut self,
        identity: CowSlotIdentity,
        by_sku: BTreeMap<String, Vec<String>>,
    ) {
        self.inner = Some(Arc::new(WantedSkuIndex { identity, by_sku }));
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WantedContentEpoch(u64);

impl PartialEq for WantedContentEpoch {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for WantedContentEpoch {}

impl WantedContentEpoch {
    pub(crate) fn bump(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }

    pub(crate) fn get(self) -> u64 {
        self.0
    }
}

/// Wanted Board subsystem state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WantedState {
    /// Ads by id.
    #[serde(default)]
    pub ads: BTreeMap<String, WantedAd>,
    /// Next ad serial.
    #[serde(default = "one")]
    pub next_ad_serial: u64,
    /// Next fill serial.
    #[serde(default = "one")]
    pub next_fill_serial: u64,
    /// Last processed venues tick index.
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    /// Transient content revision for accounting/index caches.
    #[serde(skip, default)]
    pub(crate) content_epoch: WantedContentEpoch,
}

const fn one() -> u64 {
    1
}
