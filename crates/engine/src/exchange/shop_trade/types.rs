//! Request/response DTOs for the VAULT730 Vault Shop trade mode (inventory
//! give side vs Vault retail receive side) and the tradable shop catalog.

use serde::{Deserialize, Serialize};

use crate::vault::{CheckoutChange, PromoView};

/// One stackable give line: `sku` + positive quantity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopGiveStackLine {
    /// Stackable SKU id owned by the profile.
    pub sku: String,
    /// Units given (must be positive).
    pub qty: u64,
}

/// One Vault retail receive line: exactly one of `instance_id` (unique
/// instance offer) or `sku` (stackable or floatless unique SKU) plus optional
/// quantity/defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ShopReceiveLine {
    /// Unique house retail instance id for a non-stackable SKU.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Stackable or floatless unique SKU id for SKU + qty lines.
    #[serde(default)]
    pub sku: Option<String>,
    /// Units requested (defaults to 1; authored-float instance lines require 1).
    #[serde(default)]
    pub qty: Option<u64>,
    /// Unit sale price the client last saw, for conflict detection.
    #[serde(default)]
    pub expected_unit_price_cents: Option<i64>,
}

/// Shop trade preview/execute request (`POST /api/exchange/shop/preview` and
/// `POST /api/exchange/shop/execute`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ShopTradeRequest {
    /// Unique instances the profile gives to the house.
    #[serde(default)]
    pub give_instances: Vec<String>,
    /// Stack lines the profile gives to the house.
    #[serde(default)]
    pub give_stacks: Vec<ShopGiveStackLine>,
    /// Vault retail lines the profile receives.
    #[serde(default)]
    pub receive_items: Vec<ShopReceiveLine>,
    /// Optional give-side value snapshot (total in cents).
    #[serde(default)]
    pub expected_give_value_cents: Option<i64>,
    /// Optional receive-side value snapshot (total in cents).
    #[serde(default)]
    pub expected_receive_value_cents: Option<i64>,
    /// Optional required top-up snapshot (in cents).
    #[serde(default)]
    pub expected_topup_cents: Option<i64>,
}

/// One quoted give-side line valued with `TradeDesk` receive valuation (83% FVM
/// + promo-aware cap + permanent A-1 promo-purchase cost-basis guard).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopGiveLineView {
    /// Zero-based position across give side (instances first, then stacks).
    pub index: usize,
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units given.
    pub qty: u64,
    /// Base per-unit FVM in cents.
    pub unit_fvm_cents: i64,
    /// Effective per-unit give credit in cents (line value divided by qty
    /// for stacks; unique instances use their unit credit).
    pub unit_value_cents: i64,
    /// Total give credit for this line in cents.
    pub line_value_cents: i64,
    /// Whether any unit in this line is `promo_purchase`-tagged.
    pub promo_purchase: bool,
    /// A-1 permanent cost-basis cap when promo-purchased units are present:
    /// per-unit cap for unique instances, guarded line total for stacks.
    #[serde(default)]
    pub promo_guard_cap_cents: Option<i64>,
}

