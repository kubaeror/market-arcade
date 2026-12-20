//! Armory Pass, credits wallet, deterministic rotation offers and redemptions.
//!
//! Rules (design §12.5): pass $9.99 from Vault Balance into House Treasury;
//! max 5 concurrent active passes; each pass earns up to 40 credits at 1
//! credit per 100 XP; XP counts only after activation and progresses every
//! active pass in parallel; completing 40 credits auto-retires the pass and
//! frees a slot; passes and credits never expire; redemptions cost credits,
//! respect per-profile limits, mint reward-locked items and never refund
//! credits.

pub mod offers;
mod passes;
mod redeem;
pub mod tick;
pub mod views;

use super::contacts;
use super::events::ProgressEvent;
use super::time::{day_index, rotation_index, rotation_start_ms};
use crate::mib::MibSignal;
use crate::world::World;

pub use offers::{ArmoryOffer, armory_offer_by_id, armory_offers};
pub use passes::buy_armory_pass;
pub use redeem::redeem_armory_offer;
pub use views::{
    ArmoryHistoryView, ArmoryOfferView, ArmoryPassesView, ArmoryRedeemResult, ArmoryRotationView,
    ArmoryStatusView,
};

pub const XP_MARKET_FILL: u64 = 10;
pub const XP_VAULT_TRADE: u64 = 10;
pub const XP_CONTAINER_OPEN: u64 = 20;
pub const XP_TRADE_UP: u64 = 50;
pub const XP_STICKER_CRAFT: u64 = 25;

/// Current Armory rotation index for the world time.
#[must_use]
pub fn current_rotation_index(world: &World) -> u32 {
    rotation_index(world.world_time_ms, world.rules.armory.rotation_weeks)
}

/// Total XP required to complete one pass (40 credits × 100 XP default).
#[must_use]
pub fn pass_xp_target(world: &World) -> u32 {
    let credits = u32::from(world.rules.armory.credits_per_pass.max(1));
    let xp_per_credit = u32::try_from(world.rules.armory.xp_per_credit.max(1)).unwrap_or(100);
    credits.saturating_mul(xp_per_credit)
}

/// Grants profile XP (including quest/contract XP) and feeds active passes,
/// bounded by the per-event-type daily cap from config.
pub fn earn_profile_xp(
    world: &mut World,
    profile_id: &str,
    event_type: &str,
    amount: u64,
    now_ms: i64,
) -> u64 {
    if amount == 0 || world.profile(profile_id).is_none() {
        return 0;
    }
    if let Some(state) = world.player_progression_mut(profile_id) {
        state.xp = state.xp.saturating_add(amount);
    }
    earn_armory_xp(world, profile_id, event_type, amount, now_ms)
}

