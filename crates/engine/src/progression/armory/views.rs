//! Armory read views and redemption result types.

use serde::{Deserialize, Serialize};

use super::super::state::{ArmoryPass, ArmoryRedemption};
use super::offers::{ArmoryOffer, armory_offers};
use super::{current_rotation_index, current_rotation_start_ms, pass_xp_target};
use crate::world::World;

/// Armory offer card with profile redemption progress and market context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryOfferView {
    /// Offer fields.
    #[serde(flatten)]
    pub offer: ArmoryOffer,
    /// Current FVM estimate in cents.
    pub estimated_fvm_cents: i64,
    /// Units already redeemed by this profile for this offer.
    pub redeemed: u64,
    /// Remaining units redeemable by this profile.
    pub remaining_limit: u64,
    /// Whether the profile has enough credits right now.
    pub affordable: bool,
    /// Whether the profile can redeem one unit right now.
    pub can_redeem: bool,
    /// Whether current live FVM exceeds one of the configured redemption EV /
    /// value caps (reason that `can_redeem` is false even when affordable and
    /// within the profile limit).
    pub value_limit_reached: bool,
}

/// Rotation calendar/status view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryRotationView {
    /// Current deterministic rotation index.
    pub rotation_index: u32,
    /// Theme label.
    pub theme: String,
    /// Rotation start game time.
    pub started_at_ms: i64,
    /// Rotation end game time (exclusive).
    pub ends_at_ms: i64,
    /// Rotation length in weeks.
    pub rotation_weeks: u8,
    /// Milliseconds remaining until rollover.
    pub remaining_ms: i64,
}

/// Active/completed passes summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryPassesView {
    /// Maximum concurrent active passes.
    pub max_active_passes: u8,
    /// Number of active passes.
    pub active_count: usize,
    /// Free slots remaining.
    pub free_slots: usize,
    /// Pass price in cents.
    pub pass_price_cents: i64,
    /// Credits per pass (40).
    pub credits_per_pass: u8,
    /// XP per credit (100).
    pub xp_per_credit: u64,
    /// Full XP target per pass (4000).
    pub xp_target: u32,
    /// All passes (active then completed), newest first.
    pub passes: Vec<ArmoryPass>,
}

/// Full Armory status payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryStatusView {
    /// Rotation calendar.
    pub rotation: ArmoryRotationView,
    /// Pass summary.
    pub passes: ArmoryPassesView,
    /// Credits wallet.
    pub credits: i64,
    /// Daily XP caps per event type.
    pub xp_event_caps_per_day: std::collections::BTreeMap<String, u64>,
    /// Effective Armory-related perks (Hana armory info).
    pub preview_lead_days: i64,
    /// Current rotation offers.
    pub offers: Vec<ArmoryOfferView>,
    /// Maximum offers count.
    pub offer_count: usize,
}

/// Redemption history payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryHistoryView {
    /// Credits currently available.
    pub credits: i64,
    /// Lifetime credits earned (stats + active pass credits).
    pub lifetime_credits_earned: u64,
    /// Lifetime credits spent.
    pub lifetime_credits_spent: u64,
    /// Lifetime redemptions.
    pub lifetime_redemptions: u64,
    /// Redemption history newest first.
    pub redemptions: Vec<ArmoryRedemption>,
    /// World rotation history.
    pub rotations: Vec<super::super::state::ArmoryRotationRecord>,
}

/// Result of redeeming an Armory offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryRedeemResult {
    /// Redeemed offer.
    pub offer: ArmoryOffer,
    /// Redemption record.
    pub redemption: ArmoryRedemption,
    /// Credits remaining after the redemption.
    pub credits_after: i64,
    /// Cost basis assigned to the minted item(s) in cents.
    pub cost_basis_cents: i64,
}

impl World {
    /// Current rotation view.
    #[must_use]
    pub fn armory_rotation_view(&self) -> ArmoryRotationView {
        let rotation_weeks = self.rules.armory.rotation_weeks;
        let index = current_rotation_index(self);
        let started = current_rotation_start_ms(self);
        let span = super::super::time::rotation_ms(rotation_weeks);
        let theme = if super::offers::rotation_has_offers(self, index) {
            super::offers::rotation_theme_name(index).to_string()
        } else {
            "Armory Picks".to_string()
        };
        ArmoryRotationView {
            rotation_index: index,
            theme,
            started_at_ms: started,
            ends_at_ms: started.saturating_add(span),
            rotation_weeks,
            remaining_ms: started
                .saturating_add(span)
                .saturating_sub(self.world_time_ms)
                .max(0),
        }
    }

