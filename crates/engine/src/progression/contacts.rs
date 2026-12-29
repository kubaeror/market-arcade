//! Contact unlock evaluation, trust XP/levels, inbox messages and protection.

use std::collections::BTreeMap;

use domain::enums::ContactId;
use serde_json::Value;

pub use super::contact_inbox::{
    contact_is_protected, contact_message_exists, mark_contact_message_read, protected_contact_ids,
    push_contact_message,
};

use crate::contacts::{ContactDefinition, ContactTrustState, level_for_xp};
use crate::world::World;

/// Trust XP granted when a profile fulfils a contact's Wanted ad.
pub const TRUST_XP_WANTED_FULFILL: i64 = 100;
/// Trust XP granted for an Exchange settlement with a contact partner.
pub const TRUST_XP_EXCHANGE_TRADE: i64 = 50;
/// Trust XP granted for an OTC desk execution with a contact desk.
pub const TRUST_XP_OTC_TRADE: i64 = 50;
/// Trust XP granted for a Quiet Desk settlement (Cipher).
pub const TRUST_XP_QUIET_TRADE: i64 = 50;
/// Trust XP granted for a VAULT730 buyback/checkout (Mina, guarded by unlock).
pub const TRUST_XP_VAULT_TRADE: i64 = 5;
/// Trust XP granted for completing a path job or contact quest is defined by
/// the quest reward data itself.
/// Difficulty-scaled trust threshold multiplier for `profile_id`.
fn trust_multiplier(world: &World, profile_id: &str) -> i64 {
    let key = world
        .profile(profile_id)
        .map_or("standard", |profile| profile.difficulty.as_str());
    world
        .rules
        .difficulties
        .get(key)
        .map_or(1_000_000, |anchors| anchors.trust_multiplier_micro)
}

/// Difficulty-scaled trust threshold for `(contact, level)`.
#[must_use]
pub fn contact_trust_threshold(
    world: &World,
    profile_id: &str,
    contact: ContactId,
    level: u8,
) -> Option<i64> {
    let definition = world.contacts.get(&contact)?;
    definition.scaled_threshold(level, trust_multiplier(world, profile_id))
}

/// Maximum estimated float share held by `profile_id` across SKUs in bps.
///
/// Uses the real supply-ledger float view (`live_units - house_units`) as the
/// per-SKU denominator, floored at the profile's held units (and 1), so the
/// share is always bounded to 10 000 bps (100%) and never uses synthetic
/// stackable/unique proxy constants.
#[must_use]
pub fn profile_max_float_share_bps(world: &World, profile_id: &str) -> i64 {
    let mut held: BTreeMap<String, u64> = BTreeMap::new();
    if let Some(ids) = world.indexed_owned_instance_ids(profile_id) {
        for id in ids {
            if let Some(instance) = world.inventory.instances.get(id) {
                *held.entry(instance.sku.clone()).or_insert(0) += 1;
            }
        }
    } else {
        for instance in world.inventory.instances.values() {
            if instance.owner_id == profile_id {
                *held.entry(instance.sku.clone()).or_insert(0) += 1;
            }
        }
    }
    if let Some(ids) = world.indexed_owned_stack_ids(profile_id) {
        for id in ids {
            if let Some(stack) = world.inventory.stacks.get(id)
                && stack.qty > 0
            {
                *held.entry(stack.sku.clone()).or_insert(0) += stack.qty;
            }
        }
    } else {
        for stack in world.inventory.stacks.values() {
            if stack.owner_id == profile_id && stack.qty > 0 {
                *held.entry(stack.sku.clone()).or_insert(0) += stack.qty;
            }
        }
    }
    let mut best = 0i64;
    for (sku, units) in held {
        if world.catalog.sku(&sku).is_none() {
            continue;
        }
        let float_units = world.supply_ledger.sku_supply(&sku).map_or(0, |supply| {
            supply.live_units().saturating_sub(supply.house_units)
        });
        let denom = float_units.max(units).max(1);
        let share = crate::valuation::mul_div_sat(
            i64::try_from(units).unwrap_or(i64::MAX),
            10_000,
            i64::try_from(denom).unwrap_or(i64::MAX),
        )
        .clamp(0, 10_000);
        best = best.max(share);
    }
    best
}

/// Extracts a numeric value from an unlock condition's `value` field.
fn condition_value(condition: &domain::content::UnlockCondition) -> i64 {
    match condition.value.as_ref() {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(raw)) => raw.parse::<i64>().unwrap_or(0),
        _ => 0,
    }
}

