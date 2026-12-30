//! Armory Pass, credits wallet, deterministic rotation offers and redemptions.
//!
//! Rules (design §12.5): pass $9.99 from Vault Balance into House Treasury;
//! max 5 concurrent active passes; each pass earns up to 40 credits at 1
//! credit per 100 XP; XP counts only after activation and progresses every
//! active pass in parallel; completing 40 credits auto-retires the pass and
//! frees a slot; passes and credits never expire; redemptions cost credits,
//! respect per-profile/bot limits, mint reward-locked items and never refund
//! credits. Profiles and non-profile bot/venue actors follow the same rules;
//! actor state lives in `ProgressionState::actor_armory`.

pub mod offers;
mod passes;
mod redeem;
pub mod tick;
pub mod views;

use super::contacts;
use super::events::ProgressEvent;
use super::state::PlayerArmoryState;
use super::time::{day_index, rotation_index, rotation_start_ms};
use crate::mib::MibSignal;
use crate::world::World;

pub(crate) use offers::ArmoryOfferMembership;
pub use offers::{ArmoryOffer, armory_credit_cost_for_sku, armory_offer_by_id, armory_offers};
pub use passes::buy_armory_pass;
pub use redeem::redeem_armory_offer;
pub use views::{
    ArmoryHistoryView, ArmoryOfferView, ArmoryPassesView, ArmoryRedeemResult, ArmoryRotationView,
    ArmoryStatusView,
};

/// XP credited by common game actions (before daily caps).
pub const XP_MARKET_FILL: u64 = 10;
/// XP for a Vault/Quiet/Wanted/Exchange/OTC trade event.
pub const XP_VAULT_TRADE: u64 = 10;
/// XP per opened container.
pub const XP_CONTAINER_OPEN: u64 = 20;
/// XP for a trade-up contract.
pub const XP_TRADE_UP: u64 = 50;
/// XP for a sticker craft.
pub const XP_STICKER_CRAFT: u64 = 25;

/// Effective redemption limit in units for one offer and actor:
/// profiles use `offer.profile_limit`; non-profile bot actors are additionally
/// capped by `armory.bot_redemption_limit_per_offer`.
#[must_use]
pub fn actor_offer_limit(world: &World, offer: &ArmoryOffer, is_profile: bool) -> u64 {
    let base = offer.profile_limit.max(1);
    if is_profile {
        base
    } else {
        base.min(u64::from(
            world.rules.armory.bot_redemption_limit_per_offer.max(1),
        ))
    }
}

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

/// Implied procurement value of one Armory credit in cents from the pass
/// price and credits earned per completed pass (`pass_price / credits_per_pass`,
/// integer half-up). Shared by the T42 fundamental anchor and armory economics.
#[must_use]
pub fn armory_credit_value_cents(world: &World) -> i64 {
    let pass_price = world.rules.armory.pass_price_cents.max(1);
    let credits = i64::from(world.rules.armory.credits_per_pass.max(1));
    crate::valuation::mul_div_sat(pass_price, 1, credits).max(1)
}

impl World {
    /// Refreshes the sparse current-rotation Armory offer membership cache.
    /// Called at world init/hydration and on rotation rollover ticks.
    pub(crate) fn refresh_armory_offer_cache(&mut self) {
        if self.catalog.skus.is_empty() {
            self.armory_offer_cache = ArmoryOfferMembership::default().into();
            return;
        }
        let next = offers::build_current_armory_membership(self);
        self.armory_offer_cache = next.into();
    }

    /// Preserves a valid persisted current-rotation membership cache across
    /// snapshot hydration; refreshes only when it is absent, empty or stale.
    pub(crate) fn hydrate_armory_offer_cache(&mut self) {
        if self.armory_offer_cache.matches(self) {
            return;
        }
        self.refresh_armory_offer_cache();
    }
}

/// Grants actor XP (profile XP plus active Armory pass XP) for `actor_id`;
/// non-profile bots only have Armory pass progress. Works for profiles and
/// non-profile venue-account actors (Task 11 hook).
pub fn earn_profile_xp(
    world: &mut World,
    actor_id: &str,
    event_type: &str,
    amount: u64,
    now_ms: i64,
) -> u64 {
    if amount == 0 || actor_id.trim().is_empty() {
        return 0;
    }
    if world.profile(actor_id).is_some()
        && let Ok(state) = world.ensure_progression_mut(actor_id)
    {
        state.xp = state.xp.saturating_add(amount);
    }
    earn_armory_xp(world, actor_id, event_type, amount, now_ms)
}

struct XpOutcome {
    applied: u64,
    credits_granted: u64,
    completed_ids: Vec<String>,
    completed_count: u64,
}

