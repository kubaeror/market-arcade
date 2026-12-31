//! Complete profile retirement cleanup, quiescence checks and bounded purge.
//!
//! Policy matrix (see `docs/ARCHITECTURE.md` and `docs/API.md`):
//! - Market: cancel all open orders, icebergs and ladders; return escrow.
//! - Exchange: cancel every open offer where the profile is either side
//!   (Exchange offers do not hold escrow; items/cash are validated only at
//!   settlement).
//! - Wanted: cancel open profile ads and refund remaining Vault escrow.
//! - Quiet Desk: cancel/expire every open private deal and release escrow;
//!   drop exposure/depth counters so no leak ticks can target the profile.
//!   Indications/books are platform-managed synthetic liquidity and have no
//!   profile ownership.
//! - Lot House: cancel live profile-owned lots (refunding any highest bidder
//!   and returning items), refund active bids the profile placed on other
//!   live lots and drop the profile from watchers.
//! - Predictions: remove all position rows; open/closed positions are paid
//!   at current CPMM mark from pool cash then reserved house bankroll without
//!   moving prices or charging fees.
//! - Credit: accrue interest, repay from available Vault Balance, release
//!   collateral back to the profile and close the loan; any unpaid secured
//!   debt is booked as bounded House bad debt (no liquidation/notification).
//! - Office / leagues / rivals / watchlist: remove office state, league
//!   membership, active rival assignments and expire open challenges; clear
//!   watchlist alert state. Historical journal/ledger/notifications remain
//!   until the optional retention purge.
//! - Residual cash/escrow is refunded and the profile is marked retired.
//!
//! `purge_retired_profiles(before_ms, limit)` then removes quiesced retired
//! profiles and their per-profile state deterministically; profiles with any
//! remaining open reference are skipped rather than purged unsafely.

mod checks;
mod cleanup;
mod purge;

/// Default retention window for retired profiles before operator purge.
pub const DEFAULT_RETIRED_PROFILE_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1_000;
/// Default operator purge batch limit.
pub const DEFAULT_PURGE_LIMIT: usize = 100;
/// Maximum operator purge batch limit per request.
pub const MAX_PURGE_LIMIT: usize = 500;
