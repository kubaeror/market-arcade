//! VAULT730 read/preview/mutation response DTOs.

use engine::inventory::AppliedSticker;
use engine::items::provenance::InstanceProvenance;
use engine::items::stickers::StickerPreview;
use engine::tape::TapeEntry;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CategoryCapStatus, CheckoutLineRequest, CheckoutRequest,
    DealSectionView, PromoCampaignView, PromoView, QuotaSummary, VaultBuybackLineSelection,
    VaultBuybackSelection, VaultCheckoutLineSelection, VaultCheckoutSelection, VaultOfferLevel,
    VaultOfferSummary, VaultPricePoint, VaultSkuQuote,
};
use engine::world_events::BoomView;
use serde::{Deserialize, Serialize};

/// Additive T36 Vault checkout line request DTO.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckoutLineRequestDto {
    /// Unique instance id for unique skin purchases.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Stackable/floatless unique SKU id for quantity purchases.
    #[serde(default)]
    pub sku: Option<String>,
    /// Quantity (defaults to 1).
    #[serde(default)]
    pub qty: Option<u64>,
    /// Unit price the client last saw.
    #[serde(default)]
    pub expected_unit_price_cents: Option<i64>,
    /// Optional exact offer id for a unique instance line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_id: Option<u32>,
    /// Optional exact offer ids for a bulk unique/stack line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_ids: Option<Vec<u32>>,
    /// Optional expected offer generation guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<u64>,
    /// Optional maximum unit price cap in cents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_price_cents: Option<i64>,
}

/// Additive T36 Vault checkout request DTO.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckoutRequestDto {
    /// Cart lines in display order.
    pub items: Vec<CheckoutLineRequestDto>,
    /// Total the client last saw, if any.
    #[serde(default)]
    pub expected_total_cents: Option<i64>,
    /// Explicitly accept changed prices/stock/total.
    #[serde(default)]
    pub accept_changed: bool,
    /// Optional expected offer generation for the whole request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_generation: Option<u64>,
    /// Optional maximum weighted-average slippage in bps versus best ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_slippage_bps: Option<i64>,
}

impl CheckoutRequestDto {
    /// Converts into the legacy engine request plus additive selection.
    #[must_use]
    pub fn into_parts(self) -> (CheckoutRequest, VaultCheckoutSelection) {
        let lines = self
            .items
            .iter()
            .map(|line| VaultCheckoutLineSelection {
                offer_id: line.offer_id,
                offer_ids: line.offer_ids.clone(),
                expected_generation: line.expected_generation,
                max_price_cents: line.max_price_cents,
            })
            .collect();
        let request = CheckoutRequest {
            items: self
                .items
                .into_iter()
                .map(|line| CheckoutLineRequest {
                    instance_id: line.instance_id,
                    sku: line.sku,
                    qty: line.qty,
                    expected_unit_price_cents: line.expected_unit_price_cents,
                })
                .collect(),
            expected_total_cents: self.expected_total_cents,
            accept_changed: self.accept_changed,
        };
        let selection = VaultCheckoutSelection {
            expected_generation: self.offer_generation,
            max_slippage_bps: self.max_slippage_bps,
            lines,
        };
        (request, selection)
    }
}

/// Additive T36 Vault buyback line request DTO.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuybackLineRequestDto {
    /// Unique instance id.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Stackable SKU id.
    #[serde(default)]
    pub sku: Option<String>,
    /// Quantity (defaults to 1).
    #[serde(default)]
    pub qty: Option<u64>,
    /// Optional exact buyback bid level offer id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_id: Option<u32>,
    /// Optional expected offer generation guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<u64>,
    /// Optional minimum unit price floor in cents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_price_cents: Option<i64>,
}

/// Additive T36 Vault buyback request DTO.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuybackRequestDto {
    /// Items to sell to VAULT730.
    pub items: Vec<BuybackLineRequestDto>,
}

impl BuybackRequestDto {
    /// Converts into the legacy engine request plus additive selection.
    #[must_use]
    pub fn into_parts(self) -> (BuybackRequest, VaultBuybackSelection) {
        let lines = self
            .items
            .iter()
            .map(|line| VaultBuybackLineSelection {
                offer_id: line.offer_id,
                expected_generation: line.expected_generation,
                min_price_cents: line.min_price_cents,
            })
            .collect();
        let request = BuybackRequest {
            items: self
                .items
                .into_iter()
                .map(|line| BuybackLineRequest {
                    instance_id: line.instance_id,
                    sku: line.sku,
                    qty: line.qty,
                    stack_id: None,
                })
                .collect(),
        };
        let selection = VaultBuybackSelection { lines };
        (request, selection)
    }
}

