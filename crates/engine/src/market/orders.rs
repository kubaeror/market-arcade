//! Single-order lifecycle modules: parsing, preview, matching execution and
//! cancellation for limit, market (IOC) and iceberg orders.

mod cancel;
mod execute;
pub(crate) use execute::OrderAtomicityAbort;
mod finalize;
mod history;
pub(crate) mod parse;
pub(crate) mod preview;
pub(crate) mod taker;

pub(crate) use parse::order_price_limit;
