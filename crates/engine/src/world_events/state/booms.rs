//! Persistent boom runtime, history and view-phase helpers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Active category/collection boom runtime updated per tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomRuntime {
    /// Boom id (`boom_000001`).
    #[serde(default)]
    pub id: String,
    /// Template id.
    #[serde(default)]
    pub template_id: String,
    /// Boom kind.
    #[serde(default)]
    pub kind: String,
    /// Display title.
    #[serde(default)]
    pub title: String,
    /// Description/copy.
    #[serde(default)]
    pub description: String,
    /// Linked world event instance id.
    #[serde(default)]
    pub event_id: String,
    /// `category` or `collection`.
    #[serde(default)]
    pub target_mode: String,
    /// Target categories.
    #[serde(default)]
    pub categories: Vec<String>,
    /// Target collections.
    #[serde(default)]
    pub collections: Vec<String>,
    /// Concrete affected SKU ids.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Start time (ms).
    #[serde(default)]
    pub started_at_ms: i64,
    /// End time (ms).
    #[serde(default)]
    pub ends_at_ms: i64,
    /// Total signed reference move target in bps.
    #[serde(default)]
    pub reference_rise_bps: i64,
    /// Total signed meta popularity/demand target in bps.
    #[serde(default)]
    pub demand_rise_bps: i64,
    /// Attention score in bps.
    #[serde(default)]
    pub attention_bps: i64,
    /// Average target reference at boom start (cents). Used only as a
    /// downward bounded cooling reference during unwind (never to push up).
    #[serde(default)]
    pub entry_reference_cents: i64,
    /// Pre-boom target stock units per target SKU, used to keep supply waves
    /// conservative when boom demand inflates targets during the rise.
    #[serde(default)]
    pub entry_target_units: BTreeMap<String, u64>,
    /// Cumulative reference bps already applied.
    #[serde(default)]
    pub posted_reference_bps: i64,
    /// Cumulative demand bps already applied.
    #[serde(default)]
    pub posted_demand_bps: i64,
    /// Cumulative attention bps already emitted.
    #[serde(default)]
    pub posted_attention_bps: i64,
    /// Supply wave units target.
    #[serde(default)]
    pub supply_wave_qty: u64,
    /// Supply wave units already injected.
    #[serde(default)]
    pub supply_injected_qty: u64,
    /// Promo campaign id tied to this boom, when any.
    #[serde(default)]
    pub promo_campaign_id: Option<String>,
    /// True for bust/correction templates.
    #[serde(default)]
    pub is_bust: bool,
    /// Current phase (`rise` or `unwind`).
    #[serde(default)]
    pub phase: String,
    /// Last tick index applied (idempotency guard).
    #[serde(default)]
    pub last_update_tick: Option<u64>,
}

impl BoomRuntime {
    /// Remaining time in game ms.
    #[must_use]
    pub fn remaining_ms(&self, now_ms: i64) -> i64 {
        self.ends_at_ms.saturating_sub(now_ms).max(0)
    }
    /// Progress in bps (0..=10 000).
    #[must_use]
    pub fn progress_bps(&self, now_ms: i64) -> i64 {
        let span = self.ends_at_ms.saturating_sub(self.started_at_ms).max(1);
        let elapsed = now_ms.saturating_sub(self.started_at_ms).clamp(0, span);
        crate::valuation::mul_div_sat(elapsed, 10_000, span)
    }
    /// Whether the boom is in its rising phase at `now_ms`.
    #[must_use]
    pub fn is_rising(&self, now_ms: i64) -> bool {
        self.progress_bps(now_ms) < BOOM_GROWTH_PHASE_BPS
    }
    /// Whether the boom window is active at `now_ms`.
    #[must_use]
    pub fn is_active_at(&self, now_ms: i64) -> bool {
        now_ms >= self.started_at_ms && now_ms < self.ends_at_ms
    }
    /// Consistent phase label at `now_ms` (`rise`, `unwind` or `ended`).
    #[must_use]
    pub fn phase_at(&self, now_ms: i64) -> &'static str {
        if now_ms >= self.ends_at_ms {
            "ended"
        } else if now_ms < self.started_at_ms {
            "scheduled"
        } else if self.progress_bps(now_ms) < BOOM_GROWTH_PHASE_BPS {
            "rise"
        } else {
            "unwind"
        }
    }
}

/// Growth phase share of a boom window in bps (60% rise, 40% unwind).
pub const BOOM_GROWTH_PHASE_BPS: i64 = 6_000;

/// Bounded record of one finished boom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub template_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub started_at_ms: i64,
    #[serde(default)]
    pub ended_at_ms: i64,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub reference_applied_bps: i64,
    #[serde(default)]
    pub demand_applied_bps: i64,
    #[serde(default)]
    pub supply_injected_qty: u64,
    #[serde(default)]
    pub promo_campaign_id: Option<String>,
    #[serde(default)]
    pub is_bust: bool,
}