/// Feeds `amount` XP of `event_type` into active Armory passes, respecting
/// the configured per-game-day cap for that event type. Returns the XP
/// actually applied toward passes.
#[allow(clippy::too_many_lines)]
pub fn earn_armory_xp(
    world: &mut World,
    profile_id: &str,
    event_type: &str,
    amount: u64,
    now_ms: i64,
) -> u64 {
    if amount == 0 || world.profile(profile_id).is_none() {
        return 0;
    }
    let cap = world
        .rules
        .armory
        .xp_event_caps_per_day
        .get(event_type)
        .copied()
        .unwrap_or(0);
    let day = day_index(world.world_time_ms);
    let xp_per_credit = world.rules.armory.xp_per_credit.max(1);
    let target = pass_xp_target(world);
    let credits_per_pass = u32::from(world.rules.armory.credits_per_pass.max(1));
    let rotation = current_rotation_index(world);
    let world_time_ms = world.world_time_ms;
    let mut credits_granted = 0u64;
    let (active_pass_count, current_credits, profile_missing) = {
        let Some(state) = world.player_progression(profile_id) else {
            return 0;
        };
        (
            state.armory.active_pass_count(),
            state.armory.credits,
            false,
        )
    };
    let _ = (current_credits, profile_missing);
    if active_pass_count == 0 {
        // XP before activation is never banked for future passes.
        return 0;
    }
    let Some(state) = world.player_progression_mut(profile_id) else {
        return 0;
    };
    let already_today = state
        .armory
        .xp_earned_by_day
        .get(&day)
        .and_then(|map| map.get(event_type).copied())
        .unwrap_or(0);
    let allowed = if cap == 0 {
        amount
    } else {
        amount.min(cap.saturating_sub(already_today))
    };
    if allowed == 0 {
        return 0;
    }
    state
        .armory
        .xp_earned_by_day
        .entry(day)
        .or_default()
        .insert(
            event_type.to_string(),
            already_today.saturating_add(allowed),
        );
    // Trim old day buckets to the last 8 game days.
    let cutoff = day.saturating_sub(7);
    state
        .armory
        .xp_earned_by_day
        .retain(|day_key, _| *day_key >= cutoff);
    let mut completed_ids = Vec::new();
    for pass in &mut state.armory.passes {
        if pass.completed {
            continue;
        }
        let old_progress = pass.xp_credit_progress;
        let new_progress = old_progress
            .saturating_add(u32::try_from(allowed).unwrap_or(u32::MAX))
            .min(target);
        pass.xp_credit_progress = new_progress;
        let old_credits = old_progress / u32::try_from(xp_per_credit).unwrap_or(100).max(1);
        let new_credits = new_progress / u32::try_from(xp_per_credit).unwrap_or(100).max(1);
        let delta = new_credits
            .saturating_sub(old_credits)
            .min(credits_per_pass.saturating_sub(pass.credits_earned));
        if delta > 0 {
            pass.credits_earned = pass.credits_earned.saturating_add(delta);
            state.armory.credits = state.armory.credits.saturating_add(i64::from(delta));
            credits_granted = credits_granted.saturating_add(u64::from(delta));
            let rotation_key = rotation;
            state
                .armory
                .rotation_stats
                .entry(rotation_key)
                .or_default()
                .credits_earned += u64::from(delta);
        }
        if pass.xp_credit_progress >= target {
            pass.completed = true;
            pass.completed_at_ms = Some(world_time_ms);
            completed_ids.push(pass.id.clone());
            let rotation_key = pass.rotation_index;
            let rotation_stats = state.armory.rotation_stats.entry(rotation_key).or_default();
            rotation_stats.passes_completed += 1;
            state.stats.armory_pass_completed_count =
                state.stats.armory_pass_completed_count.saturating_add(1);
        }
    }
    if !completed_ids.is_empty() {
        world.progression.armory.total_passes_completed = world
            .progression
            .armory
            .total_passes_completed
            .saturating_add(completed_ids.len() as u64);
    }
    if credits_granted > 0 {
        // Notify the profile and advance armory_credits objectives.
        if let Some(profile) = world.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "armory_credits",
                "Armory credits earned",
                &format!("+{credits_granted} Armory credits from {event_type} XP."),
            );
        }
        let mut event =
            ProgressEvent::new(domain::enums::ObjectiveKind::ArmoryCredits, credits_granted);
        event.source = Some("armory".to_string());
        event.at_ms = Some(now_ms);
        world.record_progress_event(profile_id, event);
    }
    let credits_per_pass_value = world.rules.armory.credits_per_pass;
    for pass_id in completed_ids {
        if let Some(profile) = world.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "armory_pass_completed",
                "Armory Pass completed",
                &format!(
                    "{pass_id} reached {credits_per_pass_value} credits and retired; a pass slot was freed."
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "armory_pass_completed",
                &format!("Armory Pass {pass_id} completed"),
            );
        }
        if let Some(state) = world.player_progression_mut(profile_id) {
            state.push_story(
                now_ms,
                world_time_ms,
                "armory",
                None,
                None,
                None,
                None,
                "Armory Pass completed; 40 credits earned.",
            );
        }
        crate::progression::emit_progression_signal(
            world,
            MibSignal::AttentionSignal {
                sku: None,
                score_bps: 2_500,
                reason: "armory_pass_completed".to_string(),
                related_id: Some(profile_id.to_string()),
            },
        );
        contacts::evaluate_contact_unlocks(world, profile_id, now_ms);
    }
    let _ = (xp_per_credit, credits_per_pass, rotation);
    allowed
}

/// Grants Armory credits directly (quest/challenge rewards), routing through
/// rotation counters and the `armory_credits` objective event.
pub fn grant_armory_credits(
    world: &mut World,
    profile_id: &str,
    amount: u64,
    source: &str,
    now_ms: i64,
) {
    if amount == 0 || world.profile(profile_id).is_none() {
        return;
    }
    let rotation = current_rotation_index(world);
    if let Some(state) = world.player_progression_mut(profile_id) {
        state.armory.credits = state
            .armory
            .credits
            .saturating_add(i64::try_from(amount).unwrap_or(i64::MAX));
        state
            .armory
            .rotation_stats
            .entry(rotation)
            .or_default()
            .credits_earned += amount;
    }
    let mut event = ProgressEvent::new(domain::enums::ObjectiveKind::ArmoryCredits, amount);
    event.source = Some(source.to_string());
    event.at_ms = Some(now_ms);
    world.record_progress_event(profile_id, event);
}

#[must_use]
pub fn current_rotation_start_ms(world: &World) -> i64 {
    rotation_start_ms(
        current_rotation_index(world),
        world.rules.armory.rotation_weeks,
    )
}
