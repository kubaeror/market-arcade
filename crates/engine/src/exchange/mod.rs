//! Exchange (partners, offer builder, inbox, settlement) and OTC block desks.

pub mod offer_quote;
pub mod offers;
pub mod otc;
pub mod partners;
pub mod seed;
pub mod settlement;
pub mod state;
pub mod trade;

pub use otc::{DESK_LIQUIDITY, DESK_WHALE, OtcDeskInfo, OtcExecution, OtcQuote, OtcQuoteRequest};
pub use partners::{
    PARTNER_RECEIVE_CAP_BPS, PartnerInfo, PartnerInventoryItem, PartnerItemSide, list_partners,
    model_multiplier_bps, partner_inventory, partner_line_value_cents, partner_name,
    resolve_partner,
};
pub use seed::{ensure_trade_desk_assortment, seed_secondary_venues};
pub use state::{
    ExchangeLineQuote, ExchangeOffer, ExchangeOfferRequest, ExchangePreview, ExchangeSettlement,
    ExchangeState, OfferInitiator, OfferStatus, OtcState, OtcTradeRecord, PartnerDecision,
    PartnerModel, PartnerRef,
};
pub use trade::{
    TradeFacetCount, TradeFacets, TradeInventoryItem, TradeInventoryPage, TradeQuery, TradeSort,
    TradeStickerPreview, query_trade_inventory, trade_inventory_all,
};

pub use crate::venues::StackLine;
