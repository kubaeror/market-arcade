//! Promo record limits and the public promo view type.

use serde::{Deserialize, Serialize};

use crate::vault::state::Promo;

/// Maximum promo records retained (active + bounded recent history).
pub const MAX_PROMO_RECORDS: usize = 128;

/// Public promo view returned by Vault read endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromoView {
    /// Promo id.
    pub id: String,
    /// Kind (`clearance`, `scheduled`, or a hero campaign template kind).
    pub kind: String,
    /// Target SKU.
    pub sku: String,
    /// Discount relative to reference in bps.
    pub discount_bps: u64,
    /// Total units available under the promo.
    pub qty_limit: u64,
    /// Units already sold.
    pub qty_sold: u64,
    /// Remaining promo units.
    pub remaining_qty: u64,
    /// Start game time in ms.
    pub start_at_ms: i64,
    /// End game time in ms.
    pub end_at_ms: i64,
    /// Whether the promo is active at the current world time.
    pub active: bool,
    /// Owning hero campaign id, when this promo belongs to a campaign.
    #[serde(default)]
    pub campaign_id: Option<String>,
    /// Owning hero campaign kind, when applicable.
    #[serde(default)]
    pub campaign_kind: Option<String>,
}

impl PromoView {
    /// Builds a view evaluated at `now_ms`.
    #[must_use]
    pub fn from_promo(promo: &Promo, now_ms: i64) -> Self {
        Self {
            id: promo.id.clone(),
            kind: promo.kind.clone(),
            sku: promo.sku.clone(),
            discount_bps: promo.discount_bps,
            qty_limit: promo.qty_limit,
            qty_sold: promo.qty_sold,
            remaining_qty: promo.remaining(),
            start_at_ms: promo.start_at_ms,
            end_at_ms: promo.end_at_ms,
            active: promo.is_active(now_ms),
            campaign_id: promo.campaign_id.clone(),
            campaign_kind: promo.campaign_kind.clone(),
        }
    }

    /// Builds a view evaluated at `now_ms`.
    #[must_use]
    pub fn at(promo: &Promo, now_ms: i64) -> Self {
        Self::from_promo(promo, now_ms)
    }
}