/// One quoted Vault retail receive line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct ShopReceiveLineView {
    /// Zero-based position in `receive_items`.
    pub index: usize,
    /// `instance`, `stack`, or `bulk` (floatless unique SKU + qty).
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units requested.
    pub qty: u64,
    /// Whether the line is currently available at the current price/promo.
    pub valid: bool,
    /// Reason code when invalid (`out_of_stock`, `promo_changed`,
    /// `instance_unavailable`).
    #[serde(default)]
    pub reason: Option<String>,
    /// Effective units available for this line (`min(stock, promo remaining)`
    /// for active promos; `0`/`1` for unique instance offers; stock for
    /// non-promo stacks).
    pub available: u64,
    /// Raw tracked retail stock units for the SKU.
    pub stock_units: u64,
    /// Normal (non-promo) unit retail sale price in cents.
    pub normal_unit_price_cents: i64,
    /// Current unit retail sale price in cents (active promo included).
    pub unit_price_cents: i64,
    /// Promo savings for this line (`(normal - sale) * qty`, clamped >= 0).
    pub promo_savings_cents: i64,
    /// Current line total in cents (`unit_price * qty`).
    pub line_total_cents: i64,
    /// Active promo view (SKU-wide effective availability), if any.
    #[serde(default)]
    pub promo: Option<PromoView>,
    /// Active promo id, if any.
    #[serde(default)]
    pub promo_id: Option<String>,
    /// Active promo discount in bps, if any.
    #[serde(default)]
    pub promo_discount_bps: Option<u64>,
    /// Active promo end game time in ms, if any.
    #[serde(default)]
    pub promo_end_at_ms: Option<i64>,
    /// Active promo remaining units (`qty_limit - qty_sold`), if any.
    #[serde(default)]
    pub promo_remaining_qty: Option<u64>,
    /// Active promo raw allocation limit, if any.
    #[serde(default)]
    pub promo_qty_limit: Option<u64>,
    /// Effective units available at the active promo price for this line
    /// (`None` when no active promo applies; `Some(0)` sold out).
    #[serde(default)]
    pub promo_available_units: Option<u64>,
}

/// One structured preview issue/warning for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopTradeIssue {
    /// Stable `snake_case` issue code (`out_of_stock`, `promo_changed`,
    /// `instance_unavailable`, `shop_trade_conflict`, `insufficient_shop_value`,
    /// `insufficient_funds`).
    pub code: String,
    /// Human-readable English message.
    pub message: String,
    /// Related SKU, if any.
    #[serde(default)]
    pub sku: Option<String>,
    /// Resolved catalog display name for `sku` when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Related unique instance id, if any.
    #[serde(default)]
    pub instance_id: Option<String>,
}

/// Read-only shop trade preview returned by `POST /api/exchange/shop/preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct ShopTradePreview {
    /// Whether the selection is currently available and has no excess give
    /// value (expected-total mismatches and funds are reported separately).
    pub valid: bool,
    /// Whether execution can proceed as-is with no revalidation or funds
    /// shortfall.
    pub can_execute: bool,
    /// Whether every receive line is currently available.
    pub all_available: bool,
    /// Whether Vault Balance covers `required_topup_cents`.
    pub sufficient_balance: bool,
    /// Quoted give-side lines.
    pub give_lines: Vec<ShopGiveLineView>,
    /// Quoted receive-side lines.
    pub receive_lines: Vec<ShopReceiveLineView>,
    /// Changed lines and synthetic total/top-up/give-value entries relative
    /// to client expectations or current availability.
    pub changed_lines: Vec<CheckoutChange>,
    /// Structured issues/warnings for display and revalidation.
    pub issues: Vec<ShopTradeIssue>,
    /// Total give-side value credited in cents.
    pub give_value_cents: i64,
    /// Total receive-side Vault retail sale value in cents.
    pub receive_value_cents: i64,
    /// Total promo savings across receive lines in cents.
    pub promo_savings_cents: i64,
    /// Required Vault Balance top-up (`max(0, receive - give)`).
    pub required_topup_cents: i64,
    /// Give-side excess over receive-side value (`max(0, give - receive)`);
    /// never paid out as cash/balance.
    pub excess_give_value_cents: i64,
    /// Whether give-side value exceeds receive-side value (execution is
    /// rejected with `insufficient_shop_value`).
    pub give_exceeds_receive: bool,
    /// Profile Vault Balance before the trade in cents.
    pub wallet_vault_cents: i64,
    /// Vault Balance after paying `required_topup_cents` (clamped at 0).
    pub vault_balance_after_cents: i64,
    /// Funds shortfall when `sufficient_balance` is false.
    pub shortfall_cents: i64,
    /// Total units given.
    pub give_item_count: u64,
    /// Total units received.
    pub receive_item_count: u64,
    /// Expected give value supplied by the client, if any.
    #[serde(default)]
    pub expected_give_value_cents: Option<i64>,
    /// Expected receive value supplied by the client, if any.
    #[serde(default)]
    pub expected_receive_value_cents: Option<i64>,
    /// Expected top-up supplied by the client, if any.
    #[serde(default)]
    pub expected_topup_cents: Option<i64>,
}

