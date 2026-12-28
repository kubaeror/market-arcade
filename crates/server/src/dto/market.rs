//! Market, tape, candle and advanced-order response DTOs.

use engine::items::stickers::StickerPreview;
use engine::market::requests::OrderRequest;
use engine::market::views::TradeView;
use engine::market::{
    BasketExecuteResult, BasketPreview, CancelLadderOutcome, CancelOrderOutcome, Candle,
    IcebergView, IndicativeBook, LadderPreview, LadderView, MarketDepthBook, MarketOrderSelection,
    MarketQuote, OrderBookView, OrderPreview, OrderView, PlaceLadderOutcome, PlaceOrderOutcome,
};
use engine::tape::{TapeEntry, TapePage, TapeRollup};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Additive T36 Market order request body: legacy [`OrderRequest`] fields
/// plus optional selection/generation/slippage/price-cap guards.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketOrderRequestDto {
    /// Legacy order request fields flattened at the JSON top level.
    #[serde(flatten)]
    pub order: OrderRequest,
    /// Optional expected liquidity book/quote generation guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<u64>,
    /// Optional maximum slippage versus best opposite price in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_slippage_bps: Option<i64>,
    /// Optional maximum fill price cap in cents (buy orders).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_price_cents: Option<i64>,
    /// Optional minimum fill price floor in cents (sell orders).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_price_cents: Option<i64>,
}

impl MarketOrderRequestDto {
    /// Builds the additive engine selection guard struct.
    #[must_use]
    pub fn selection(&self) -> MarketOrderSelection {
        MarketOrderSelection {
            expected_generation: self.expected_generation,
            max_slippage_bps: self.max_slippage_bps,
            max_price_cents: self.max_price_cents,
            min_price_cents: self.min_price_cents,
        }
    }
}

