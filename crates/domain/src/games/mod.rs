//! Serializable games case artifact (`data/games.json`) and pure validation.
//!
//! The artifact contains the fixed season calendar, the 100 explicit game case
//! definitions (drop tables, prices, EV/RTP metadata, pool/rarity/family
//! metadata) and game-owned cosmetic progression definitions. This module
//! performs no I/O: callers read the JSON text or decoded value and pass the
//! catalog/content references to the pure validators below.

mod event_tags;
mod progression;
mod types;
mod validate;

use crate::error::DomainError;
use crate::pricebook::{ALLOWED_VERSIONS, Availability, PriceBookEntry};

pub use event_tags::{event_tag_policy, validate_games_event_tags};
pub use types::{
    AchievementCounter, BattleMode, ELIGIBLE_GAME_CATEGORIES, EventTagPolicy,
    GAME_ACHIEVEMENT_COUNT, GAME_BATTLE_MAX_CASES, GAME_BATTLE_MAX_OPPONENTS, GAME_CASE_BULK_MAX,
    GAME_CASE_DROP_MAX_ENTRIES, GAME_EVENT_MIN_DURATION_MS, GAME_FEED_LIMIT,
    GAME_FEED_MIN_VALUE_CENTS, GAME_HISTORY_LIMIT, GAME_HISTORY_RECORD_MAX_BYTES, GAME_MAX_TITLES,
    GAME_MIN_ALWAYS_PURCHASABLE, GAME_MISSIONS_PER_SEASON, GAME_PASS_TIER_COUNT,
    GAME_PREFERENCES_MAX_FAVORITES, GAME_RARITY_TIERS, GAME_RESULT_ACTION_MAX_ITEMS,
    GAME_SEASON_COUNT, GAME_SEASON_DAYS, GAME_STANDARD_TOP_CHANCE_BPS,
    GAME_UPGRADER_HOUSE_EDGE_BPS, GAME_UPGRADER_MAX_CHANCE_BPS, GAME_UPGRADER_MAX_STAKE_UNITS,
    GAME_UPGRADER_MAX_STEPS, GAME_UPGRADER_MIN_RAW_CHANCE_BPS, GAME_WIRE_MAX_BYTES,
    GAMES_SCHEMA_VERSION, GAMES_VERSION, GameAchievementDef, GameCaseDef, GameCaseFamily,
    GameCaseRarity, GameCaseTheme, GameDropEntry, GameMissionDef, GameTitleDef, GameTitleKind,
    GamesArtifact, MissionCounter, PRICE_BASIS_LIVE_MEDIAN, PassTierDef, PoolType, SeasonDef,
    SeasonTheme,
};
pub use validate::{validate_games_artifact, validate_games_catalog_refs};

/// Parses games artifact JSON text without performing any I/O.
///
/// Decoding only: unknown fields are rejected by serde and schema/semantic
/// invariants are checked separately by [`validate_games_artifact`].
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the JSON is malformed, misses a
/// required field or carries an unknown field.
pub fn parse_games_artifact(text: &str) -> Result<GamesArtifact, DomainError> {
    serde_json::from_str::<GamesArtifact>(text)
        .map_err(|source| DomainError::Validation(format!("invalid games artifact JSON: {source}")))
}

/// Returns the usable live-listing median price for game valuation.
///
/// Requires [`Availability::LiveListing`], positive listing quantity and a
/// positive `median_price_cents`; all other entries return `None`.
#[must_use]
pub fn is_usable_pricebook_entry(entry: &PriceBookEntry) -> Option<i64> {
    if entry.availability != Availability::LiveListing || entry.quantity <= 0 {
        return None;
    }
    entry.median_price_cents.filter(|value| *value > 0)
}

/// Maps a SKU's optional phase to the allowed `PriceBook` `version` key.
///
/// Returns `phase` only when it is one of [`ALLOWED_VERSIONS`], otherwise
/// `None`.
#[must_use]
pub fn pricebook_version_for(phase: Option<&str>) -> Option<&str> {
    match phase {
        Some(version) if ALLOWED_VERSIONS.contains(&version) => Some(version),
        _ => None,
    }
}