/// Evaluates one `contacts.json` unlock condition.
#[must_use]
pub fn unlock_condition_met(
    world: &World,
    profile_id: &str,
    contact_condition: &domain::content::UnlockCondition,
) -> bool {
    let value = condition_value(contact_condition);
    let stats = world
        .player_progression(profile_id)
        .map(|progression| progression.stats.clone())
        .unwrap_or_default();
    match contact_condition.kind.as_str() {
        "profile_start" => true,
        "campaign_chapter" => {
            let chapter = contact_condition.chapter.unwrap_or(0);
            chapter > 0
                && u32::from(super::paths::campaign_chapter_reached(world, profile_id)) >= chapter
        }
        "realized_profit_cents" => stats.realized_profit_cents >= value,
        "vault_purchase_count" => i64::try_from(stats.vault_purchase_count).unwrap_or(0) >= value,
        "trade_up_count" => i64::try_from(stats.trade_up_count).unwrap_or(0) >= value,
        "wanted_fulfill_count" => i64::try_from(stats.wanted_fulfill_count).unwrap_or(0) >= value,
        "major_witnessed" => {
            i64::try_from(stats.witness_count(Some(&["major".to_string()]))).unwrap_or(0) >= value
        }
        "rumor_articles_read" => i64::try_from(stats.rumor_articles_read).unwrap_or(0) >= value,
        "exchange_volume_cents" => stats.exchange_volume_cents >= value,
        "net_worth_cents" => world
            .profile(profile_id)
            .is_some_and(|profile| profile.net_worth_cents() >= value),
        "float_share_bps" => profile_max_float_share_bps(world, profile_id) >= value,
        "armory_pass_completed" => {
            i64::try_from(stats.armory_pass_completed_count).unwrap_or(0) >= value
        }
        "sticker_craft_4x" => stats.sticker_craft_4x || value == 0,
        "capsule_open_count" => i64::try_from(stats.capsule_open_count).unwrap_or(0) >= value,
        "bankruptcy_witnessed" => {
            i64::try_from(stats.witness_count(Some(&["bankruptcy_wave".to_string()]))).unwrap_or(0)
                >= value
        }
        _ => false,
    }
}

/// Evaluates a contact's unlock rule (`any_of` or all conditions).
#[must_use]
pub fn contact_unlock_rule_met(world: &World, profile_id: &str, def: &ContactDefinition) -> bool {
    let Some(rule) = def.unlock.as_ref() else {
        return def.starts_unlocked;
    };
    if rule.conditions.is_empty() {
        return false;
    }
    if rule.any_of {
        rule.conditions
            .iter()
            .any(|condition| unlock_condition_met(world, profile_id, condition))
    } else {
        rule.conditions
            .iter()
            .all(|condition| unlock_condition_met(world, profile_id, condition))
    }
}

/// Marks a contact unlocked for a profile (idempotent), notifying the inbox
/// and journal. Returns `true` when the contact was newly unlocked.
pub fn unlock_contact(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    reason: &str,
    now_ms: i64,
) -> bool {
    if world.profile(profile_id).is_none() {
        return false;
    }
    let already = world
        .profile(profile_id)
        .and_then(|profile| profile.contacts.get(&contact).copied())
        .is_some_and(|state| state.unlocked);
    if already {
        return false;
    }
    let Some(definition) = world.contacts.get(&contact).cloned() else {
        return false;
    };
    if let Some(profile) = world.profile_mut(profile_id) {
        let entry = profile
            .contacts
            .entry(contact)
            .or_insert(ContactTrustState {
                xp: 0,
                level: 1,
                unlocked: true,
            });
        entry.unlocked = true;
        entry.level = entry.level.max(1);
    }
    let world_time_ms = world.world_time_ms;
    push_contact_message(
        world,
        profile_id,
        contact,
        "Introduction",
        &format!(
            "{} ({}) is now in your network. Reason: {reason}.",
            definition.name, definition.nickname
        ),
        now_ms,
    );
    if let Some(profile) = world.profile_mut(profile_id) {
        profile.push_journal(
            now_ms,
            world_time_ms,
            "contact_unlocked",
            &format!("Contact unlocked: {}", definition.name),
        );
    }
    if let Some(state) = world.player_progression_mut(profile_id) {
        state.push_story(
            now_ms,
            world_time_ms,
            "contact",
            None,
            None,
            None,
            None,
            &format!("{} joined your network.", definition.name),
        );
    }
    crate::progression::emit_progression_signal(
        world,
        crate::mib::MibSignal::ReputationSignal {
            profile_id: Some(profile_id.to_string()),
            delta: 1,
            reason: format!("contact_unlocked_{}", contact.as_str()),
            source: "progression".to_string(),
        },
    );
    true
}

/// Evaluates all locked contacts for a profile and unlocks any whose
/// conditions are now met. Returns newly unlocked contacts.
pub fn evaluate_contact_unlocks(
    world: &mut World,
    profile_id: &str,
    now_ms: i64,
) -> Vec<ContactId> {
    if world.profile(profile_id).is_none() {
        return Vec::new();
    }
    let ready: Vec<(ContactId, String)> = ContactId::ALL
        .into_iter()
        .filter_map(|contact| {
            let state = world
                .profile(profile_id)
                .and_then(|profile| profile.contacts.get(&contact).copied())?;
            if state.unlocked {
                return None;
            }
            let def = world.contacts.get(&contact)?;
            if contact_unlock_rule_met(world, profile_id, def) {
                Some((contact, "unlock condition met".to_string()))
            } else {
                None
            }
        })
        .collect();
    let mut unlocked = Vec::new();
    for (contact, reason) in ready {
        if unlock_contact(world, profile_id, contact, &reason, now_ms) {
            unlocked.push(contact);
        }
    }
    unlocked
}

