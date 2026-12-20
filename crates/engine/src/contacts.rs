//! Contact catalogue and per-profile trust state.
//!
//! The world keeps the immutable contact definitions (names, avatar palette,
//! base trust thresholds) built from `contacts.json`; every profile carries
//! its own trust state initialised from those definitions.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use domain::content::ContentBundle;
use domain::content::contacts::UnlockRule;
use domain::enums::ContactId;
use domain::money::Micro;

/// Maximum contact trust level.
pub const MAX_TRUST_LEVEL: u8 = 5;

/// One perk declared on a contact in `contacts.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactPerkDefinition {
    /// Trust level (1–5) that unlocks the perk.
    pub level: u8,
    /// Stable perk id (`fair_value_gauge`, …).
    pub id: String,
    /// Perk display name.
    pub name: String,
    /// Perk description.
    pub description: String,
    /// Engine feature tags this perk enables.
    pub feature_tags: Vec<String>,
    /// Numeric perk parameters.
    pub params: BTreeMap<String, i64>,
}

/// World-level contact definition derived from `contacts.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Service/perk unlock levels discovered from `contacts.json` perks.
    #[serde(default)]
    pub perk_levels: BTreeMap<String, u8>,
    /// Numeric perk parameters keyed by perk name and parameter name.
    #[serde(default)]
    pub perk_params: BTreeMap<String, BTreeMap<String, i64>>,
    /// Full perk definitions ordered by trust level (Task 8).
    #[serde(default)]
    pub perks: Vec<ContactPerkDefinition>,
    /// Unlock conditions from `contacts.json` (`any_of` semantics).
    #[serde(default)]
    pub unlock: Option<UnlockRule>,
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

    /// Required trust level for a named service perk (for example
    /// `Liquidity Desk`), when declared in `contacts.json`.
    #[must_use]
    pub fn service_level(&self, perk_name: &str) -> Option<u8> {
        self.perk_levels.get(perk_name).copied()
    }

    /// Highest unlocked perk level that carries `feature_tag`.
    #[must_use]
    pub fn perk_level_for_tag(&self, trust_level: u8, feature_tag: &str) -> Option<u8> {
        self.perks
            .iter()
            .filter(|perk| {
                perk.level <= trust_level && perk.feature_tags.iter().any(|tag| tag == feature_tag)
            })
            .map(|perk| perk.level)
            .max()
    }

    /// Best numeric parameter among unlocked perks carrying `feature_tag`.
    /// The highest trust level wins when several perks declare the parameter.
    #[must_use]
    pub fn perk_param_at_tag(
        &self,
        trust_level: u8,
        feature_tag: &str,
        param: &str,
    ) -> Option<i64> {
        let mut best: Option<(u8, i64)> = None;
        for perk in &self.perks {
            if perk.level > trust_level || !perk.feature_tags.iter().any(|tag| tag == feature_tag) {
                continue;
            }
            let Some(value) = perk.params.get(param).copied() else {
                continue;
            };
            if best.is_none_or(|(best_level, _)| perk.level >= best_level) {
                best = Some((perk.level, value));
            }
        }
        best.map(|(_, value)| value)
    }

    /// Numeric parameters for a perk unlocked at or below `trust_level`.
    /// When several unlocked perks declare the same parameter, the highest
    /// level wins.
    #[must_use]
    pub fn perk_param_at(&self, trust_level: u8, names: &[&str], param: &str) -> Option<i64> {
        let mut best: Option<(u8, i64)> = None;
        for name in names {
            let Some(level) = self.perk_levels.get(*name).copied() else {
                continue;
            };
            if level > trust_level {
                continue;
            }
            let value = self
                .perk_params
                .get(*name)
                .and_then(|params| params.get(param).copied());
            if let Some(value) = value
                && best.is_none_or(|(best_level, _)| level >= best_level)
            {
                best = Some((level, value));
            }
        }
        best.map(|(_, value)| value)
    }
}

type ContactPerkParts = (
    BTreeMap<String, u8>,
    BTreeMap<String, BTreeMap<String, i64>>,
    Vec<ContactPerkDefinition>,
);

fn collect_contact_perks(raw: Option<&serde_json::Value>, contact_id: &str) -> ContactPerkParts {
    let mut levels = BTreeMap::new();
    let mut params = BTreeMap::new();
    let mut perks_out = Vec::new();
    let Some(contact) = raw
        .and_then(|doc| doc.get("contacts"))
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items.iter().find(|entry| {
                entry.get("id").and_then(serde_json::Value::as_str) == Some(contact_id)
            })
        })
    else {
        return (levels, params, perks_out);
    };
    let Some(perks) = contact.get("perks").and_then(serde_json::Value::as_array) else {
        return (levels, params, perks_out);
    };
    for perk in perks {
        let Some(name) = perk.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(level) = perk
            .get("level")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u8::try_from(value).ok())
        else {
            continue;
        };
        levels
            .entry(name.to_string())
            .and_modify(|current| *current = (*current).min(level))
            .or_insert(level);
        let mut perk_params = BTreeMap::new();
        if let Some(map) = perk.get("params").and_then(serde_json::Value::as_object) {
            let entry = params.entry(name.to_string()).or_default();
            for (key, value) in map {
                if let Some(number) = value.as_i64() {
                    entry.insert(key.clone(), number);
                    perk_params.insert(key.clone(), number);
                }
            }
        }
        let feature_tags = perk
            .get("feature_tags")
            .and_then(serde_json::Value::as_array)
            .map(|tags| {
                tags.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        perks_out.push(ContactPerkDefinition {
            level,
            id: perk
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(name)
                .to_string(),
            name: name.to_string(),
            description: perk
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string(),
            feature_tags,
            params: perk_params,
        });
    }
    perks_out.sort_by_key(|perk| perk.level);
    (levels, params, perks_out)
}

/// Returns the set of service perk names available to a contact (helper for
/// route/docs introspection).
#[must_use]
pub fn contact_perk_names(definition: &ContactDefinition) -> BTreeSet<String> {
    definition.perk_levels.keys().cloned().collect()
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
        let (perk_levels, perk_params, perks) =
            collect_contact_perks(content.raw("contacts"), id.as_str());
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
                perk_levels,
                perk_params,
                perks,
                unlock: contact.unlock.clone(),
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
    use std::collections::BTreeMap;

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
            perk_levels: BTreeMap::new(),
            perk_params: BTreeMap::new(),
            perks: Vec::new(),
            unlock: None,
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
