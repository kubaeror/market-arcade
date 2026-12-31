//! Task T10: unified settlement transfers, recipient credit and conservation.
//!
//! Every cash leg in a settlement must move real money between existing
//! accounts: recipient balances/net worth increase immediately, fees are
//! credited to the house, no top-up vanishes, and total cash is conserved.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "settlement_transfers/support.rs"]
mod support;

#[path = "settlement_transfers/venue_and_market_fees.rs"]
mod venue_and_market_fees;

#[path = "settlement_transfers/exchange_and_quiet_settlements.rs"]
mod exchange_and_quiet_settlements;

#[path = "settlement_transfers/wanted_lots_and_randomized.rs"]
mod wanted_lots_and_randomized;

#[path = "settlement_transfers/public_labels_and_non_profile_actors.rs"]
mod public_labels_and_non_profile_actors;