/// Grants Trust XP to an unlocked contact (auto-unlocking a locked contact),
/// recomputes the difficulty-scaled level and returns `(old_level, new_level)`.
pub fn grant_trust_xp(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    amount: i64,
    reason: &str,
    now_ms: i64,
) -> (u8, u8) {
    if amount <= 0 {
        let level = world.contact_level(profile_id, contact).0;
        return (level, level);
    }
    let unlocked = world.contact_level(profile_id, contact).1;
    if !unlocked {
        unlock_contact(world, profile_id, contact, reason, now_ms);
    }
    let Some(definition) = world.contacts.get(&contact).cloned() else {
        return (0, 0);
    };
    let multiplier = trust_multiplier(world, profile_id);
    let old_level = world.contact_level(profile_id, contact).0.max(1);
    let mut new_level = old_level;
    if let Some(profile) = world.profile_mut(profile_id) {
        let entry = profile
            .contacts
            .entry(contact)
            .or_insert(ContactTrustState {
                xp: 0,
                level: 1,
                unlocked: true,
            });
        entry.unlocked = true;
        entry.xp = entry.xp.saturating_add(amount);
        // Trust level never decreases, even for legacy snapshots whose level
        // was set without matching XP.
        entry.level = level_for_xp(&definition, entry.xp, multiplier)
            .max(entry.level)
            .max(1);
        new_level = entry.level;
    }
    if new_level > old_level {
        let world_time_ms = world.world_time_ms;
        if let Some(profile) = world.profile_mut(profile_id) {
            profile.push_journal(
                now_ms,
                world_time_ms,
                "trust_level",
                &format!("{} trust level {new_level} ({reason})", definition.name),
            );
            profile.push_notification(
                now_ms,
                world_time_ms,
                "trust_level",
                "Contact trust increased",
                &format!("{} reached trust level {new_level}.", definition.name),
            );
        }
        if let Some(state) = world.player_progression_mut(profile_id) {
            state.push_story(
                now_ms,
                world_time_ms,
                "contact",
                None,
                None,
                None,
                None,
                &format!("{} trust reached level {new_level}.", definition.name),
            );
        }
        push_contact_message(
            world,
            profile_id,
            contact,
            "Trust level up",
            &format!("Trust level {new_level} unlocked. New perks are available."),
            now_ms,
        );
    }
    (old_level, new_level)
}

/// Applies a choice trust delta expressed in trust levels. Clamps to 1–5 and
/// never locks the contact or removes progress permanently.
pub fn apply_choice_trust_delta(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    delta: i64,
    now_ms: i64,
) -> u8 {
    let unlocked = world.contact_level(profile_id, contact).1;
    if !unlocked {
        unlock_contact(world, profile_id, contact, "choice", now_ms);
    }
    let Some(definition) = world.contacts.get(&contact).cloned() else {
        return 0;
    };
    let multiplier = trust_multiplier(world, profile_id);
    let (old_level, new_level) = if let Some(profile) = world.profile_mut(profile_id) {
        let entry = profile
            .contacts
            .entry(contact)
            .or_insert(ContactTrustState {
                xp: 0,
                level: 1,
                unlocked: true,
            });
        let old = entry.level.max(1);
        let target = u8::try_from(
            i64::from(old)
                .saturating_add(delta)
                .clamp(1, i64::from(crate::contacts::MAX_TRUST_LEVEL)),
        )
        .unwrap_or(1);
        let target_xp = definition
            .scaled_threshold(target, multiplier)
            .unwrap_or(entry.xp);
        if target >= old {
            entry.xp = entry.xp.max(target_xp);
        } else {
            let floor = definition.scaled_threshold(target, multiplier).unwrap_or(0);
            entry.xp = entry.xp.min(floor.max(0));
        }
        entry.level = target;
        entry.unlocked = true;
        (old, target)
    } else {
        return 0;
    };
    if new_level != old_level {
        let world_time_ms = world.world_time_ms;
        if let Some(profile) = world.profile_mut(profile_id) {
            profile.push_journal(
                now_ms,
                world_time_ms,
                "trust_level",
                &format!(
                    "{} trust moved from level {old_level} to {new_level}",
                    definition.name
                ),
            );
        }
    }
    new_level
}

/// Grants service trust XP only when the contact is already unlocked, so
/// ordinary trading never reveals hidden contacts.
pub fn grant_service_trust(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    amount: i64,
    reason: &str,
    now_ms: i64,
) {
    if world.contact_level(profile_id, contact).1 {
        let _ = grant_trust_xp(world, profile_id, contact, amount, reason, now_ms);
    }
}

/// Applies a trust reward amount from a quest/reward (`trust_amount` is XP).
pub fn apply_reward_trust(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    amount: u64,
    reason: &str,
    now_ms: i64,
) -> (u8, u8) {
    grant_trust_xp(
        world,
        profile_id,
        contact,
        i64::try_from(amount).unwrap_or(i64::MAX),
        reason,
        now_ms,
    )
}
