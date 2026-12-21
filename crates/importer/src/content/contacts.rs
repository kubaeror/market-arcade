//! `data/content/contacts.json` — the twelve world contacts, trust ladder,
//! perks (engine feature flags) and unlock conditions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope, Param,
};

mod contacts_a;
mod contacts_b;

/// Contacts payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contacts {
    pub note: String,
    pub trust_ladder_note: String,
    pub contacts: Vec<Contact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub nickname: String,
    pub role: String,
    pub firm: String,
    pub bio: String,
    pub avatar: Avatar,
    pub voice: Voice,
    pub services: Vec<String>,
    pub patron_of: Vec<String>,
    pub ally_of: Vec<String>,
    pub unlock: Unlock,
    /// Five levels (1–5) with cumulative trust XP required at each level.
    pub trust_levels: Vec<TrustLevel>,
    /// Five perks, one per level.
    pub perks: Vec<Perk>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Avatar {
    pub initials: String,
    pub color: String,
    pub accent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Voice {
    pub tone: String,
    pub greeting: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlock {
    /// When true, any single condition unlocks the contact (OR). When false,
    /// all listed conditions must be met (AND).
    pub any_of: bool,
    pub conditions: Vec<UnlockCondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnlockCondition {
    pub kind: String,
    /// Numeric threshold for stat conditions (cents, counts, bps).
    pub value: Option<i64>,
    /// Campaign chapter for `campaign_chapter` conditions (1–16).
    pub chapter: Option<u8>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustLevel {
    pub level: u8,
    pub xp_required: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Perk {
    pub level: u8,
    pub id: String,
    pub name: String,
    pub description: String,
    /// Engine feature tags consumed by the relevant systems; the full
    /// vocabulary is documented in docs/CONTENT.md.
    pub feature_tags: Vec<String>,
    /// Integer params (bps/cents/micros) for the engine feature.
    pub params: BTreeMap<String, Param>,
}

/// Builds the committed contacts content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Contacts> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Contacts {
            note: "Twelve persistent world characters. Each contact unlocks at Trust level 1 with their first perk; levels 2–5 are earned with Trust XP. Contacts never leave the network (§12.4).".to_owned(),
            trust_ladder_note: "Cumulative Trust XP required per level. Base values are scaled by the difficulty trust_threshold_multiplier_micro from config.json (Casual 0.8x, Standard 1.0x, Hardcore 1.2x).".to_owned(),
            contacts: vec![
                contacts_a::mara(),
                contacts_a::snipe(),
                contacts_a::mina(),
                contacts_a::boris(),
                contacts_a::iris(),
                contacts_a::nadia(),
                contacts_b::theo(),
                contacts_b::viktor(),
                contacts_b::cipher(),
                contacts_b::elias(),
                contacts_b::hana(),
                contacts_b::mira(),
            ],
        },
    }
}

fn avatar(initials: &str, color: &str, accent: &str) -> Avatar {
    Avatar {
        initials: initials.to_owned(),
        color: color.to_owned(),
        accent: accent.to_owned(),
    }
}

fn trust() -> Vec<TrustLevel> {
    vec![
        TrustLevel {
            level: 1,
            xp_required: 0,
        },
        TrustLevel {
            level: 2,
            xp_required: 1_000,
        },
        TrustLevel {
            level: 3,
            xp_required: 3_000,
        },
        TrustLevel {
            level: 4,
            xp_required: 7_000,
        },
        TrustLevel {
            level: 5,
            xp_required: 15_000,
        },
    ]
}

fn chapter_condition(chapter: u8, note: &str) -> UnlockCondition {
    UnlockCondition {
        kind: "campaign_chapter".to_owned(),
        value: None,
        chapter: Some(chapter),
        note: note.to_owned(),
    }
}

fn stat_condition(kind: &str, value: i64, note: &str) -> UnlockCondition {
    UnlockCondition {
        kind: kind.to_owned(),
        value: Some(value),
        chapter: None,
        note: note.to_owned(),
    }
}

fn perk(
    level: u8,
    id: &str,
    name: &str,
    description: &str,
    tags: &[&str],
    params: &[(&str, Param)],
) -> Perk {
    Perk {
        level,
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        feature_tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        params: params
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    }
}

/// Serializes the contacts envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("contacts serialize")
}
