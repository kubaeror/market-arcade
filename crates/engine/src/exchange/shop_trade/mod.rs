//! Vault Shop trade mode: immediate atomic give-inventory ↔ Vault-retail
//! trade with read-only preview, `TradeDesk` receive valuation (83% FVM + A-1
//! promo-purchase cost-basis guard), promo-aware retail receive pricing,
//! Vault-Balance-only top-up, no excess payout and a tradable shop catalog.

mod catalog;
mod execute;
mod plan;
mod types;

pub use catalog::{query_shop_catalog, shop_catalog_item};
pub use types::{
    ShopCatalogFacets, ShopCatalogItem, ShopCatalogPage, ShopCatalogQuery, ShopCatalogSort,
    ShopFacetCount, ShopGiveLineView, ShopGiveStackLine, ShopGivenStackResult, ShopReceiveLine,
    ShopReceiveLineView, ShopReceivedLineResult, ShopTradeIssue, ShopTradePreview,
    ShopTradeRequest, ShopTradeResult, ShopTradeStackResult,
};
