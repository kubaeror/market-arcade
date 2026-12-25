//! Public campaign/deals view types.

use serde::{Deserialize, Serialize};

/// Campaign filter tokens for storefront CTA links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignFilterView {
    /// Category filter list.
    pub categories: Vec<String>,
    /// Primary category filter.
    pub category: Option<String>,
    /// Resolved collection filter.
    pub collection: Option<String>,
    /// Only discounted promo items.
    pub promo_only: bool,
    /// Maximum sale price in cents.
    pub max_price_cents: Option<i64>,
    /// Sort key.
    pub sort: String,
}

/// Campaign CTA label/link/filter metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignCtaView {
    /// Button label.
    pub label: String,
    /// Storefront route with query string.
    pub link: String,
    /// Structured filter tokens for the frontend.
    pub filter: CampaignFilterView,
}

/// Campaign discount summary in bps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignDiscountView {
    /// Minimum configured discount in bps.
    pub min_bps: u64,
    /// Maximum configured discount in bps.
    pub max_bps: u64,
    /// Actual maximum discount across featured promos in bps.
    pub actual_bps: u64,
}

/// One featured campaign item with real pricing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignItemView {
    /// SKU id.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Display name.
    pub name: String,
    /// Base item name.
    pub base_name: String,
    /// Catalog image filename.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Collection id.
    pub collection: Option<String>,
    /// Whether stackable.
    pub stackable: bool,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Normal Vault sale price before promo in cents.
    pub price_cents: i64,
    /// Effective promotional sale price in cents.
    pub sale_price_cents: i64,
    /// Discount versus reference in bps.
    pub discount_bps: i64,
    /// Active/scheduled promo id.
    pub promo_id: Option<String>,
    /// Promo discount in bps.
    pub promo_discount_bps: Option<u64>,
    /// Current retail stock units.
    pub stock_units: u64,
    /// Raw remaining promo allocation units (`qty_limit - qty_sold`).
    /// Kept for progress/cap context; use `promo_available_units` for
    /// purchasable low-price availability.
    pub promo_remaining: u64,
    /// Effective units purchasable at the promo price
    /// (`min(purchasable retail stock, remaining)`); `0` when no active promo
    /// or sold out at the promo price. Authoritative for UI display.
    #[serde(default)]
    pub promo_available_units: u64,
    /// Raw promo allocation limit (`qty_limit`) for the active promo; `0` when
    /// no active promo applies.
    #[serde(default)]
    pub promo_qty_limit: u64,
}

/// Public hero campaign view returned by `/api/vault/campaigns`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PromoCampaignView {
    /// Campaign id.
    pub id: String,
    /// Content template id.
    pub template_id: String,
    /// Campaign kind.
    pub kind: String,
    /// `active`, `upcoming` or `ended`.
    pub state: String,
    /// Title.
    pub title: String,
    /// Subtitle.
    pub subtitle: String,
    /// Eyebrow label.
    pub eyebrow: String,
    /// Badge text.
    pub badge: String,
    /// CTA label/link/filter.
    pub cta: CampaignCtaView,
    /// Discount summary.
    pub discount_bps: CampaignDiscountView,
    /// Start game time.
    pub starts_at_ms: i64,
    /// End game time.
    pub ends_at_ms: i64,
    /// Countdown in game ms (`0` when ended).
    pub countdown_ms: i64,
    /// Theme token.
    pub theme: String,
    /// Accent color.
    pub accent: String,
    /// Gradient token.
    pub gradient: String,
    /// Banner artwork meta.
    pub banner_art: String,
    /// Primary category filter.
    pub category: Option<String>,
    /// Resolved collection filter.
    pub collection: Option<String>,
    /// Category filters.
    pub categories: Vec<String>,
    /// Collection filters.
    pub collections: Vec<String>,
    /// Total campaign stock units.
    pub stock_total: u64,
    /// Remaining campaign stock units (raw promo allocation sum, lifecycle).
    pub stock_left: u64,
    /// Sum of effective promo units purchasable at the promo price across
    /// campaign promos active at the evaluated time.
    #[serde(default)]
    pub promo_available_units: u64,
    /// Featured SKU ids.
    pub featured_skus: Vec<String>,
    /// Featured SKU cards (real prices).
    pub items: Vec<CampaignItemView>,
    /// Boom kinds tied to this campaign.
    pub boom_kinds: Vec<String>,
}

/// One CS.MONEY-style row in `/api/vault/deals`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DealSectionView {
    /// Stable section id.
    pub id: String,
    /// Section title.
    pub title: String,
    /// Section subtitle.
    pub subtitle: String,
    /// Badge.
    pub badge: String,
    /// Section kind (`campaign` or row kind).
    pub kind: String,
    /// Theme token.
    pub theme: String,
    /// Accent color.
    pub accent: String,
    /// Gradient token.
    pub gradient: String,
    /// Campaign id when the row is a campaign.
    pub campaign_id: Option<String>,
    /// CTA metadata.
    pub cta: CampaignCtaView,
    /// Real discounted items.
    pub items: Vec<CampaignItemView>,
    /// Total matching items in this section before `limit` truncation.
    pub total: usize,
}

/// Shell-ticker campaign/promo summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignSummaryView {
    /// Active campaigns.
    pub active_campaigns: usize,
    /// Upcoming campaigns.
    pub upcoming_campaigns: usize,
    /// Active SKU promo records.
    pub active_promos: usize,
    /// Active boom kinds.
    pub active_boom_kinds: Vec<String>,
    /// Headline campaign for the ticker.
    pub headline: Option<CampaignHeadlineView>,
}

/// Compact headline campaign for shell ticker/status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignHeadlineView {
    /// Campaign id.
    pub id: String,
    /// Kind.
    pub kind: String,
    /// Title.
    pub title: String,
    /// Badge.
    pub badge: String,
    /// Theme token.
    pub theme: String,
    /// Accent.
    pub accent: String,
    /// Max discount in bps.
    pub discount_bps: u64,
    /// End time.
    pub ends_at_ms: i64,
    /// Countdown ms.
    pub countdown_ms: i64,
}
