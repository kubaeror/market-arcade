//! Section builders for the committed config content envelope.
//!
//! Section mapping:
//! - [`core`]: identity, units, clock, session, locks, difficulty, comments
//! - [`market`]: market, valuation, `market_maker`, crafting
//! - [`venues`]: vault, promos, booms, `quiet_desk`, `lot_house`, armory
//! - [`economy`]: credit, predictions, leagues, provenance, lockers, bots,
//!   fees, `risk_caps`
//! - [`simulation`]: simulation contract

use super::Config;
use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

#[path = "../config_helpers.rs"]
mod config_helpers;

mod core;
mod economy;
mod market;
mod simulation;
mod venues;

/// Builds the committed config content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Config> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Config {
            game: core::game(),
            currency: core::currency(),
            units: core::units(),
            clock: core::clock(),
            session: core::session(),
            locks: core::locks(),
            market: market::market(),
            difficulty: core::difficulty(),
            vault: venues::vault(),
            promos: venues::promos(),
            booms: venues::booms(),
            quiet_desk: venues::quiet_desk(),
            lot_house: venues::lot_house(),
            armory: venues::armory(),
            credit: economy::credit(),
            predictions: economy::predictions(),
            leagues: economy::leagues(),
            provenance: economy::provenance(),
            lockers: economy::lockers(),
            bots: economy::bots(),
            fees: economy::fees(),
            risk_caps: economy::risk_caps(),
            valuation: market::valuation(),
            market_maker: market::market_maker(),
            crafting: market::crafting(),
            simulation: simulation::simulation(),
            comments: core::comments(),
        },
    }
}

/// Serializes the config envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("config serializes")
}
