//! Effective contact perk resolver.
//!
//! Perks are data flags from `contacts.json`; this module resolves the union
//! of perks unlocked by a profile's contact trust levels and exposes typed
//! lookups for engine hooks (Mina intake/buyback, Cipher quiet cut, Elias lot
//! access, Iris/Mira consignment, Hana armory preview, etc.) and informational
//! endpoints. Perks never change container/trade-up probabilities.

use std::collections::BTreeMap;

use domain::enums::ContactId;
use serde::{Deserialize, Serialize};

use crate::contacts::ContactPerkDefinition;
use crate::world::World;

/// One effective (unlocked) perk for a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectivePerk {
    /// Owning contact id.
    pub contact: String,
    /// Owning contact display name.
    pub contact_name: String,
    /// Perk id.
    pub perk_id: String,
    /// Perk display name.
    pub name: String,
    /// Perk description.
    pub description: String,
    /// Trust level required/at which the perk unlocks.
    pub level: u8,
    /// Feature tags enabled.
    pub feature_tags: Vec<String>,
    /// Numeric parameters.
    pub params: BTreeMap<String, i64>,
}

/// Returns every unlocked contact perk for `profile_id`, in contact order and
/// trust level order.
#[must_use]
pub fn effective_perks(world: &World, profile_id: &str) -> Vec<EffectivePerk> {
    let Some(profile) = world.profile(profile_id) else {
        return Vec::new();
    };
    let mut perks = Vec::new();
    for contact in ContactId::ALL {
        let Some(state) = profile.contacts.get(&contact) else {
            continue;
        };
        if !state.unlocked {
            continue;
        }
        let Some(definition) = world.contacts.get(&contact) else {
            continue;
        };
        for perk in &definition.perks {
            if perk.level <= state.level {
                perks.push(effective_perk(contact, &definition.name, perk));
            }
        }
    }
    perks
}

fn effective_perk(
    contact: ContactId,
    contact_name: &str,
    perk: &ContactPerkDefinition,
) -> EffectivePerk {
    EffectivePerk {
        contact: contact.as_str().to_string(),
        contact_name: contact_name.to_string(),
        perk_id: perk.id.clone(),
        name: perk.name.clone(),
        description: perk.description.clone(),
        level: perk.level,
        feature_tags: perk.feature_tags.clone(),
        params: perk.params.clone(),
    }
}

/// Effective trust level of `contact` (0 when locked).
#[must_use]
pub fn unlocked_contact_level(world: &World, profile_id: &str, contact: ContactId) -> Option<u8> {
    let state = world.profile(profile_id)?.contacts.get(&contact)?;
    state.unlocked.then_some(state.level.max(1))
}

/// Whether `profile_id` has unlocked a perk with `feature_tag` on `contact`.
#[must_use]
pub fn has_contact_feature(
    world: &World,
    profile_id: &str,
    contact: ContactId,
    feature_tag: &str,
) -> bool {
    contact_perk_level(world, profile_id, contact, feature_tag).is_some()
}

/// Highest unlocked trust level granting `feature_tag` on `contact`.
#[must_use]
pub fn contact_perk_level(
    world: &World,
    profile_id: &str,
    contact: ContactId,
    feature_tag: &str,
) -> Option<u8> {
    let level = unlocked_contact_level(world, profile_id, contact)?;
    let definition = world.contacts.get(&contact)?;
    definition.perk_level_for_tag(level, feature_tag)
}

/// Numeric parameter of `feature_tag` on `contact` at the profile's effective
/// trust level (highest unlocked level wins).
#[must_use]
pub fn contact_feature_param(
    world: &World,
    profile_id: &str,
    contact: ContactId,
    feature_tag: &str,
    param: &str,
) -> Option<i64> {
    let level = unlocked_contact_level(world, profile_id, contact)?;
    let definition = world.contacts.get(&contact)?;
    definition.perk_param_at_tag(level, feature_tag, param)
}

/// Best numeric parameter across all unlocked contacts carrying `feature_tag`.
#[must_use]
pub fn best_feature_param(
    world: &World,
    profile_id: &str,
    feature_tag: &str,
    param: &str,
) -> Option<i64> {
    ContactId::ALL
        .into_iter()
        .filter_map(|contact| contact_feature_param(world, profile_id, contact, feature_tag, param))
        .max()
}

/// Mina's buyback boost in bps (0 when locked or at a level without boost).
#[must_use]
pub fn buyback_boost_bps(world: &World, profile_id: &str) -> i64 {
    contact_feature_param(
        world,
        profile_id,
        ContactId::MinaPark,
        "buyback_boost",
        "boost_bps",
    )
    .unwrap_or(0)
    .clamp(0, 500)
}

/// Mina's Intake Priority quota bonus in bps from content (fallback 0).
#[must_use]
pub fn intake_priority_bonus_bps(world: &World, profile_id: &str) -> i64 {
    contact_feature_param(
        world,
        profile_id,
        ContactId::MinaPark,
        "intake_priority",
        "quota_bonus_bps",
    )
    .unwrap_or(0)
    .clamp(0, 10_000)
}

/// Cipher's Quiet Desk cut in bps from content (fallback provided by caller).
#[must_use]
pub fn quiet_cut_bps(world: &World, profile_id: &str, fallback: i64) -> i64 {
    contact_feature_param(
        world,
        profile_id,
        ContactId::CipherNowak,
        "quiet_desk",
        "cut_bps",
    )
    .unwrap_or(fallback)
    .clamp(0, 5_000)
}

/// Hana's rotation preview lead days (0 when locked).
#[must_use]
pub fn rotation_preview_lead_days(world: &World, profile_id: &str) -> i64 {
    contact_feature_param(
        world,
        profile_id,
        ContactId::HanaSato,
        "rotation_preview",
        "lead_days",
    )
    .unwrap_or(0)
    .max(0)
}

/// Snipe's promo preview minutes (0 when locked).
#[must_use]
pub fn promo_preview_minutes(world: &World, profile_id: &str) -> i64 {
    best_feature_param(world, profile_id, "promo_preview", "preview_minutes")
        .unwrap_or(0)
        .max(0)
}

/// Service gating helper: requires the contact unlocked and at least
/// `min_level` trust, returning structured errors.
///
/// # Errors
///
/// Returns [`crate::WorldError::ContactLocked`] or
/// [`crate::WorldError::TrustTooLow`].
pub fn require_perk_level(
    world: &World,
    profile_id: &str,
    contact: ContactId,
    min_level: u8,
) -> Result<u8, crate::WorldError> {
    let (level, unlocked) = world.contact_level(profile_id, contact);
    if !unlocked {
        return Err(crate::WorldError::ContactLocked {
            contact: contact.as_str().to_string(),
        });
    }
    if level < min_level {
        return Err(crate::WorldError::TrustTooLow {
            contact: contact.as_str().to_string(),
            required: min_level,
            current: level,
        });
    }
    Ok(level)
}