/// One committed receive line in a shop trade result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopReceivedLineResult {
    /// Zero-based position in `receive_items`.
    pub index: usize,
    /// `instance`, `stack`, or `bulk` (floatless unique SKU + qty).
    pub kind: String,
    /// Received unique instance id when applicable (None for bulk lines; new
    /// ids are returned in [`ShopTradeResult::purchased_instances`]).
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Minted profile stack id when applicable.
    #[serde(default)]
    pub stack_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units received.
    pub qty: u64,
    /// Normal (non-promo) unit sale price in cents.
    pub normal_unit_price_cents: i64,
    /// Actual unit sale price paid in cents.
    pub unit_price_cents: i64,
    /// Promo savings for this line in cents.
    pub promo_savings_cents: i64,
    /// Actual line sale value in cents (allocated cost basis).
    pub line_total_cents: i64,
    /// Active promo consumed by this line, if any.
    #[serde(default)]
    pub promo_id: Option<String>,
    /// Active promo discount in bps, if any.
    #[serde(default)]
    pub promo_discount_bps: Option<u64>,
    /// Promo remaining units after the trade, when a promo was consumed.
    #[serde(default)]
    pub promo_remaining_qty: Option<u64>,
    /// Promo raw allocation limit, when a promo was consumed.
    #[serde(default)]
    pub promo_qty_limit: Option<u64>,
}

/// One received stack line result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopTradeStackResult {
    /// Newly minted profile stack id.
    pub stack_id: String,
    /// SKU id.
    pub sku: String,
    /// Quantity received.
    pub qty: u64,
    /// Unit sale price paid in cents.
    pub unit_price_cents: i64,
    /// Total sale value paid in cents.
    pub total_cents: i64,
}

/// One given stack line transferred into the house Retail Book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopGivenStackResult {
    /// SKU id.
    pub sku: String,
    /// Quantity given.
    pub qty: u64,
    /// Give-side value credited in cents.
    pub line_value_cents: i64,
    /// Minted house Retail Book stack id.
    pub house_stack_id: String,
}

/// Committed shop trade result returned by `POST /api/exchange/shop/execute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopTradeResult {
    /// Committed give-side lines (same shape as preview).
    pub give_lines: Vec<ShopGiveLineView>,
    /// Committed receive-side lines.
    pub receive_lines: Vec<ShopReceivedLineResult>,
    /// Total give-side value credited in cents.
    pub give_value_cents: i64,
    /// Total receive-side value paid/credited in cents.
    pub receive_value_cents: i64,
    /// Total promo savings across receive lines in cents.
    pub promo_savings_cents: i64,
    /// Vault Balance top-up debit (`max(0, receive - give)`).
    pub required_topup_cents: i64,
    /// Vault Balance before the trade.
    pub balance_before_cents: i64,
    /// Vault Balance after the trade.
    pub balance_after_cents: i64,
    /// Vault ledger entry id for the top-up (`0` when no top-up was due).
    pub ledger_entry_id: u64,
    /// Purchase lock timestamp applied to all received items.
    pub lock_until_ms: i64,
    /// Global Tape entry ids recorded (give and receive prints).
    pub tape_entry_ids: Vec<u64>,
    /// Received unique instance ids (existing house id, newly minted id, or
    /// every new id for `bulk` floatless lines).
    pub purchased_instances: Vec<String>,
    /// Received stack lines.
    pub purchased_stacks: Vec<ShopTradeStackResult>,
    /// Given unique instance ids moved to the house.
    pub removed_instances: Vec<String>,
    /// Given stack lines moved to the house.
    pub removed_stacks: Vec<ShopGivenStackResult>,
    /// Total units given.
    pub give_item_count: u64,
    /// Total units received.
    pub receive_item_count: u64,
    /// Human-readable English message.
    pub message: String,
    /// Resolved public label of the counterparty (VAULT730 house).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the profile (negative top-up paid).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the house counterparty (positive
    /// top-up received).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
}