/// Generic response envelope adding `revision` and `world_time_ms` to a
/// flattened payload.
#[derive(Debug, Clone, Serialize)]
pub struct RevisionEnvelope<T: Serialize> {
    /// World revision.
    pub revision: u64,
    /// World game time in milliseconds.
    pub world_time_ms: i64,
    /// Flattened payload fields.
    #[serde(flatten)]
    pub data: T,
}

/// One Vault item card returned by `GET /api/vault/items`.
#[derive(Debug, Clone, Serialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct VaultItemSummary {
    /// SKU id.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Full display name.
    pub name: String,
    /// Base item name without variant suffix.
    pub base_name: String,
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity color.
    pub rarity_color: String,
    /// Collection id.
    pub collection: Option<String>,
    /// Collection display name.
    pub collection_name: Option<String>,
    /// Wear code.
    pub wear: Option<String>,
    /// Wear display name.
    pub wear_name: Option<String>,
    /// Edition code.
    pub edition: Option<String>,
    /// SKU kind.
    pub kind: String,
    /// Whether quantity-based.
    pub stackable: bool,
    /// Whether the SKU is a floatless unique variant (no float/pattern
    /// attributes; no fake `0.0000` float should be rendered).
    pub floatless: bool,
    /// Whether SKU + quantity purchase lines are accepted (stackables and
    /// floatless uniques).
    pub bulk_purchasable: bool,
    /// Image filename.
    pub image: String,
    /// Liquidity tier.
    pub liquidity_tier: String,
    /// Catalog tags.
    pub tags: Vec<String>,
    /// Provenance bucket.
    pub provenance_class: String,
    /// Catalog provenance eligibility flag.
    pub provenance_eligible: bool,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Retail sale price in cents (promo included).
    pub sale_cents: i64,
    /// Buyback quote in cents (`None` when unavailable).
    pub buyback_cents: Option<i64>,
    /// Whether buyback is currently available.
    pub buyback_available: bool,
    /// Retail stock units.
    pub stock_units: u64,
    /// Soft intake cap in units.
    pub soft_cap_units: u64,
    /// Hard intake cap in units.
    pub hard_cap_units: u64,
    /// Smoothed target stock in micro-units.
    pub target_units_micro: i64,
    /// Stock health in bps.
    pub stock_health_bps: i64,
    /// Estimated days of supply.
    pub days_of_supply: u64,
    /// SKU intake state.
    pub intake_state: String,
    /// Aggregated category intake state.
    pub category_state: String,
    /// Demand score in bps.
    pub demand_score_bps: i64,
    /// Demand label (`heating`, `steady`, `cooling`).
    pub demand_label: String,
    /// Active promo, if any.
    pub promo: Option<PromoView>,
    /// Effective units purchasable at the active promo price
    /// (`min(purchasable retail stock, remaining_qty)`). `None` when no active
    /// eligible promo applies; `Some(0)` means sold out at the promo price.
    pub promo_available_units: Option<u64>,
    /// Sale discount versus reference in bps (positive = cheaper).
    pub discount_vs_reference_bps: i64,
    /// Representative retail instance float in micro-units, if any.
    pub preview_float_micro: Option<i64>,
    /// Representative retail float percentile within variant range in bps
    /// (`0` = variant min, `10_000` = variant max, half-up).
    pub preview_float_percentile_bps: Option<i64>,
    /// Best rare-float tier key for the representative float when applicable.
    pub preview_float_tier: Option<String>,
    /// Deterministic rare-float achievement badges for the representative
    /// float.
    pub preview_float_badges: Vec<String>,
    /// Representative retail wear code (falls back to SKU wear).
    pub preview_wear: Option<String>,
    /// Representative retail edition code (falls back to SKU edition).
    pub preview_edition: Option<String>,
    /// Applied sticker previews on the representative retail instance.
    pub preview_stickers: Vec<StickerPreview>,
    /// Purchase/delivery lock applied on checkout at the current world time.
    pub delivery_lock_ms: i64,
    /// True when the current price is an active promo price (purchase carries
    /// the promo-purchase buyback guard).
    pub promo_purchase: bool,
    /// Whether the SKU is tradable at player venues (`false` for keys,
    /// collectibles and souvenir-only stickers). Collectibles and souvenir-only
    /// stickers are hidden from Vault retail; keys remain purchasable here at
    /// normal price without promos or buyback.
    pub tradable: bool,
    /// Number of distinct executable ask offers (unique offers or stackable
    /// ask levels; `0` when sold out).
    pub offer_count: u64,
    /// Lowest executable ask price in cents (promo/pressure/instance premiums
    /// included; `null` when sold out).
    pub ask_min_cents: Option<i64>,
    /// Highest executable ask price in cents (`null` when sold out).
    pub ask_max_cents: Option<i64>,
    /// Total executable ask depth units across current offers/levels.
    pub offer_depth_units: u64,
}

