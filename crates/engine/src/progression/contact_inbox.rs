//! Contact inbox messages and permanent contact protection rules.

use super::state::{ContactMessage, MAX_CONTACT_MESSAGES_PER_CONTACT};
use crate::error::WorldError;
use crate::world::World;
use domain::enums::ContactId;

/// Pushes an inbox message from a contact to the profile (bounded per
/// contact) and mirrors it as a profile notification.
pub fn push_contact_message(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    subject: &str,
    body: &str,
    now_ms: i64,
) -> u64 {
    let world_time_ms = world.world_time_ms;
    let contact_name = world
        .contacts
        .get(&contact)
        .map_or_else(|| contact.as_str().to_string(), |def| def.name.clone());
    let mut message_id = 0u64;
    if let Some(state) = world.player_progression_mut(profile_id) {
        let id = state.next_story_id;
        state.next_story_id = state.next_story_id.saturating_add(1);
        message_id = id;
        let entry = ContactMessage {
            id,
            at_ms: now_ms,
            world_time_ms,
            contact: contact.as_str().to_string(),
            subject: subject.to_string(),
            body: body.to_string(),
            read: false,
        };
        let bucket = state
            .contact_messages
            .entry(contact.as_str().to_string())
            .or_default();
        bucket.push(entry);
        if bucket.len() > MAX_CONTACT_MESSAGES_PER_CONTACT {
            let overflow = bucket.len() - MAX_CONTACT_MESSAGES_PER_CONTACT;
            bucket.drain(0..overflow);
        }
    }
    if let Some(profile) = world.profile_mut(profile_id) {
        profile.push_notification(
            now_ms,
            world_time_ms,
            "contact_message",
            &format!("{contact_name}: {subject}"),
            body,
        );
    }
    message_id
}

/// Contacts are protected world characters: they are never liquidated or
/// removed from the network. Task 11 bot recapitalization hooks must respect
/// this invariant and call the external-flow recap helpers instead of
/// liquidating a contact partner.
#[must_use]
pub const fn contact_is_protected(_contact: ContactId) -> bool {
    true
}

/// Every contact id is a protected permanent character.
#[must_use]
pub const fn protected_contact_ids() -> [ContactId; 12] {
    ContactId::ALL
}

/// Returns whether a contact inbox message exists for the profile (read-only
/// no-op precheck for the mark-read route).
///
/// # Errors
///
/// Returns [`WorldError::ProfileNotFound`] when the profile does not exist.
pub fn contact_message_exists(
    world: &World,
    profile_id: &str,
    contact: ContactId,
    message_id: u64,
) -> Result<bool, WorldError> {
    if world.profile(profile_id).is_none() {
        return Err(WorldError::ProfileNotFound);
    }
    Ok(world
        .player_progression(profile_id)
        .and_then(|state| state.contact_messages.get(contact.as_str()))
        .is_some_and(|bucket| bucket.iter().any(|message| message.id == message_id)))
}

/// Marks a contact inbox message as read.
///
/// # Errors
///
/// Returns [`WorldError::ProfileNotFound`] when the profile does not exist.
pub fn mark_contact_message_read(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    message_id: u64,
) -> Result<bool, WorldError> {
    let state = world.ensure_progression_mut(profile_id)?;
    let key = contact.as_str();
    if let Some(bucket) = state.contact_messages.get_mut(key)
        && let Some(message) = bucket.iter_mut().find(|message| message.id == message_id)
    {
        message.read = true;
        return Ok(true);
    }
    Ok(false)
}
