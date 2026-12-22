//! `data/content/quests.json` — campaign, contact questlines, weekly/daily
//! pools, path job board, Armory challenges and Legacy contracts.
//!
//! Serde types live in `quests_types`, shared data-row builders in
//! `quests_builders`, and the per-family tables in the sibling modules
//! (`quests_campaign`, `quests_paths`, `quests_contacts`, `quests_pools`).
//! This module is the thin coordinator that re-exports those items and builds
//! the committed envelope.

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

#[path = "quests_builders.rs"]
mod quests_builders;
#[path = "quests_campaign.rs"]
mod quests_campaign;
#[path = "quests_contacts.rs"]
mod quests_contacts;
#[path = "quests_contacts2.rs"]
mod quests_contacts2;
#[path = "quests_paths.rs"]
mod quests_paths;
#[path = "quests_pools.rs"]
mod quests_pools;
#[path = "quests_types.rs"]
mod quests_types;

pub(crate) use quests_builders::*;
pub use quests_types::*;

/// Builds the committed quests content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Quests> {
    let campaign = quests_campaign::campaign_meta();
    let mut quests = Vec::new();
    quests.extend(quests_campaign::shared_chapters());
    quests.extend(quests_paths::path_chapters());
    quests.extend(quests_contacts::contact_questlines());
    quests.extend(quests_contacts2::contact_questlines());
    quests.extend(quests_pools::weekly_missions());
    quests.extend(quests_pools::daily_contracts());
    quests.extend(quests_pools::jobs());
    quests.extend(quests_pools::armory_challenges());
    quests.extend(quests_pools::legacy_contracts());

    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Quests {
            campaign,
            paths: quests_paths::path_defs(),
            flags: quests_campaign::flag_defs(),
            quests,
        },
    }
}

/// Serializes the quests envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("quests serialize")
}