/// One SKU summary card returned by `GET /api/market/items`.
#[derive(Debug, Clone, Serialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct MarketItemSummary {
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
    /// Rarity color (`#rrggbb`).
    pub rarity_color: String,
    /// Collection id.
    pub collection: Option<String>,
    /// Collection display name.
    pub collection_name: Option<String>,
    /// Wear code for unique skins.
    pub wear: Option<String>,
    /// Wear display name for unique skins.
    pub wear_name: Option<String>,
    /// Edition for unique skins.
    pub edition: Option<String>,
    /// SKU kind (`unique_skin_variant` or `stackable`).
    pub kind: String,
    /// Whether quantity-based.
    pub stackable: bool,
    /// Whether the SKU is a floatless unique variant (suppresses false
    /// `0.0000` floats/range badges/percentiles).
    pub floatless: bool,
    /// Image filename under `/images/`.
    pub image: String,
    /// Liquidity tier (`high`, `medium`, `low`).
    pub liquidity_tier: String,
    /// Catalog tags.
    pub tags: Vec<String>,
    /// Provenance bucket.
    pub provenance_class: String,
    /// Provenance eligibility flag.
    pub provenance_eligible: bool,
    /// Variant minimum float in micro-units.
    pub min_float_micro: Option<i64>,
    /// Variant maximum float in micro-units.
    pub max_float_micro: Option<i64>,
    /// Catalog seed price in cents.
    pub seed_price_cents: i64,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// FVM confidence in bps.
    pub confidence_bps: i64,
    /// Last trade price in cents.
    pub last_price_cents: Option<i64>,
    /// Best bid in cents.
    pub best_bid_cents: Option<i64>,
    /// Aggregate public quantity resting at the best bid (units). `None` when
    /// the bid side is empty.
    pub best_bid_qty: Option<u64>,
    /// Best ask in cents.
    pub best_ask_cents: Option<i64>,
    /// Aggregate public quantity resting at the best ask (units). `None`
    /// when the ask side is empty.
    pub best_ask_qty: Option<u64>,
    /// Mid price in cents.
    pub mid_cents: Option<i64>,
    /// Spread in bps of mid.
    pub spread_bps: Option<i64>,
    /// 24h price change in bps.
    pub change_24h_bps: Option<i64>,
    /// 7d price change in bps.
    pub change_7d_bps: Option<i64>,
    /// 24h volume in units.
    pub volume_24h_qty: u64,
    /// 24h gross volume in cents.
    pub volume_24h_gross_cents: i64,
    /// Sparkline closes (oldest to newest).
    pub sparkline: Vec<i64>,
    /// Best ask discount versus reference in bps (positive = cheaper).
    pub discount_vs_reference_bps: Option<i64>,
    /// Demand meta placeholder (Task 6 fills this; currently `null`).
    pub demand: Value,
    /// Representative cheapest-ask instance float in micro-units, if any.
    pub preview_float_micro: Option<i64>,
    /// Representative cheapest-ask float percentile within variant range in
    /// bps (`0` = variant min, `10_000` = variant max, half-up).
    pub preview_float_percentile_bps: Option<i64>,
    /// Best rare-float tier key for the representative float (`min_float`,
    /// `top_0_01_pct`, `top_0_1_pct`, `top_1_pct`, `top_5_pct`,
    /// `top_10_pct`) when applicable.
    pub preview_float_tier: Option<String>,
    /// Deterministic rare-float achievement badges for the representative
    /// float (`FloatRarity::badges` naming).
    pub preview_float_badges: Vec<String>,
    /// Representative cheapest-ask wear code (falls back to SKU wear).
    pub preview_wear: Option<String>,
    /// Representative cheapest-ask edition code (falls back to SKU edition).
    pub preview_edition: Option<String>,
    /// Applied sticker previews on the representative cheapest-ask instance.
    pub preview_stickers: Vec<StickerPreview>,
    /// Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for
    /// knives, gloves and agents).
    pub sticker_slots: u8,
    /// Remaining legal sticker slots for the representative instance (or SKU
    /// maximum when no preview instance exists).
    pub sticker_slots_free: u8,
    /// Purchase/delivery lock applied to fills at the current world time.
    pub delivery_lock_ms: i64,
    /// Whether the current price carries the Vault promo-purchase guard.
    pub promo_purchase: bool,
    /// Whether SKU + quantity order lines are accepted (stackable or floatless
    /// unique), mirroring the Vault `bulk_purchasable` predicate.
    pub bulk_purchasable: bool,
    /// Source tag of the best executable bid offer (when present).
    pub best_bid_source: Option<String>,
    /// Source tag of the best executable ask offer (when present).
    pub best_ask_source: Option<String>,
    /// Total executable bid depth units in the capped top depth.
    pub bid_depth_units: u64,
    /// Total executable ask depth units in the capped top depth.
    pub ask_depth_units: u64,
    /// Number of executable bid price levels in the capped top depth.
    pub bid_level_count: u64,
    /// Number of executable ask price levels in the capped top depth.
    pub ask_level_count: u64,
    /// Number of executable offers visible in the capped top depth.
    pub offer_count: u64,
}

/// Response for `GET /api/market/items`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketItemsResponse {
    /// Page of SKU summaries.
    pub items: Vec<MarketItemSummary>,
    /// Total matching SKUs before pagination.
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
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Lightweight variant row on the item detail page.
#[derive(Debug, Clone, Serialize)]
pub struct MarketVariantSummary {
    /// Variant SKU id.
    pub sku: String,
    /// Display name.
    pub name: String,
    /// Wear code.
    pub wear: Option<String>,
    /// Edition.
    pub edition: Option<String>,
    /// Image filename.
    pub image: String,
    /// Catalog seed price.
    pub seed_price_cents: i64,
    /// Reference price.
    pub reference_price_cents: i64,
    /// FVM.
    pub fvm_cents: i64,
    /// Last trade price.
    pub last_price_cents: Option<i64>,
    /// Best bid.
    pub best_bid_cents: Option<i64>,
    /// Best ask.
    pub best_ask_cents: Option<i64>,
    /// Provenance eligibility.
    pub provenance_eligible: bool,
}

