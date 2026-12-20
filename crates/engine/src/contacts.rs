//! Contact catalogue and per-profile trust state.
//!
//! The world keeps the immutable contact definitions (names, avatar palette,
//! base trust thresholds) built from `contacts.json`; every profile carries
//! its own trust state initialised from those definitions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use domain::content::ContentBundle;
use domain::enums::ContactId;
use domain::money::Micro;

/// Maximum contact trust level.
pub const MAX_TRUST_LEVEL: u8 = 5;

/// World-level contact definition derived from `contacts.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactDefinition {
    /// Stable contact id.
    pub id: ContactId,
    /// Display name.
    pub name: String,
    /// Short nickname.
    pub nickname: String,
    /// Role description.
    pub role: String,
    /// Avatar initials.
    pub initials: String,
    /// Avatar color.
    pub color: String,
    /// Avatar accent color.
    pub accent: String,
    /// Base cumulative trust XP thresholds for levels 1–5 (unscaled).
    pub trust_thresholds: Vec<i64>,
    /// Whether the contact is unlocked at profile start.
    pub starts_unlocked: bool,
}

impl ContactDefinition {
    /// Base XP threshold for `level` (1–5), if defined.
    #[must_use]
    pub fn base_threshold(&self, level: u8) -> Option<i64> {
        let index = usize::from(level.checked_sub(1)?);
        self.trust_thresholds.get(index).copied()
    }

    /// Difficulty-scaled threshold for `level`.
    #[must_use]
    pub fn scaled_threshold(&self, level: u8, multiplier_micro: i64) -> Option<i64> {
        let base = self.base_threshold(level)?;
        Micro::from_micro(multiplier_micro).apply_i64(base)
    }
}

/// Per-profile trust state for one contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactTrustState {
    /// Accumulated trust XP.
    pub xp: i64,
    /// Current trust level (1–5).
    pub level: u8,
    /// Whether the contact has been unlocked/met.
    pub unlocked: bool,
}

/// Builds the world contact catalogue from the content pack.
///
/// # Errors
///
/// Returns [`crate::error::WorldError`] when a contact id is unknown or the
/// content pack lacks the fixed twelve contacts.
pub fn build_contact_definitions(
    content: &ContentBundle,
) -> Result<BTreeMap<ContactId, ContactDefinition>, crate::error::WorldError> {
    let mut map = BTreeMap::new();
    for contact in &content.contacts {
        let id = contact.contact_id()?;
        let mut thresholds: Vec<(u8, i64)> = contact
            .trust_levels
            .iter()
            .map(|entry| (entry.level, entry.xp_required))
            .collect();
        thresholds.sort_by_key(|(level, _)| *level);
        let trust_thresholds = thresholds.into_iter().map(|(_, xp)| xp).collect();
        map.insert(
            id,
            ContactDefinition {
                id,
                name: contact.name.clone(),
                nickname: contact.nickname.clone(),
                role: contact.role.clone(),
                initials: contact.avatar.initials.clone(),
                color: contact.avatar.color.clone(),
                accent: contact.avatar.accent.clone(),
                trust_thresholds,
                starts_unlocked: contact.starts_unlocked(),
            },
        );
    }
    for id in ContactId::ALL {
        if !map.contains_key(&id) {
            return Err(crate::error::WorldError::Domain(
                domain::DomainError::Validation(format!("contact `{id}` missing from content")),
            ));
        }
    }
    Ok(map)
}

/// Builds the initial trust state for a new profile.
#[must_use]
pub fn initial_trust_state(
    definitions: &BTreeMap<ContactId, ContactDefinition>,
    multiplier_micro: i64,
) -> BTreeMap<ContactId, ContactTrustState> {
    definitions
        .iter()
        .map(|(id, definition)| {
            let unlocked = definition.starts_unlocked;
            (
                *id,
                ContactTrustState {
                    xp: 0,
                    level: level_for_xp(definition, 0, multiplier_micro),
                    unlocked,
                },
            )
        })
        .collect()
}

/// Computes the trust level reached at `xp` under difficulty-scaled
/// thresholds.
#[must_use]
pub fn level_for_xp(definition: &ContactDefinition, xp: i64, multiplier_micro: i64) -> u8 {
    let mut level = 1;
    for candidate in 2..=MAX_TRUST_LEVEL {
        if let Some(threshold) = definition.scaled_threshold(candidate, multiplier_micro)
            && xp >= threshold
        {
            level = candidate;
        }
    }
    level
}

#[cfg(test)]
mod tests {
    use super::{ContactDefinition, ContactTrustState, level_for_xp};

    fn definition() -> ContactDefinition {
        ContactDefinition {
            id: domain::enums::ContactId::MaraVoss,
            name: "Mara Voss".to_string(),
            nickname: "The Ledger".to_string(),
            role: "Mentor".to_string(),
            initials: "MV".to_string(),
            color: "#2e5d8f".to_string(),
            accent: "#7fb2e5".to_string(),
            trust_thresholds: vec![0, 1000, 3000, 7000, 15000],
            starts_unlocked: true,
        }
    }

    #[test]
    fn thresholds_scale_with_difficulty() {
        let def = definition();
        assert_eq!(def.scaled_threshold(2, 1_000_000), Some(1000));
        assert_eq!(def.scaled_threshold(2, 800_000), Some(800));
        assert_eq!(def.scaled_threshold(5, 1_200_000), Some(18000));
        assert_eq!(def.scaled_threshold(6, 1_000_000), None);
    }

    #[test]
    fn level_is_computed_from_scaled_xp() {
        let def = definition();
        assert_eq!(level_for_xp(&def, 0, 1_000_000), 1);
        assert_eq!(level_for_xp(&def, 999, 1_000_000), 1);
        assert_eq!(level_for_xp(&def, 1000, 1_000_000), 2);
        assert_eq!(level_for_xp(&def, 15_000, 1_000_000), 5);
        assert_eq!(level_for_xp(&def, 1000, 800_000), 2);
        assert_eq!(level_for_xp(&def, 1000, 1_200_000), 1);
    }

    #[test]
    fn trust_state_serializes() {
        let state = ContactTrustState {
            xp: 1200,
            level: 2,
            unlocked: true,
        };
        let json = serde_json::to_string(&state).unwrap();
        let parsed: ContactTrustState = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, state);
    }
}
