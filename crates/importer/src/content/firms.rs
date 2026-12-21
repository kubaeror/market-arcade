//! `data/content/firms.json` — named bot firms and personas, rival pools,
//! analyst personas, league division metadata, newsroom authors, wire voice
//! snippets and external flow schedules.

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

mod firms_ecosystem;
mod firms_roster;

/// Firms payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firms {
    pub note: String,
    pub archetypes: Vec<Archetype>,
    pub firms: Vec<Firm>,
    pub rival_pools: Vec<RivalPool>,
    pub analysts: Vec<Analyst>,
    pub league_divisions: Vec<LeagueDivision>,
    pub newsroom_authors: Vec<NewsroomAuthor>,
    pub voices: Voices,
    pub external_flows: ExternalFlows,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archetype {
    pub id: String,
    pub name: String,
    pub description: String,
    pub typical_behavior: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firm {
    pub id: String,
    pub name: String,
    pub archetype: String,
    pub initials: String,
    pub avatar_color: String,
    pub tagline: String,
    pub bio: String,
    /// Home categories (catalog category ids) the firm prefers.
    pub home_categories: Vec<String>,
    pub risk_profile: String,
    /// Initial capital tier from config.json `bots.capital_tiers`.
    pub capital_tier: u8,
    pub voice_tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalPool {
    pub path: String,
    pub tier: u8,
    pub candidate_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Analyst {
    pub id: String,
    pub name: String,
    pub initials: String,
    pub avatar_color: String,
    pub style: String,
    pub home_categories: Vec<String>,
    pub tagline: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeagueDivision {
    pub id: String,
    pub name: String,
    pub color: String,
    pub order: u8,
    pub cohort_min: u8,
    pub cohort_max: u8,
    pub reward_table: Vec<DivisionReward>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DivisionReward {
    /// "champion" (1st), "top25" (top 25%), "promotion", "participation".
    pub tier: String,
    pub rewards: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsroomAuthor {
    pub id: String,
    pub name: String,
    pub desk: String,
    pub initials: String,
    pub avatar_color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Voices {
    pub unboxing_wire: Vec<String>,
    pub armory_wire: Vec<String>,
    pub liquidation_wire: Vec<String>,
    pub market_wire: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalFlows {
    pub casual: Vec<ExternalFlow>,
    pub standard: Vec<ExternalFlow>,
    pub hardcore: Vec<ExternalFlow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalFlow {
    pub id: String,
    pub kind: String,
    pub description: String,
    /// Cadence of the flow in game ms.
    pub cadence_ms: u64,
    pub amount_range_cents: Vec<i64>,
    /// house | bots | casual (recipient class).
    pub target: String,
    pub categories: Vec<String>,
}

/// Builds the committed firms content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Firms> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Firms {
            note: "Named bot firms and personas populate the world, the rankings, the rival system and the newsroom. Active counts per difficulty and capital tier ranges live in config.json bots; this file provides the named pools, division metadata and voice snippets.".to_owned(),
            archetypes: firms_ecosystem::archetypes(),
            firms: firms_ecosystem::firms(),
            rival_pools: firms_roster::rival_pools(),
            analysts: firms_roster::analysts(),
            league_divisions: firms_roster::league_divisions(),
            newsroom_authors: firms_roster::newsroom_authors(),
            voices: Voices {
                unboxing_wire: vec![
                    "{handle} just pulled {item} from {container}. The chat is losing it.".to_owned(),
                    "Case gods smiled on {handle}: {item} out of {container}.".to_owned(),
                    "A {rarity} pull for {handle}. {value} of luck, catalogued.".to_owned(),
                ],
                armory_wire: vec![
                    "Rotation #{n} is live: {theme}. {count} passes already activated.".to_owned(),
                    "Top redemption this rotation: {item} for {credits} credits.".to_owned(),
                    "Last-chance window: {item} leaves the rotation at the next cycle.".to_owned(),
                ],
                liquidation_wire: vec![
                    "{firm} enters liquidation. {lots} lots are heading to the desk.".to_owned(),
                    "Lot {lot} sold for {value}. The wreckage has owners.".to_owned(),
                    "Receivers confirm: {firm}'s books are closed. Former firm.".to_owned(),
                ],
                market_wire: vec![
                    "{author}: \"{comment}\"".to_owned(),
                    "BIG PRINT: {qty} {item} at {price} by {handle}.".to_owned(),
                    "Spread watch: {item} is trading {pct} off its reference.".to_owned(),
                ],
            },
            external_flows: ExternalFlows {
                casual: firms_roster::external_flows("casual"),
                standard: firms_roster::external_flows("standard"),
                hardcore: firms_roster::external_flows("hardcore"),
            },
        },
    }
}


/// Serializes the firms envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("firms serialize")
}