/// Response for `GET /api/market/items/{sku}`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketItemDetail {
    /// Summary card fields.
    #[serde(flatten)]
    pub item: MarketItemSummary,
    /// Base item description.
    pub description: Option<String>,
    /// All variants sharing the base item.
    pub variants: Vec<MarketVariantSummary>,
    /// Recent public prints for this SKU (newest first).
    pub recent_trades: Vec<TapeEntry>,
    /// Full quote/statistics block.
    pub stats: MarketQuote,
    /// Analyst 7-day consensus snapshot (Task 9), if available.
    pub consensus: Option<engine::world_events::ConsensusSnapshot>,
    /// Display-only deterministic indicative Market Maker depth (omitted when
    /// `market_maker.enabled` is false or simulation-backed account liquidity
    /// is enabled).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indicative_book: Option<IndicativeBook>,
    /// Bounded executable account-owned depth book with owner labels/sources.
    pub executable_book: MarketDepthBook,
    /// Public T38/T39 order profile flags/fees for ticket controls.
    pub order_profile: MarketOrderProfileResponse,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/market/items/{sku}/book`.
#[derive(Debug, Clone, Serialize)]
pub struct OrderBookResponse {
    /// Book view fields.
    #[serde(flatten)]
    pub book: OrderBookView,
    /// Display-only deterministic indicative Market Maker depth (omitted when
    /// `market_maker.enabled` is false or simulation-backed account liquidity
    /// is enabled).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indicative_book: Option<IndicativeBook>,
    /// Bounded executable account-owned depth book with owner labels/sources.
    pub executable_book: MarketDepthBook,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/market/items/{sku}/candles`.
#[derive(Debug, Clone, Serialize)]
pub struct CandlesResponse {
    /// SKU id.
    pub sku: String,
    /// Interval key (`5m`, `1h`, `1d`).
    pub interval: String,
    /// Tick length in game milliseconds.
    pub tick_ms: i64,
    /// Candles oldest-first.
    pub items: Vec<Candle>,
    /// Current reference price in cents.
    pub reference_price_cents: i64,
    /// Current FVM in cents.
    pub fvm_cents: i64,
    /// Effective candle limit (1..=500).
    pub limit: usize,
    /// Opaque cursor for the next older candle page, when more remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Effective rollup/downsample bucket width in base-interval units:
    /// for `5m` and `1h` this is world ticks (hour native = `3600000/tick_ms`,
    /// e.g. `12` at 5m ticks); for `1d` this is day-index units (`1` = native).
    pub rollup_bucket_ticks: u64,
    /// Number of native candles aggregated into `items`.
    pub source_count: usize,
    /// Exact summed volume (units) over returned candles.
    pub volume_qty: u64,
    /// Exact summed gross volume (cents) over returned candles.
    pub volume_gross_cents: i64,
    /// Exact summed trade count over returned candles.
    pub trades: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/tape`.
#[derive(Debug, Clone, Serialize)]
pub struct TapeResponse {
    /// Print entries newest first.
    pub items: Vec<TapeEntry>,
    /// Total matching prints.
    pub total: usize,
    /// Cursor for the next older page.
    pub next_cursor: Option<u64>,
    /// Effective page limit (1..=200).
    pub limit: usize,
    /// Requested tape rollup bucket width in milliseconds, when requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rollup_bucket_ms: Option<i64>,
    /// Exact bounded rollup buckets (oldest first) when requested.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rollups: Vec<TapeRollup>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

impl From<TapePage> for TapeResponse {
    fn from(page: TapePage) -> Self {
        Self {
            items: page.items,
            total: page.total,
            next_cursor: page.next_cursor,
            limit: 0,
            rollup_bucket_ms: None,
            rollups: Vec::new(),
            revision: 0,
            world_time_ms: 0,
        }
    }
}

/// Flattened preview response envelope.
#[derive(Debug, Clone, Serialize)]
pub struct OrderPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Preview fields flattened at top level.
    #[serde(flatten)]
    pub preview: OrderPreview,
}

/// Flattened order placement response envelope.
#[derive(Debug, Clone, Serialize)]
pub struct PlaceOrderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Order, iceberg and trades flattened at top level.
    #[serde(flatten)]
    pub outcome: PlaceOrderOutcome,
}

/// Flattened order cancellation response.
#[derive(Debug, Clone, Serialize)]
pub struct CancelOrderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Cancellation fields flattened.
    #[serde(flatten)]
    pub outcome: CancelOrderOutcome,
}

/// Flattened ladder preview response.
#[derive(Debug, Clone, Serialize)]
pub struct LadderPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Ladder preview fields flattened.
    #[serde(flatten)]
    pub preview: LadderPreview,
}

/// Flattened ladder creation response.
#[derive(Debug, Clone, Serialize)]
pub struct PlaceLadderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Ladder outcome fields flattened.
    #[serde(flatten)]
    pub outcome: PlaceLadderOutcome,
}

/// Flattened ladder cancellation response.
#[derive(Debug, Clone, Serialize)]
pub struct CancelLadderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Ladder cancellation fields flattened.
    #[serde(flatten)]
    pub outcome: CancelLadderOutcome,
}

/// Flattened basket preview response.
#[derive(Debug, Clone, Serialize)]
pub struct BasketPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Basket preview fields flattened.
    #[serde(flatten)]
    pub preview: BasketPreview,
}

/// Flattened basket execution response.
#[derive(Debug, Clone, Serialize)]
pub struct BasketExecuteResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Basket execution fields flattened.
    #[serde(flatten)]
    pub result: BasketExecuteResult,
}

/// Response for `GET /api/market/orders`.
#[derive(Debug, Clone, Serialize)]
pub struct MyOrdersResponse {
    /// Orders matching the status filter (newest first).
    pub items: Vec<OrderView>,
    /// Number of returned orders.
    pub total: usize,
    /// Owner's ladders (newest first).
    pub ladders: Vec<LadderView>,
    /// Owner's iceberg groups (newest first).
    pub icebergs: Vec<IcebergView>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// One catalog facet count option.
#[derive(Debug, Clone, Serialize)]
pub struct FacetCategory {
    /// Category id used by filters.
    pub id: String,
    /// Display name.
    pub name: String,
    /// URL-safe slug.
    pub slug: String,
    /// Display order.
    pub order: u32,
    /// Number of SKUs in this category.
    pub count: usize,
}

/// One rarity facet option.
#[derive(Debug, Clone, Serialize)]
pub struct FacetRarity {
    /// Rarity id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `#rrggbb` color.
    pub color: String,
    /// Sort tier.
    pub tier: i64,
    /// Number of SKUs with this rarity.
    pub count: usize,
}