    /// Offers for the current rotation enriched for `profile_id`.
    #[must_use]
    pub fn armory_offer_views(&self, actor_id: &str) -> Vec<ArmoryOfferView> {
        let rotation = current_rotation_index(self);
        let state = self.armory_state_for(actor_id);
        let credits = state.map_or(0, |state| state.credits);
        let is_profile = self.profile(actor_id).is_some();
        let rotation_redeemed: u64 = state.map_or(0, |state| {
            state
                .redemptions
                .iter()
                .filter(|redemption| redemption.rotation_index == rotation)
                .map(|redemption| redemption.qty.max(1))
                .sum()
        });
        let rotation_remaining = if is_profile {
            u64::MAX
        } else {
            self.rules
                .armory
                .bot_redemption_limit_per_rotation
                .max(1)
                .saturating_sub(rotation_redeemed)
        };
        armory_offers(self, rotation)
            .into_iter()
            .map(|offer| {
                let redeemed = state.map_or(0, |state| state.redemptions_for(&offer.id));
                let offer_limit = super::actor_offer_limit(self, &offer, is_profile);
                let remaining_limit = offer_limit.saturating_sub(redeemed).min(rotation_remaining);
                let affordable = credits >= i64::try_from(offer.cost_credits).unwrap_or(i64::MAX);
                let value_limit_reached =
                    super::offers::check_offer_current_value(self, &offer).is_err();
                let value_allowed = !value_limit_reached;
                ArmoryOfferView {
                    estimated_fvm_cents: self
                        .sku_fvm_cents(&offer.sku)
                        .saturating_mul(i64::try_from(offer.qty).unwrap_or(1)),
                    redeemed,
                    remaining_limit,
                    affordable,
                    can_redeem: affordable && remaining_limit >= offer.qty && value_allowed,
                    value_limit_reached,
                    offer,
                }
            })
            .collect()
    }

    /// Passes summary for `profile_id`.
    #[must_use]
    pub fn armory_passes_view(&self, actor_id: &str) -> ArmoryPassesView {
        let state = self.armory_state_for(actor_id);
        let mut passes: Vec<ArmoryPass> =
            state.map(|state| state.passes.clone()).unwrap_or_default();
        passes.reverse();
        let active_count = passes.iter().filter(|pass| !pass.completed).count();
        let max_active = self.rules.armory.max_active_passes;
        ArmoryPassesView {
            max_active_passes: max_active,
            active_count,
            free_slots: usize::from(max_active).saturating_sub(active_count),
            pass_price_cents: self.rules.armory.pass_price_cents,
            credits_per_pass: self.rules.armory.credits_per_pass,
            xp_per_credit: self.rules.armory.xp_per_credit,
            xp_target: pass_xp_target(self),
            passes,
        }
    }

    /// Full Armory status payload for `profile_id`.
    #[must_use]
    pub fn armory_status_view(&self, actor_id: &str) -> ArmoryStatusView {
        let rotation = self.armory_rotation_view();
        let passes = self.armory_passes_view(actor_id);
        let offers = self.armory_offer_views(actor_id);
        let credits = self.armory_credits_for(actor_id);
        ArmoryStatusView {
            rotation,
            passes,
            credits,
            xp_event_caps_per_day: self.rules.armory.xp_event_caps_per_day.clone(),
            preview_lead_days: super::super::perks::rotation_preview_lead_days(self, actor_id),
            offer_count: offers.len(),
            offers,
        }
    }

    /// Armory history payload for `profile_id`.
    #[must_use]
    pub fn armory_history_view(&self, actor_id: &str) -> ArmoryHistoryView {
        let state = self.armory_state_for(actor_id);
        let mut redemptions = state
            .map(|state| state.redemptions.clone())
            .unwrap_or_default();
        redemptions.reverse();
        let is_profile = self.profile(actor_id).is_some();
        let profile = self.player_progression(actor_id);
        let (lifetime_credits_earned, lifetime_credits_spent, lifetime_redemptions) = if is_profile
        {
            (
                profile
                    .as_ref()
                    .map_or(0, |state| state.stats.armory_credits_earned),
                profile
                    .as_ref()
                    .map_or(0, |state| state.stats.armory_credits_spent),
                profile
                    .as_ref()
                    .map_or(0, |state| state.stats.armory_redeem_count),
            )
        } else {
            state.map_or((0, 0, 0), |state| {
                (
                    state
                        .rotation_stats
                        .values()
                        .map(|stats| stats.credits_earned)
                        .sum(),
                    state
                        .rotation_stats
                        .values()
                        .map(|stats| stats.credits_spent)
                        .sum(),
                    state
                        .rotation_stats
                        .values()
                        .map(|stats| stats.redemptions)
                        .sum(),
                )
            })
        };
        ArmoryHistoryView {
            credits: state.map_or(0, |state| state.credits),
            lifetime_credits_earned,
            lifetime_credits_spent,
            lifetime_redemptions,
            redemptions,
            rotations: self.progression.armory.rotation_history.clone(),
        }
    }
}
