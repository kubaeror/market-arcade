//! Agent-to-agent interbank credit market (Task T13): deterministic
//! deposits/lending offers, risk-based secured/unsecured loans, collateral
//! pledge/release, deterministic interest accrual and bounded
//! default/liquidation hooks. Principal and interest are pure transfers
//! between existing accounts — the house credit faucet is never used.

mod collateral;
mod loans;
mod offers;
mod pricing;
mod tick;
mod types;

pub use types::{
    InterbankDrawRequest, InterbankLoan, InterbankOffer, InterbankOfferRequest,
    InterbankRepayRequest, InterbankState, MAX_INTERBANK_LOANS, MAX_INTERBANK_OFFERS,
};
