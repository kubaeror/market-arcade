//! Wanted Board fulfillment: atomic item verification/transfer, escrow
//! payout, 30-minute buyer locks, basis = price, tape prints and MIB signals.
//!
//! This module is a thin facade over focused submodules: public entry points
//! and ad expiry (`entry`), deterministic bot matching (`matching`), request
//! validation and payout math (`validation`), settlement orchestration
//! (`settlement`) and progress event hooks (`progress`).

mod entry;
mod matching;
mod progress;
mod settlement;
mod validation;
