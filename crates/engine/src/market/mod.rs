//! Deterministic Market subsystem: order books, matching, advanced orders
//! (ladder, iceberg, basket), valuation hooks, candles and public queries.

pub mod advanced;
pub mod backed;
pub mod basket;
pub mod book;
pub mod book_index;
pub mod candles;
pub mod escrow;
pub mod iceberg;
pub mod indicative;
pub mod ladder;
mod ladder_parse;
pub mod liquidity;
pub mod matching;
pub mod order_state;
pub mod orders;
pub mod pricebook;
pub mod queries;
pub mod query_views;
pub mod requests;
pub mod rfq;
pub mod seed;
pub mod settlement;
pub mod sor;
pub mod state;
pub mod stream;
pub mod tick;
pub mod views;

pub use backed::{
    BACKED_MARKET_MAKER_SOURCE, MARKET_MAKER_ACTOR_ID, MARKET_MAKER_SEED_SOURCE,
    MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS, MarketMakerVenueState, MarketMakerVenueStatus,
    MarketMakerVenueSummary,
};
pub use book::{
    aggregate_levels, aggregate_levels_with_stats, best_bid_ask, iceberg_view, ladder_view,
    level_order_ids, level_owners, mid_and_spread, order_view,
};
pub use book_index::{BookLevelOwner, BookQueryStats, MarketBookIndex, OrderSource};
pub use indicative::{
    INDICATIVE_SOURCE, IndicativeBook, IndicativeConfidence, IndicativeLevel, IndicativeSide,
    MAX_INDICATIVE_LEVELS,
};
pub use liquidity::{
    LIQUIDITY_DESK_SOURCE, LiquidityBackingSummary, LiquidityBook, LiquidityDesk,
    LiquidityQuoteLevel, LiquidityRequoteReport, LiquidityState, QuoteMandate,
    is_liquidity_quote_id,
};
pub use pricebook::{
    AppliedPriceBook, PRICEBOOK_STALE_AFTER_MS, PriceBookApplyOutcome, PriceBookFallbackCounts,
    pricebook_age_ms, pricebook_fetched_at_ms, pricebook_is_stale_at,
};
pub use queries::{MarketPriceCore, ScreenerQuoteCore};
pub use query_views::*;
pub use requests::{
    BasketLegRequest, BasketRequest, LadderRequest, MarketOrderSelection, OrderRequest,
    RequestOrderKind,
};
pub use state::{
    Candle, Iceberg, IcebergStatus, Ladder, LadderDistribution, MAX_INDEX_UNIVERSE,
    MAX_TOUCHED_SKU_STATES, MarketState, Order, OrderEscrow, OrderKind, OrderSide, OrderStatus,
    PegMeta, PendingOrderMeta, RecentTrade, SeedInfo, SeedMap, SkuMarketState, StopTriggerMeta,
    TriggerReference,
};
pub use views::*;
