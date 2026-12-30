//! Task T45 config-gated index-basket and event-linked derivative instruments.
//!
//! Instruments are fully escrow-backed binary contracts settled in Vault
//! Balance: the issuer locks deterministic collateral, traders buy/sell YES/NO
//! shares through the existing integer CPMM math, fees route to the House
//! Treasury, and settlement pays winning shares from pool cash + collateral
//! and returns any residual to the issuer. Every cash leg uses the existing
//! ledger/accounts so money supply is conserved. The entire module is disabled
//! by default (`simulation.instruments.enabled = false`): creation/trading
//! return [`WorldError::InstrumentDisabled`], state stays empty and snapshots
//! omit the `instruments` field. T57 event/tournament markets can create
//! event-linked contracts and feed deterministic oracle outcomes through
//! [`World::set_instrument_oracle_outcome`].

mod cpmm;
mod settle;
mod trade;
mod types;

pub use cpmm::instrument_basket_value_cents;
pub use types::{
    Instrument, InstrumentEvent, InstrumentKind, InstrumentLeg, InstrumentPosition,
    InstrumentPricePoint, InstrumentResolution, InstrumentStatus, InstrumentTradePreview,
    InstrumentTradeRequest, InstrumentTradeResult, InstrumentsState, MAX_INSTRUMENT_EVENT_KIND_LEN,
    MAX_INSTRUMENT_EVENTS, MAX_INSTRUMENT_POSITIONS, MAX_INSTRUMENT_PRICE_HISTORY,
};
