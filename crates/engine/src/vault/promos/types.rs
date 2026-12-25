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
    /// Effective units purchasable at this promo price at the evaluated time
    /// (`min(purchasable retail stock, remaining_qty)`). `None` when the promo
    /// is not active at the evaluated time; `Some(0)` means sold out at the
    /// promo price.
    #[serde(default)]
    pub promo_available_units: Option<u64>,
    /// Owning hero campaign id, when this promo belongs to a campaign.
    #[serde(default)]
    pub campaign_id: Option<String>,
    /// Owning hero campaign kind, when applicable.
    #[serde(default)]
    pub campaign_kind: Option<String>,
}

impl PromoView {
    /// Builds a view evaluated at `now_ms` with the SKU's current
    /// purchasable retail stock (`min(stock, remaining)` for active promos).
    #[must_use]
    pub fn from_promo(promo: &Promo, now_ms: i64, purchasable_stock_units: u64) -> Self {
        let active = promo.is_active(now_ms);
        let available = active.then(|| promo.remaining().min(purchasable_stock_units));
        Self::build(promo, now_ms, available)
    }

    /// Builds a view evaluated at `now_ms` from an already-resolved effective
    /// promo availability value.
    #[must_use]
    pub(crate) fn from_promo_effective(
        promo: &Promo,
        now_ms: i64,
        promo_available_units: Option<u64>,
    ) -> Self {
        let available = if promo.is_active(now_ms) {
            promo_available_units
        } else {
            None
        };
        Self::build(promo, now_ms, available)
    }

    fn build(promo: &Promo, now_ms: i64, promo_available_units: Option<u64>) -> Self {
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
            promo_available_units,
            campaign_id: promo.campaign_id.clone(),
            campaign_kind: promo.campaign_kind.clone(),
        }
    }

    /// Builds a view evaluated at `now_ms` with the SKU's current
    /// purchasable retail stock.
    #[must_use]
    pub fn at(promo: &Promo, now_ms: i64, purchasable_stock_units: u64) -> Self {
        Self::from_promo(promo, now_ms, purchasable_stock_units)
    }
}