/// Generic id/name/count facet option.
#[derive(Debug, Clone, Serialize)]
pub struct FacetOptionCount {
    /// Filter id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Number of SKUs matching this option.
    pub count: usize,
}

/// Response for `GET /api/catalog/lookup`.
#[derive(Debug, Clone, Serialize)]
pub struct CatalogLookupResponse {
    /// Requested SKU summaries in request order (known SKUs only).
    pub items: Vec<MarketItemSummary>,
    /// Requested SKU ids that are not present in the loaded catalog.
    pub missing: Vec<String>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/market/facets`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketFacetsResponse {
    /// Category options in display order.
    pub categories: Vec<FacetCategory>,
    /// Rarity options.
    pub rarities: Vec<FacetRarity>,
    /// Collection options.
    pub collections: Vec<FacetOptionCount>,
    /// Wear options (`fn`, `mw`, `ft`, `ww`, `bs`).
    pub wears: Vec<FacetOptionCount>,
    /// Edition options (`normal`, `stattrak`, `souvenir`).
    pub editions: Vec<FacetOptionCount>,
    /// Sticker type options (`sticker_type:<id>` tags), sorted by count then id.
    pub sticker_types: Vec<FacetOptionCount>,
    /// Sticker effect options (`effect:<id>` tags), sorted by count then id.
    pub sticker_effects: Vec<FacetOptionCount>,
    /// Sticker tournament options (`tournament:<id>` tags), sorted by count then id.
    pub tournaments: Vec<FacetOptionCount>,
    /// Sticker team options (`team:<id>` tags), sorted by count then id.
    pub teams: Vec<FacetOptionCount>,
    /// Total SKUs in the loaded catalog.
    pub total_skus: usize,
    /// Catalog semantic version.
    pub catalog_version: String,
}

/// One mover row for the public ticker/movers endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct MarketMover {
    /// SKU id.
    pub sku: String,
    /// Display name.
    pub name: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Image filename.
    pub image: String,
    /// Representative unit price in cents (last trade else FVM).
    pub price_cents: i64,
    /// Last trade price in cents.
    pub last_price_cents: Option<i64>,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// 24h change in bps.
    pub change_24h_bps: Option<i64>,
    /// 7d change in bps.
    pub change_7d_bps: Option<i64>,
    /// 24h volume in units.
    pub volume_24h_qty: u64,
    /// Recent candle close sparkline (oldest to newest).
    pub sparkline: Vec<i64>,
}

/// Response for `GET /api/market/order-profile` (T38/T39 feature flags,
/// fee/friction config and selected trade-hold profile).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize)]
pub struct MarketOrderProfileResponse {
    /// Advanced order kinds/fee schedule enabled.
    pub advanced_orders_enabled: bool,
    /// Pegged/relative quote orders enabled.
    pub pegged_orders_enabled: bool,
    /// Stop/stop-limit orders enabled.
    pub stop_orders_enabled: bool,
    /// Trailing stops enabled.
    pub trailing_stop_enabled: bool,
    /// Maker fee rate in bps.
    pub maker_fee_bps: u64,
    /// Taker fee rate in bps.
    pub taker_fee_bps: u64,
    /// Maker rebate rate in bps.
    pub maker_rebate_bps: u64,
    /// Base submission latency in ticks.
    pub latency_ticks: u32,
    /// Maximum submission latency in ticks.
    pub max_latency_ticks: u32,
    /// Maximum open working orders per account.
    pub max_working_orders_per_agent: u16,
    /// Maximum pending queue depth per price level.
    pub max_queue_depth_per_level: u32,
    /// Pending queue TTL in ticks.
    pub queue_ttl_ticks: u32,
    /// Selected trade-hold profile id.
    pub trade_hold_profile: String,
    /// Selected trade-hold duration in game milliseconds.
    pub trade_hold_ms: u64,
    /// Maximum pegged offset in bps.
    pub max_pegged_offset_bps: u64,
    /// Maximum stop slippage in bps.
    pub max_stop_slippage_bps: u64,
    /// Trigger evaluation interval in ticks.
    pub trigger_check_interval_ticks: u64,
    /// RFQ/dark-pool feature flag (T39).
    pub rfq_enabled: bool,
    /// Streaming order-book feature flag (T39).
    pub stream_enabled: bool,
    /// RFQ caps for clients (T39).
    pub rfq: MarketRfqConfigView,
    /// Stream caps for clients (T39).
    pub stream: MarketStreamConfigView,
}

/// Public RFQ capability/cap summary.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqConfigView {
    /// Maximum open requests per account.
    pub max_open_requests_per_agent: u8,
    /// Request TTL in ticks.
    pub request_ttl_ticks: u32,
    /// Minimum quote size units.
    pub min_quote_size_units: u64,
    /// Maximum quote size units.
    pub max_quote_size_units: u64,
    /// Maximum quotes per request.
    pub max_quotes_per_request: u8,
    /// Price improvement cap in bps.
    pub price_improvement_cap_bps: u64,
    /// Maximum exposure in cents.
    pub exposure_cap_cents: i64,
}

/// Public streaming capability/cap summary.
#[derive(Debug, Clone, Serialize)]
pub struct MarketStreamConfigView {
    /// Maximum queue events.
    pub max_queue_events: u32,
    /// Event TTL in ticks.
    pub event_ttl_ticks: u32,
    /// Maximum events per tick.
    pub max_events_per_tick: u32,
    /// Heartbeat interval ticks.
    pub heartbeat_ticks: u32,
}

/// Response for `GET /api/market/rfq`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqViewResponse {
    /// Viewer-scoped RFQ view fields.
    #[serde(flatten)]
    pub view: engine::market::rfq::RfqView,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `POST /api/market/rfq/requests`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqRequestResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Created/replayed request view.
    pub request: engine::market::rfq::RfqRequestView,
}

/// Response for RFQ quote create/cancel.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqQuoteResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Quote view.
    pub quote: engine::market::rfq::RfqQuoteView,
}

/// Response for RFQ quote acceptance.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqAcceptResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Executed RFQ trade receipt.
    pub trade: engine::market::rfq::RfqTradeView,
    /// Public fill attribution view (also printed to the Global Tape).
    pub fill: TradeView,
}

/// Response for deterministic SOR preview.
#[derive(Debug, Clone, Serialize)]
pub struct MarketSorPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Deterministic fee-net route preview.
    pub preview: engine::market::sor::SorPreview,
}

/// Response for `GET /api/market/movers`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketMoversResponse {
    /// Requested per-side limit.
    pub limit: usize,
    /// Top gainers by 24h change (descending).
    pub gainers: Vec<MarketMover>,
    /// Top losers by 24h change (most negative first).
    pub losers: Vec<MarketMover>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