/// Sort keys accepted by `GET /api/exchange/shop/items`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ShopCatalogSort {
    /// Display name ascending (default).
    #[default]
    NameAsc,
    /// Display name descending.
    NameDesc,
    /// Current sale price ascending (promo price included).
    PriceAsc,
    /// Current sale price descending.
    PriceDesc,
    /// Discount versus reference descending.
    DiscountDesc,
}

impl ShopCatalogSort {
    /// Parses a canonical query sort key (with `name`/`discount` aliases).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "name" | "name_asc" | "default" => Some(Self::NameAsc),
            "name_desc" => Some(Self::NameDesc),
            "price_asc" => Some(Self::PriceAsc),
            "price_desc" => Some(Self::PriceDesc),
            "discount" | "discount_desc" => Some(Self::DiscountDesc),
            _ => None,
        }
    }

    /// Canonical query key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NameAsc => "name_asc",
            Self::NameDesc => "name_desc",
            Self::PriceAsc => "price_asc",
            Self::PriceDesc => "price_desc",
            Self::DiscountDesc => "discount_desc",
        }
    }
}

/// Normalized shop catalog query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ShopCatalogQuery {
    /// Free-text search over name/base/SKU/collection.
    pub search: Option<String>,
    /// Category ids (OR semantics).
    pub categories: Vec<String>,
    /// Rarity id.
    pub rarity: Option<String>,
    /// Collection id.
    pub collection: Option<String>,
    /// Wear code.
    pub wear: Option<String>,
    /// Edition code.
    pub edition: Option<String>,
    /// Only SKUs with an active promo.
    pub only_promo: bool,
    /// Only SKUs with effective purchasable availability.
    pub in_stock: bool,
    /// Minimum current sale price in cents.
    pub min_price_cents: Option<i64>,
    /// Maximum current sale price in cents.
    pub max_price_cents: Option<i64>,
    /// Minimum discount versus reference in bps.
    pub min_discount_bps: Option<i64>,
    /// Sort key.
    pub sort: ShopCatalogSort,
    /// 1-based page number (derived from `offset`/`per_page` when offset set).
    pub page: usize,
    /// Page size (clamped to 1..=60).
    pub per_page: usize,
    /// Explicit zero-based item offset (shared opaque cursor offset); when
    /// `None`, legacy `(page - 1) * per_page` is used.
    pub offset: Option<usize>,
}

impl Default for ShopCatalogQuery {
    fn default() -> Self {
        Self {
            search: None,
            categories: Vec::new(),
            rarity: None,
            collection: None,
            wear: None,
            edition: None,
            only_promo: false,
            in_stock: false,
            min_price_cents: None,
            max_price_cents: None,
            min_discount_bps: None,
            sort: ShopCatalogSort::NameAsc,
            page: 1,
            per_page: 24,
            offset: None,
        }
    }
}

/// One facet bucket in the shop catalog response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopFacetCount {
    /// Facet id/key.
    pub id: String,
    /// Display label.
    pub name: String,
    /// Matching tradable SKU count.
    pub count: usize,
}

/// Facet summary across all tradable Vault retail SKUs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ShopCatalogFacets {
    /// Category facets.
    pub categories: Vec<ShopFacetCount>,
    /// Rarity facets.
    pub rarities: Vec<ShopFacetCount>,
    /// Collection facets.
    pub collections: Vec<ShopFacetCount>,
    /// Wear facets.
    pub wears: Vec<ShopFacetCount>,
    /// Edition facets.
    pub editions: Vec<ShopFacetCount>,
}