/// Response for `GET /api/vault/items`.
#[derive(Debug, Clone, Serialize)]
pub struct VaultItemsResponse {
    /// Matching items page.
    pub items: Vec<VaultItemSummary>,
    /// Total matching SKUs.
    pub total: usize,
    /// 1-based page.
    pub page: usize,
    /// Page size.
    pub per_page: usize,
    /// Total pages.
    pub total_pages: usize,
    /// Opaque cursor for the next page, when more matching SKUs remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// One available unique instance in the Vault detail.
#[derive(Debug, Clone, Serialize)]
pub struct VaultInstanceSummary {
    /// Instance id.
    pub id: String,
    /// Float in micro-units (`None` for floatless instances; never render a
    /// fake `0.0000`).
    pub float_micro: Option<i64>,
    /// Whether the SKU is a floatless unique variant.
    pub floatless: bool,
    /// Variant minimum float in micro-units.
    pub min_float_micro: Option<i64>,
    /// Variant maximum float in micro-units.
    pub max_float_micro: Option<i64>,
    /// Normalized float percentile within variant range in bps.
    pub float_percentile_bps: Option<i64>,
    /// Best rare-float tier key when applicable.
    pub float_tier: Option<String>,
    /// Deterministic rare-float achievement badges.
    pub float_badges: Vec<String>,
    /// Wear code.
    pub wear: Option<String>,
    /// Edition.
    pub edition: Option<String>,
    /// Pattern seed (`None` for floatless instances).
    pub pattern_seed: Option<u32>,
    /// Pattern label (`None` for floatless instances).
    pub pattern_label: Option<String>,
    /// Pattern tier (`None` for floatless instances).
    pub pattern_tier: Option<String>,
    /// Applied stickers (legal entries only, ordered by slot).
    pub stickers: Vec<AppliedSticker>,
    /// Resolved display previews of applied legal stickers (server names/images).
    pub sticker_previews: Vec<StickerPreview>,
    /// Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for
    /// knives, gloves, agents and other ineligible items).
    pub sticker_slots: u8,
    /// Remaining legal sticker slots.
    pub sticker_slots_free: u8,
    /// Provenance state.
    pub provenance: InstanceProvenance,
    /// Effective sale price in cents.
    pub sale_cents: i64,
    /// Buyback quote in cents.
    pub buyback_cents: Option<i64>,
    /// Active promo id.
    pub promo_id: Option<String>,
    /// Deterministic u32 offer id for selection.
    pub offer_id: u32,
    /// Slot/level id (`u32`, slots above 255 supported).
    pub slot_id: u32,
    /// 1-based ask price-level index best-first (`u32`, not saturated at 255).
    pub level: u32,
    /// Unit price in cents (same as `sale_cents`).
    pub price_cents: i64,
    /// Available quantity at this offer (1 for unique instances).
    pub available_qty: u64,
    /// Owning account actor id (house Retail Book).
    pub owner_actor_id: String,
    /// Public owner display label.
    pub owner_label: String,
    /// Offer source tag (`vault_house_retail`).
    pub source: String,
    /// Whether the offer is executable.
    pub executable: bool,
    /// Deterministic offer generation.
    pub generation: u64,
    /// World revision when the offer book was read.
    pub revision: u64,
    /// Tick when the generation was issued.
    pub issued_tick: u64,
    /// Tick when the generation expires.
    pub expires_tick: u64,
    /// Offer lifetime in ticks.
    pub ttl_ticks: u64,
    /// Expiry game timestamp in milliseconds.
    pub expires_at_ms: i64,
}

/// Sibling variant row in Vault item detail.
#[derive(Debug, Clone, Serialize)]
pub struct VaultVariantSummary {
    /// SKU id.
    pub sku: String,
    /// Display name.
    pub name: String,
    /// Wear code.
    pub wear: Option<String>,
    /// Edition.
    pub edition: Option<String>,
    /// Image filename.
    pub image: String,
    /// Retail sale price in cents.
    pub sale_cents: i64,
    /// Buyback quote in cents.
    pub buyback_cents: Option<i64>,
    /// Retail stock units.
    pub stock_units: u64,
    /// Intake state.
    pub intake_state: String,
}

/// Response for `GET /api/vault/items/{sku}`.
#[derive(Debug, Clone, Serialize)]
pub struct VaultItemDetail {
    /// Summary card fields.
    #[serde(flatten)]
    pub item: VaultItemSummary,
    /// Base item description.
    pub description: Option<String>,
    /// All variants of the base item.
    pub variants: Vec<VaultVariantSummary>,
    /// Available unique instances for this SKU.
    pub instances: Vec<VaultInstanceSummary>,
    /// Full SKU quote.
    pub quote: VaultSkuQuote,
    /// Viewer quota summary when a session cookie is present.
    pub quota: Option<QuotaSummary>,
    /// Bounded price history (oldest first).
    pub history: Vec<VaultPricePoint>,
    /// Recent public prints for this SKU.
    pub recent_trades: Vec<TapeEntry>,
    /// Concrete executable ask offers (bounded by `MAX_VAULT_OFFERS`).
    pub offers: Vec<VaultOfferSummary>,
    /// Whether `offers` was truncated by the payload cap.
    pub offers_truncated: bool,
    /// Aggregated ask-side price/depth levels best-first.
    pub ask_levels: Vec<VaultOfferLevel>,
    /// Aggregated buyback bid-side depth levels best-first.
    pub bid_levels: Vec<VaultOfferLevel>,
    /// Offer generation.
    pub offer_generation: u64,
    /// World revision when the offer book was read.
    pub offer_revision: u64,
    /// Tick when the offer generation was issued.
    pub offer_issued_tick: u64,
    /// Tick when the offer generation expires.
    pub offer_expires_tick: u64,
    /// Expiry game timestamp in milliseconds.
    pub offer_expires_at_ms: i64,
    /// Offer lifetime in ticks.
    pub offer_ttl_ticks: u64,
    /// Primary offer source tag (`vault_house_retail`).
    pub offer_source: String,
    /// Total executable buyback bid depth units.
    pub buyback_depth_units: u64,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Category status row with display name.
#[derive(Debug, Clone, Serialize)]
pub struct VaultCategorySummary {
    /// Category display name.
    pub name: String,
    /// Cap usage snapshot.
    #[serde(flatten)]
    pub status: CategoryCapStatus,
}

/// One SKU summary row in `GET /api/vault/intake`.
#[derive(Debug, Clone, Serialize)]
pub struct VaultIntakeSkuSummary {
    /// SKU id.
    pub sku: String,
    /// Category id.
    pub category: String,
    /// Stock units.
    pub stock_units: u64,
    /// Target stock in micro-units.
    pub target_units_micro: i64,
    /// Soft cap units.
    pub soft_cap_units: u64,
    /// Hard cap units.
    pub hard_cap_units: u64,
    /// SKU intake state.
    pub intake_state: String,
    /// Category intake state.
    pub category_state: String,
    /// Demand score in bps.
    pub demand_score_bps: i64,
    /// Demand label.
    pub demand_label: String,
    /// Estimated days of supply.
    pub days_of_supply: u64,
}

/// Response for `GET /api/vault/intake`.
#[derive(Debug, Serialize)]
pub struct VaultIntakeResponse {
    /// Category statuses.
    pub categories: Vec<VaultCategorySummary>,
    /// SKU summaries.
    pub items: Vec<VaultIntakeSkuSummary>,
    /// Total matching SKU summaries before pagination.
    pub total: usize,
    /// 1-based page number.
    pub page: usize,
    /// Page size.
    pub per_page: usize,
    /// Total pages.
    pub total_pages: usize,
    /// Opaque cursor for the next page, when more matching SKUs remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Viewer quota summary when authenticated.
    pub user_quota: Option<QuotaSummary>,
    /// Viewer quota reset timestamp in game ms, when authenticated.
    pub quota_reset_at_ms: Option<i64>,
    /// Rolling quota window length in game ms.
    pub window_ms: i64,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/vault/promos`.
#[derive(Debug, Serialize)]
pub struct VaultPromosResponse {
    /// Promo views.
    pub items: Vec<PromoView>,
    /// Number of promos returned.
    pub total: usize,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/vault/campaigns`.
#[derive(Debug, Serialize)]
pub struct VaultCampaignsResponse {
    /// Active hero campaigns (highest actual discount first).
    pub active: Vec<PromoCampaignView>,
    /// Upcoming scheduled hero campaigns.
    pub upcoming: Vec<PromoCampaignView>,
    /// Combined campaign views (active, upcoming, optionally ended).
    pub items: Vec<PromoCampaignView>,
    /// Number of views in `items`.
    pub total: usize,
    /// Active boom kinds.
    pub active_boom_kinds: Vec<String>,
    /// Active boom views.
    pub active_booms: Vec<BoomView>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/vault/deals`.
#[derive(Debug, Serialize)]
pub struct VaultDealsResponse {
    /// CS.MONEY-style rows/carousels with real discounted items.
    pub sections: Vec<DealSectionView>,
    /// Number of sections returned.
    pub total: usize,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
