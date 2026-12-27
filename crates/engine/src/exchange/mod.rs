//! Exchange (partners, offer builder, inbox, settlement) and OTC block desks.

pub mod offer_quote;
pub mod offers;
pub mod otc;
pub mod partners;
pub mod seed;
pub mod settlement;
pub mod shop_trade;
pub mod state;
pub mod trade;

pub use otc::{DESK_LIQUIDITY, DESK_WHALE, OtcDeskInfo, OtcExecution, OtcQuote, OtcQuoteRequest};
pub use partners::{
    PARTNER_INVENTORY_MAX_ITEMS, PARTNER_PAGE_DEFAULT_LIMIT, PARTNER_PAGE_MAX_LIMIT,
    PARTNER_RECEIVE_CAP_BPS, PartnerInfo, PartnerInventoryItem, PartnerItemSide, PartnerPage,
    list_partners, list_partners_page, model_multiplier_bps, partner_inventory,
    partner_line_value_cents, partner_name, resolve_partner,
};
pub use seed::{
    backfill_trade_desk_assortment, ensure_partner_bot_assortment, ensure_trade_desk_assortment,
    seed_secondary_venues,
};
pub use shop_trade::{
    ShopCatalogFacets, ShopCatalogItem, ShopCatalogPage, ShopCatalogQuery, ShopCatalogSort,
    ShopFacetCount, ShopGiveLineView, ShopGiveStackLine, ShopGivenStackResult, ShopReceiveLine,
    ShopReceiveLineView, ShopReceivedLineResult, ShopTradeIssue, ShopTradePreview,
    ShopTradeRequest, ShopTradeResult, ShopTradeStackResult, query_shop_catalog, shop_catalog_item,
};
pub use state::{
    ExchangeLineQuote, ExchangeOffer, ExchangeOfferRequest, ExchangePreview, ExchangeSettlement,
    ExchangeState, OfferInitiator, OfferStatus, OtcState, OtcTradeRecord, PartnerDecision,
    PartnerModel, PartnerRef,
};
pub use trade::{
    TradeFacetCount, TradeFacets, TradeFavoriteToggleResult, TradeInventoryItem,
    TradeInventoryPage, TradeQuery, TradeSelectBudgetRequest, TradeSelectBudgetResponse, TradeSort,
    TradeStickerPreview, TradeSuggestRequest, TradeSuggestResponse, TradeSuggestion,
    query_trade_inventory, select_trade_within_budget, suggest_trade_offers, trade_inventory_all,
};

pub use crate::venues::StackLine;
