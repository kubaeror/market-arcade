//! Task T57 config-gated narrative, regulatory and esports tournament event
//! markets. Events are scheduled deterministically from `events.json`
//! templates, apply bounded demand/supply/attention effects (no money or item
//! minting), and resolve deterministic YES/NO outcomes at their scheduled
//! time. YES resolutions publish a linked `WorldEvent` kind so T45 event
//! instruments settle through their real escrow/ledger path; prediction
//! markets using the `market_event_outcome` resolver read persisted
//! resolutions through the normal prediction settlement/escrow path.
//!
//! Disabled worlds leave state, snapshots and content-driven prediction
//! templates unchanged. All state is bounded and omitted from snapshots while
//! empty. No wall clock, OS RNG or network is used.

mod effects;
mod resolve;
mod types;

pub use types::{
    MAX_MARKET_EVENT_RESOLUTIONS, MAX_MARKET_EVENTS_HISTORY, MAX_MARKET_EVENTS_LIVE,
    MarketEventResolutionRecord, MarketEventRuntime, MarketEventView, MarketEventsState,
    MarketEventsView,
};
