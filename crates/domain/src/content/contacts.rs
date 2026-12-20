//! Typed subset of `data/content/contacts.json` needed to initialise contact
//! trust state and to display contact identities.
//!
//! Perks, services and prose remain available in the raw JSON retained by
//! [`crate::content::ContentBundle`] for Tasks 8–10.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::enums::ContactId;

/// Document wrapper for `contacts.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactsDoc {
    /// Shared content schema version.
    pub schema_version: u32,
    /// Shared content version.
    pub content_version: String,
    /// The twelve contacts.
    pub contacts: Vec<Contact>,
}

/// One contact definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// Stable contact id (`mara_voss`, …).
    pub id: String,
    /// Full display name.
    pub name: String,
    /// Short nickname.
    #[serde(default)]
    pub nickname: String,
    /// Role description.
    #[serde(default)]
    pub role: String,
    /// Firm name.
    #[serde(default)]
    pub firm: String,
    /// Short biography.
    #[serde(default)]
    pub bio: String,
    /// Service vocabulary declared on the contact.
    #[serde(default)]
    pub services: Vec<String>,
    /// Voice tone and greeting.
    #[serde(default)]
    pub voice: Option<ContactVoice>,
    /// Avatar initials and palette.
    pub avatar: ContactAvatar,
    /// Patron paths.
    #[serde(default)]
    pub patron_of: Vec<String>,
    /// Ally paths.
    #[serde(default)]
    pub ally_of: Vec<String>,
    /// Unlock rule.
    #[serde(default)]
    pub unlock: Option<UnlockRule>,
    /// Cumulative trust thresholds (level 1–5).
    #[serde(default)]
    pub trust_levels: Vec<TrustLevel>,
}

/// Contact voice metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ContactVoice {
    /// Tone label.
    #[serde(default)]
    pub tone: String,
    /// Greeting line.
    #[serde(default)]
    pub greeting: String,
}

/// Contact avatar palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactAvatar {
    /// Initials shown in the circular avatar.
    pub initials: String,
    /// Primary `#rrggbb` color.
    pub color: String,
    /// Accent `#rrggbb` color.
    #[serde(default)]
    pub accent: String,
}

/// Unlock rule for a contact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockRule {
    /// Whether any condition suffices (`true`) or all must hold.
    #[serde(default)]
    pub any_of: bool,
    /// Conditions list.
    #[serde(default)]
    pub conditions: Vec<UnlockCondition>,
}

/// One unlock condition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockCondition {
    /// Condition kind (`profile_start`, `campaign_chapter`, stat names).
    pub kind: String,
    /// Optional numeric threshold.
    #[serde(default)]
    pub value: Option<Value>,
    /// Campaign chapter for `campaign_chapter` conditions.
    #[serde(default)]
    pub chapter: Option<u32>,
}

/// One cumulative trust level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustLevel {
    /// Level 1–5.
    pub level: u8,
    /// Cumulative trust XP required.
    pub xp_required: i64,
}

impl Contact {
    /// Parses the contact id into the shared enum.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::DomainError::UnknownVocabulary`] when the id is
    /// not one of the twelve fixed contacts.
    pub fn contact_id(&self) -> Result<ContactId, crate::error::DomainError> {
        ContactId::parse(&self.id)
    }

    /// Whether the contact is available from the very first profile start.
    #[must_use]
    pub fn starts_unlocked(&self) -> bool {
        self.unlock.as_ref().is_some_and(|rule| {
            rule.conditions
                .iter()
                .any(|condition| condition.kind == "profile_start")
        })
    }

    /// Base (unscaled) cumulative XP threshold for `level` (1–5).
    #[must_use]
    pub fn xp_required(&self, level: u8) -> Option<i64> {
        self.trust_levels
            .iter()
            .find(|entry| entry.level == level)
            .map(|entry| entry.xp_required)
    }
}
