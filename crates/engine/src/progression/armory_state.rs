//! Armory persistent state types (wallet, passes, redemptions, rotations).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryPass {
    /// Pass id (`apass_000001`).
    pub id: String,
    /// World time when the pass was bought/activated.
    pub activated_at_ms: i64,
    /// XP credited toward this pass (`0..=4000` for the default 40×100 XP).
    pub xp_credit_progress: u32,
    /// Whether the pass reached 40 credits and auto-retired.
    pub completed: bool,
    /// World time when the pass completed.
    #[serde(default)]
    pub completed_at_ms: Option<i64>,
    /// Rotation index at activation.
    #[serde(default)]
    pub rotation_index: u32,
    /// Credits earned by this pass so far.
    #[serde(default)]
    pub credits_earned: u32,
}

/// One Armory offer redemption by a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryRedemption {
    /// Redemption id (`ared_000001`).
    pub id: String,
    /// Offer id redeemed.
    pub offer_id: String,
    /// Rotation index of the offer.
    pub rotation_index: u32,
    /// Minted SKU.
    pub sku: String,
    /// Minted quantity.
    pub qty: u64,
    /// Armory credits spent.
    pub cost_credits: u64,
    /// Minted instance id when unique.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Minted stack id when stackable.
    #[serde(default)]
    pub stack_id: Option<String>,
    /// World time of redemption.
    pub world_time_ms: i64,
    /// Reward lock expiry in game time.
    pub unlock_at_ms: i64,
}

/// Per-rotation Armory counters for a profile (achievements/history).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArmoryRotationPlayerStats {
    /// Credits earned during this rotation (passes + rewards).
    #[serde(default)]
    pub credits_earned: u64,
    /// Credits spent on offers during this rotation.
    #[serde(default)]
    pub credits_spent: u64,
    /// Redemptions completed during this rotation.
    #[serde(default)]
    pub redemptions: u64,
    /// Passes completed during this rotation.
    #[serde(default)]
    pub passes_completed: u64,
}

/// Per-profile Armory wallet, passes, redemptions and daily XP caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlayerArmoryState {
    /// Armory credits wallet (never expires).
    #[serde(default)]
    pub credits: i64,
    /// Pass history in activation order (completed passes remain listed).
    #[serde(default)]
    pub passes: Vec<ArmoryPass>,
    /// Next pass serial.
    #[serde(default = "one")]
    pub next_pass_serial: u64,
    /// Redemption history.
    #[serde(default)]
    pub redemptions: Vec<ArmoryRedemption>,
    /// Next redemption serial.
    #[serde(default = "one")]
    pub next_redemption_serial: u64,
    /// Per-rotation counters keyed by rotation index.
    #[serde(default)]
    pub rotation_stats: BTreeMap<u32, ArmoryRotationPlayerStats>,
    /// XP earned per game day per event type (daily caps).
    #[serde(default)]
    pub xp_earned_by_day: BTreeMap<u64, BTreeMap<String, u64>>,
}

impl PlayerArmoryState {
    /// Active (not yet completed) passes.
    #[must_use]
    pub fn active_passes(&self) -> Vec<&ArmoryPass> {
        self.passes.iter().filter(|pass| !pass.completed).collect()
    }

    /// Number of active passes.
    #[must_use]
    pub fn active_pass_count(&self) -> usize {
        self.passes.iter().filter(|pass| !pass.completed).count()
    }

    /// Redemption count for one offer id across history.
    #[must_use]
    pub fn redemptions_for(&self, offer_id: &str) -> u64 {
        self.redemptions
            .iter()
            .filter(|redemption| redemption.offer_id == offer_id)
            .map(|redemption| redemption.qty.max(1))
            .sum()
    }
}

const fn one() -> u64 {
    1
}

/// One Armory rotation record kept in world history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryRotationRecord {
    /// Rotation index.
    pub rotation_index: u32,
    /// Start world time (if known when first observed).
    pub observed_at_ms: i64,
    /// End world time (exclusive).
    pub ends_at_ms: i64,
}

/// World-level Armory state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArmoryWorldState {
    /// Current rotation index (tick-updated; derived on lazy init).
    #[serde(default)]
    pub current_rotation_index: u32,
    /// Whether rotation tracking has been initialized.
    #[serde(default)]
    pub initialized: bool,
    /// Rotation change history (bounded).
    #[serde(default)]
    pub rotation_history: Vec<ArmoryRotationRecord>,
    /// Total passes bought across all profiles (audit/Armory Wire).
    #[serde(default)]
    pub total_passes_bought: u64,
    /// Total redemptions across all profiles.
    #[serde(default)]
    pub total_redemptions: u64,
    /// Total credits spent across all profiles.
    #[serde(default)]
    pub total_credits_spent: u64,
    /// Total passes completed across all profiles.
    #[serde(default)]
    pub total_passes_completed: u64,
}
