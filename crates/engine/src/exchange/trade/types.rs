//! Trade inventory query/response types (CS.MONEY-style card DTO).

use serde::{Deserialize, Serialize};

use crate::items::stickers::StickerPreview;

/// Sort keys accepted by `GET /api/exchange/trade/items`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TradeSort {
    /// Premium / highest partner price first (CS.MONEY default).
    #[default]
    Default,
    /// Biggest discount versus the simulated Steam reference first.
    BelowSteam,
    /// Lowest percentage of the Steam reference first.
    PriceToSteamAsc,
    /// Partner price ascending.
    PriceAsc,
    /// Partner price descending.
    PriceDesc,
    /// Float ascending (stacks last).
    FloatAsc,
    /// Float descending (stacks last).
    FloatDesc,
    /// Most applied stickers first.
    StickersDesc,
}

impl TradeSort {
    /// Parses a canonical query sort key.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "below_steam" => Some(Self::BelowSteam),
            "price_to_steam_asc" => Some(Self::PriceToSteamAsc),
            "price_asc" => Some(Self::PriceAsc),
            "price_desc" => Some(Self::PriceDesc),
            "float_asc" => Some(Self::FloatAsc),
            "float_desc" => Some(Self::FloatDesc),
            "stickers_desc" => Some(Self::StickersDesc),
            _ => None,
        }
    }

    /// Canonical query key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::BelowSteam => "below_steam",
            Self::PriceToSteamAsc => "price_to_steam_asc",
            Self::PriceAsc => "price_asc",
            Self::PriceDesc => "price_desc",
            Self::FloatAsc => "float_asc",
            Self::FloatDesc => "float_desc",
            Self::StickersDesc => "stickers_desc",
        }
    }
}

/// Normalized trade inventory query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeQuery {
    /// Free-text search over name/base/SKU/collection.
    pub search: Option<String>,
    /// Category ids (OR semantics; a single `category` becomes a one-item list).
    pub categories: Vec<String>,
    /// Wear codes (`fn`, `mw`, `ft`, `ww`, `bs`) OR semantics.
    pub wears: Vec<String>,
    /// Edition codes (`normal`, `stattrak`, `souvenir`) OR semantics.
    pub editions: Vec<String>,
    /// Rarity id.
    pub rarity: Option<String>,
    /// Collection id.
    pub collection: Option<String>,
    /// Pattern tier key.
    pub pattern_tier: Option<String>,
    /// Minimum unit partner price in cents.
    pub min_price_cents: Option<i64>,
    /// Maximum unit partner price in cents.
    pub max_price_cents: Option<i64>,
    /// Minimum discount versus reference in bps.
    pub min_discount_bps: Option<i64>,
    /// Only items priced below the simulated Steam reference.
    pub only_below_steam: bool,
    /// Minimum float in micro-units.
    pub float_min_micro: Option<i64>,
    /// Maximum float in micro-units.
    pub float_max_micro: Option<i64>,
    /// Require at least one applied sticker.
    pub has_stickers: bool,
    /// Minimum applied sticker count (inclusive).
    pub min_stickers: Option<usize>,
    /// Exclude locked items (`lock=instant`).
    pub lock_instant_only: bool,
    /// Sort key.
    pub sort: TradeSort,
    /// 1-based page number.
    pub page: usize,
    /// Page size.
    pub per_page: usize,
}

impl Default for TradeQuery {
    fn default() -> Self {
        Self {
            search: None,
            categories: Vec::new(),
            wears: Vec::new(),
            editions: Vec::new(),
            rarity: None,
            collection: None,
            pattern_tier: None,
            min_price_cents: None,
            max_price_cents: None,
            min_discount_bps: None,
            only_below_steam: false,
            float_min_micro: None,
            float_max_micro: None,
            has_stickers: false,
            min_stickers: None,
            lock_instant_only: false,
            sort: TradeSort::Default,
            page: 1,
            per_page: 24,
        }
    }
}

/// One applied sticker preview in a trade card.
pub type TradeStickerPreview = StickerPreview;

/// Rich trade card row returned by the trade inventory query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeInventoryItem {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Base item id.
    pub base_id: String,
    /// SKU id.
    pub sku: String,
    /// Units represented (1 for an instance, stack quantity for stacks).
    pub qty: u64,
    /// Display name.
    pub name: String,
    /// Base item name.
    pub base_name: String,
    /// Catalog image filename.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity display color.
    pub rarity_color: String,
    /// Collection id when applicable.
    #[serde(default)]
    pub collection: Option<String>,
    /// Collection display name when applicable.
    #[serde(default)]
    pub collection_name: Option<String>,
    /// Wear code for unique instances.
    #[serde(default)]
    pub wear: Option<String>,
    /// Wear display name for unique instances.
    #[serde(default)]
    pub wear_name: Option<String>,
    /// Edition code (`normal`, `stattrak`, `souvenir`) for unique instances.
    #[serde(default)]
    pub edition: Option<String>,
    /// Pattern tier/label for unique instances.
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Float in micro-units for unique instances.
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Applied stickers (instances only, ordered by slot).
    #[serde(default)]
    pub stickers: Vec<TradeStickerPreview>,
    /// Number of applied stickers.
    pub sticker_count: usize,
    /// Fair value per unit in cents.
    pub fvm_cents: i64,
    /// Simulated Steam reference price per unit in cents.
    pub reference_price_cents: i64,
    /// What the profile pays per unit (`PartnerGives` valuation) in cents.
    pub partner_value_cents: i64,
    /// Discount versus reference in bps (positive = below reference).
    pub discount_vs_reference_bps: i64,
    /// Whether `partner_value_cents < reference_price_cents`.
    pub below_steam: bool,
    /// Game-time unlock timestamp for locked items.
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
    /// Whether the item is currently trade-locked (disabled for selection).
    pub locked: bool,
}

/// One facet bucket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeFacetCount {
    /// Facet id/key.
    pub id: String,
    /// Display label.
    pub name: String,
    /// Matching positions in the partner book.
    pub count: usize,
}

/// Facet summary for the trade filter rail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TradeFacets {
    /// Category facets.
    pub categories: Vec<TradeFacetCount>,
    /// Wear facets.
    pub wears: Vec<TradeFacetCount>,
    /// Edition facets.
    pub editions: Vec<TradeFacetCount>,
    /// Rarity facets.
    pub rarities: Vec<TradeFacetCount>,
    /// Collection facets.
    pub collections: Vec<TradeFacetCount>,
    /// Pattern tier facets.
    pub pattern_tiers: Vec<TradeFacetCount>,
    /// Number of positions priced below the simulated Steam reference.
    pub below_steam_count: usize,
}

/// Paginated result of a trade inventory query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeInventoryPage {
    /// Page items after filtering and sorting.
    pub items: Vec<TradeInventoryItem>,
    /// Total matching positions before pagination.
    pub total: usize,
    /// 1-based page number.
    pub page: usize,
    /// Effective page size.
    pub per_page: usize,
    /// Total pages (`>= 1`).
    pub total_pages: usize,
    /// Facets over the whole partner book.
    pub facets: TradeFacets,
}
