//! Vault Predictions (design §22.1): deterministic binary YES/NO markets
//! created from content templates, integer CPMM trading in Vault Balance,
//! automatic deterministic resolution and a private-free Prediction Tape.
//! Predictions never create Global Tape prints or touch Steam Price.

mod cpmm;
mod resolve;
mod state;
mod tick;
mod trade;

pub use cpmm::{
    PRICE_SHARE_MICRO, buy_quote, isqrt_u128, micro_to_cents, position_value_cents, sell_quote,
};
pub use resolve::Resolution;
pub use state::*;
