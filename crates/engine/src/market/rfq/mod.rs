//! Config-gated RFQ / dark-pool block trading (Task T39).
//!
//! Requests are visible to authenticated accounts, quotes remain dark (visible
//! only to the requester and quoting provider) until execution, and execution
//! settles atomically through the standard fill pipeline with OTC tape
//! attribution (`related_ids` carry `rfq_request:*` / `rfq_quote:*` /
//! `rfq_trade:*`) and explicit receipt fields. Disabled config (`rfq.enabled =
//! false`) rejects every operation and never creates state, snapshot fields or
//! API deltas.

mod execute;
mod lifecycle;
mod types;

pub use types::{
    MAX_RFQ_QUOTES, MAX_RFQ_REQUESTS, MAX_RFQ_TRADES, MAX_RFQ_VIEW_QUOTES, MAX_RFQ_VIEW_REQUESTS,
    MAX_RFQ_VIEW_TRADES, RfqExecutionOutcome, RfqQuote, RfqQuoteInput, RfqQuoteView, RfqRequest,
    RfqRequestInput, RfqRequestView, RfqState, RfqTrade, RfqTradeView, RfqView,
};
