//! Market read queries: quotes/stats, order book views, candles aggregation
//! and owner order/ladder listings.

mod books;
mod candles;
mod orders;
mod quotes;

#[allow(unused_imports)]
pub(crate) use quotes::QuoteCore;
pub use quotes::{MarketPriceCore, ScreenerQuoteCore};