/// One tradable Vault retail shop card returned by
/// `GET /api/exchange/shop/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct ShopCatalogItem {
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
    /// Wear code when applicable.
    #[serde(default)]
    pub wear: Option<String>,
    /// Wear display name when applicable.
    #[serde(default)]
    pub wear_name: Option<String>,
    /// Edition code when applicable.
    #[serde(default)]
    pub edition: Option<String>,
    /// Edition display name when applicable.
    #[serde(default)]
    pub edition_name: Option<String>,
    /// Whether the SKU is stackable.
    pub stackable: bool,
    /// Whether the SKU is a floatless unique variant (non-stackable with no
    /// authored float bounds, e.g. vanilla knives).
    #[serde(default)]
    pub floatless: bool,
    /// Whether the SKU supports SKU + quantity purchase/receive lines
    /// (`stackable` or floatless unique).
    #[serde(default)]
    pub bulk_purchasable: bool,
    /// SKU kind (`unique_skin_variant` or `stackable`).
    pub kind: String,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair value mark in cents.
    pub fvm_cents: i64,
    /// Normal (non-promo) retail sale price in cents.
    pub normal_sale_cents: i64,
    /// Current retail sale price in cents (active promo included).
    pub sale_cents: i64,
    /// Discount versus reference in bps (positive = below reference).
    pub discount_vs_reference_bps: i64,
    /// Current promo savings per unit in cents (`(normal - sale).max(0)`).
    pub promo_savings_cents: i64,
    /// Active promo view (SKU-wide effective availability), if any.
    #[serde(default)]
    pub promo: Option<PromoView>,
    /// Active promo id, if any.
    #[serde(default)]
    pub promo_id: Option<String>,
    /// Active promo discount in bps, if any.
    #[serde(default)]
    pub promo_discount_bps: Option<u64>,
    /// Active promo end game time in ms, if any.
    #[serde(default)]
    pub promo_end_at_ms: Option<i64>,
    /// Milliseconds until the active promo ends (`>= 0`), if any.
    #[serde(default)]
    pub promo_ends_in_ms: Option<i64>,
    /// Active promo remaining units, if any.
    #[serde(default)]
    pub promo_remaining_qty: Option<u64>,
    /// Active promo raw allocation limit, if any.
    #[serde(default)]
    pub promo_qty_limit: Option<u64>,
    /// Effective units available at the active promo price
    /// (`min(purchasable stock, remaining_qty)`), `None` without a promo.
    #[serde(default)]
    pub promo_available_units: Option<u64>,
    /// Raw tracked retail stock units.
    pub stock_units: u64,
    /// Currently purchasable retail stock units (unique offers exclude
    /// locked/escrowed instances; stacks use tracked stock).
    pub purchasable_stock_units: u64,
    /// Effective units purchasable at the current price
    /// (active promo effective units when a promo applies, else
    /// `purchasable_stock_units`).
    pub effective_available_units: u64,
    /// Whether at least one unit is effectively available.
    pub in_stock: bool,
    /// Purchase lock applied on checkout at the current world time.
    pub delivery_lock_ms: i64,
    /// Always `true` (non-tradables are excluded from the shop catalog).
    pub tradable: bool,
}

/// Paginated shop catalog response payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopCatalogPage {
    /// Page items after filtering and sorting.
    pub items: Vec<ShopCatalogItem>,
    /// Total matching tradable SKUs before pagination.
    pub total: usize,
    /// 1-based page number.
    pub page: usize,
    /// Effective page size.
    pub per_page: usize,
    /// Total pages (`>= 1`).
    pub total_pages: usize,
    /// Facets over all tradable Vault retail SKUs.
    pub facets: ShopCatalogFacets,
}