#[allow(clippy::too_many_arguments)]
fn apply_xp_to_state(
    state: &mut PlayerArmoryState,
    event_type: &str,
    allowed: u64,
    cap: u64,
    day: u64,
    xp_per_credit: u64,
    target: u32,
    credits_per_pass: u32,
    rotation: u32,
    world_time_ms: i64,
) -> XpOutcome {
    let already_today = state
        .xp_earned_by_day
        .get(&day)
        .and_then(|map| map.get(event_type).copied())
        .unwrap_or(0);
    let allowed = if cap == 0 {
        allowed
    } else {
        allowed.min(cap.saturating_sub(already_today))
    };
    if allowed == 0 {
        return XpOutcome {
            applied: 0,
            credits_granted: 0,
            completed_ids: Vec::new(),
            completed_count: 0,
        };
    }
    state.xp_earned_by_day.entry(day).or_default().insert(
        event_type.to_string(),
        already_today.saturating_add(allowed),
    );
    let cutoff = day.saturating_sub(7);
    state
        .xp_earned_by_day
        .retain(|day_key, _| *day_key >= cutoff);
    let mut credits_granted = 0u64;
    let mut completed_ids = Vec::new();
    let xp_per_credit_u32 = u32::try_from(xp_per_credit).unwrap_or(100).max(1);
    for pass in &mut state.passes {
        if pass.completed {
            continue;
        }
        let old_progress = pass.xp_credit_progress;
        let new_progress = old_progress
            .saturating_add(u32::try_from(allowed).unwrap_or(u32::MAX))
            .min(target);
        pass.xp_credit_progress = new_progress;
        let old_credits = old_progress / xp_per_credit_u32;
        let new_credits = new_progress / xp_per_credit_u32;
        let delta = new_credits
            .saturating_sub(old_credits)
            .min(credits_per_pass.saturating_sub(pass.credits_earned));
        if delta > 0 {
            pass.credits_earned = pass.credits_earned.saturating_add(delta);
            state.credits = state.credits.saturating_add(i64::from(delta));
            credits_granted = credits_granted.saturating_add(u64::from(delta));
            state
                .rotation_stats
                .entry(rotation)
                .or_default()
                .credits_earned += u64::from(delta);
        }
        if pass.xp_credit_progress >= target {
            pass.completed = true;
            pass.completed_at_ms = Some(world_time_ms);
            completed_ids.push(pass.id.clone());
            state
                .rotation_stats
                .entry(pass.rotation_index)
                .or_default()
                .passes_completed += 1;
        }
    }
    let completed_count = completed_ids.len() as u64;
    XpOutcome {
        applied: allowed,
        credits_granted,
        completed_ids,
        completed_count,
    }
}

/// Feeds `amount` XP of `event_type` into `actor_id`'s active Armory passes,
/// respecting the configured per-game-day cap for that event type. Returns
/// the XP actually applied toward passes. XP earned before activation is not
/// banked; bots use the same call.
#[allow(clippy::too_many_lines)]
pub fn earn_armory_xp(
    world: &mut World,
    actor_id: &str,
    event_type: &str,
    amount: u64,
    now_ms: i64,
) -> u64 {
    if amount == 0 || actor_id.trim().is_empty() {
        return 0;
    }
    let Some(active_pass_count) = world
        .armory_state_for(actor_id)
        .map(PlayerArmoryState::active_pass_count)
    else {
        return 0;
    };
    if active_pass_count == 0 {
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
    let is_profile = world.profile(actor_id).is_some();
    let outcome = {
        let Ok(state) = world.ensure_armory_state_mut(actor_id) else {
            return 0;
        };
        apply_xp_to_state(
            state,
            event_type,
            amount,
            cap,
            day,
            xp_per_credit,
            target,
            credits_per_pass,
            rotation,
            world_time_ms,
        )
    };
    if outcome.completed_count > 0 {
        world.progression.armory.total_passes_completed = world
            .progression
            .armory
            .total_passes_completed
            .saturating_add(outcome.completed_count);
        if is_profile && let Some(state) = world.player_progression_mut(actor_id) {
            state.stats.armory_pass_completed_count = state
                .stats
                .armory_pass_completed_count
                .saturating_add(outcome.completed_count);
        }
    }
    if outcome.credits_granted > 0 {
        if is_profile && let Some(profile) = world.profile_mut(actor_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "armory_credits",
                "Armory credits earned",
                &format!(
                    "+{} Armory credits from {event_type} XP.",
                    outcome.credits_granted
                ),
            );
        }
        let mut event = ProgressEvent::new(
            domain::enums::ObjectiveKind::ArmoryCredits,
            outcome.credits_granted,
        );
        event.source = Some("armory".to_string());
        event.at_ms = Some(now_ms);
        world.record_progress_event(actor_id, event);
    }
    let credits_per_pass_value = world.rules.armory.credits_per_pass;
    for pass_id in outcome.completed_ids {
        if is_profile {
            if let Some(profile) = world.profile_mut(actor_id) {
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
            if let Some(state) = world.player_progression_mut(actor_id) {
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
            contacts::evaluate_contact_unlocks(world, actor_id, now_ms);
        }
        crate::progression::emit_progression_signal(
            world,
            MibSignal::AttentionSignal {
                sku: None,
                score_bps: 2_500,
                reason: "armory_pass_completed".to_string(),
                related_id: Some(actor_id.to_string()),
            },
        );
    }
    outcome.applied
}

/// Grants Armory credits directly (quest/challenge rewards), routing through
/// rotation counters and the `armory_credits` objective event. Accepts
/// profiles and non-profile actors.
pub fn grant_armory_credits(
    world: &mut World,
    actor_id: &str,
    amount: u64,
    source: &str,
    now_ms: i64,
) {
    if amount == 0 || actor_id.trim().is_empty() {
        return;
    }
    let rotation = current_rotation_index(world);
    let is_profile = world.profile(actor_id).is_some();
    if let Ok(state) = world.ensure_armory_state_mut(actor_id) {
        state.credits = state
            .credits
            .saturating_add(i64::try_from(amount).unwrap_or(i64::MAX));
        state
            .rotation_stats
            .entry(rotation)
            .or_default()
            .credits_earned += amount;
    }
    if is_profile {
        let mut event = ProgressEvent::new(domain::enums::ObjectiveKind::ArmoryCredits, amount);
        event.source = Some(source.to_string());
        event.at_ms = Some(now_ms);
        world.record_progress_event(actor_id, event);
    }
}

#[must_use]
pub fn current_rotation_start_ms(world: &World) -> i64 {
    rotation_start_ms(
        current_rotation_index(world),
        world.rules.armory.rotation_weeks,
    )
}
