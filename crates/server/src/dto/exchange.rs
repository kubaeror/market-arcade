//! Exchange offer response DTOs with additive partner-instance summaries.

use engine::exchange::ExchangeOffer;
use serde::Serialize;

/// Resolved summary for one unique instance referenced by an Exchange offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OfferInstanceSummary {
    /// Unique instance id.
    pub instance_id: String,
    /// Catalog SKU id.
    pub sku: String,
    /// Resolved catalog display name, when known.
    pub display_name: Option<String>,
    /// Catalog image filename, when known.
    pub image: Option<String>,
    /// Rarity id, when known.
    pub rarity: Option<String>,
    /// Rarity display name, when known.
    pub rarity_name: Option<String>,
    /// Rarity display color, when known.
    pub rarity_color: Option<String>,
    /// Rolled float in micro-units, when available.
    pub float_micro: Option<i64>,
    /// Wear code, when available.
    pub wear: Option<String>,
    /// Edition code, when available.
    pub edition: Option<String>,
    /// Pattern tier key, when available.
    pub pattern_tier: Option<String>,
    /// Pattern label, when available.
    pub pattern_label: Option<String>,
}

/// Exchange offer plus resolved line-instance summaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExchangeOfferView {
    /// Existing offer fields (unchanged contract).
    #[serde(flatten)]
    pub offer: ExchangeOffer,
    /// Resolved summaries for unique instances on either side of the offer.
    pub instance_details: Vec<OfferInstanceSummary>,
}
