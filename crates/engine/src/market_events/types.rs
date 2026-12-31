use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Hard caps for T57 runtime state (config lowers these further).
pub const MAX_MARKET_EVENTS_LIVE: usize = 16;
/// Maximum retained resolved event history records.
pub const MAX_MARKET_EVENTS_HISTORY: usize = 128;
/// Maximum retained durable event-id → resolution outcome records (kept
/// independently of bounded public history eviction for late-settling T45 and
/// prediction contracts).
pub const MAX_MARKET_EVENT_RESOLUTIONS: usize = 512;
/// Maximum stored template-text chars.
pub(super) const MAX_TEXT_CHARS: usize = 320;

pub(super) fn truncate_chars(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

pub(super) fn family_label(family: &str) -> &'static str {
    match family {
        "tournament" => "esports tournament",
        "regulatory" => "regulatory",
        "narrative" => "narrative",
        _ => "event",
    }
}

/// One scheduled, active or resolved event-market runtime record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventRuntime {
    /// Stable runtime id (`mevent_000001`).
    pub id: String,
    /// Monotonic serial.
    #[serde(default)]
    pub serial: u64,
    /// Content template id.
    pub template_id: String,
    /// Family (`tournament`, `regulatory`, `narrative`).
    pub family: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// World-event kind published on a YES resolution (T45 linkage).
    #[serde(default)]
    pub outcome_event_kind: String,
    /// Linked prediction template id.
    #[serde(default)]
    pub linked_prediction_template: String,
    /// Descriptive influence-channel tags copied from the content template and
    /// surfaced in public views/audit rows. Runtime effect gating uses the
    /// bounded shock fields below; channels are not branched on.
    #[serde(default)]
    pub channels: Vec<String>,
    /// Target catalog categories.
    #[serde(default)]
    pub target_categories: Vec<String>,
    /// Deterministically selected target SKUs.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Scheduled start game time.
    pub starts_at_ms: i64,
    /// Scheduled resolution game time.
    pub resolves_at_ms: i64,
    /// Duration in game ticks.
    #[serde(default)]
    pub duration_ticks: u64,
    /// Bounded demand shock in bps.
    #[serde(default)]
    pub demand_shock_bps: i64,
    /// Bounded supply/reference shock in bps.
    #[serde(default)]
    pub supply_shock_bps: i64,
    /// Bounded attention shock in bps.
    #[serde(default)]
    pub attention_bps: i64,
    /// Baseline YES probability weight in bps.
    #[serde(default)]
    pub outcome_yes_weight_bps: i64,
    /// Whether bounded effects were applied once.
    #[serde(default)]
    pub effects_applied: bool,
    /// `scheduled`, `active` or `resolved`.
    #[serde(default)]
    pub status: String,
    /// Resolved outcome (`None` until resolution; never leaks early).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_yes: Option<bool>,
    /// Resolution game time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at_ms: Option<i64>,
    /// Season index when scheduled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_index: Option<u64>,
}

/// Durable bounded event-id → outcome record retained beyond history pruning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventResolutionRecord {
    /// Runtime event id.
    pub event_id: String,
    /// Template id.
    #[serde(default)]
    pub template_id: String,
    /// Event family.
    #[serde(default)]
    pub family: String,
    /// Outcome world-event kind (T45 linkage).
    #[serde(default)]
    pub outcome_event_kind: String,
    /// Resolved binary outcome.
    #[serde(default)]
    pub outcome_yes: bool,
    /// Resolution game time.
    #[serde(default)]
    pub resolved_at_ms: i64,
    /// Monotonic serial.
    #[serde(default)]
    pub serial: u64,
}

/// Persisted T57 event-market state (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventsState {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub next_serial: u64,
    #[serde(default)]
    pub last_tick: Option<u64>,
    #[serde(default)]
    pub last_schedule_tick: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scheduled: Vec<MarketEventRuntime>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<MarketEventRuntime>,
    /// Durable bounded resolution index keyed by event id; survives history
    /// eviction so late-settling contracts still observe the outcome.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resolutions: BTreeMap<String, MarketEventResolutionRecord>,
    #[serde(default)]
    pub total_scheduled: u64,
    #[serde(default)]
    pub total_resolved: u64,
    #[serde(default)]
    pub total_yes: u64,
    #[serde(default)]
    pub total_no: u64,
    #[serde(default)]
    pub effects_applied_count: u64,
}

impl MarketEventsState {
    /// Whether no T57 state has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        // Idle tick guards (`initialized`, `last_tick`, `last_schedule_tick`)
        // are intentionally not part of emptiness so enabled-but-idle worlds
        // omit T57 state from snapshots.
        self.next_serial == 0
            && self.scheduled.is_empty()
            && self.history.is_empty()
            && self.resolutions.is_empty()
            && self.total_scheduled == 0
            && self.total_resolved == 0
            && self.total_yes == 0
            && self.total_no == 0
            && self.effects_applied_count == 0
    }
}

/// Public view of one event-market runtime record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventView {
    /// Runtime id.
    pub id: String,
    /// Template id.
    pub template_id: String,
    /// Family.
    pub family: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// World-event kind on a YES resolution.
    pub outcome_event_kind: String,
    /// Linked prediction template id.
    pub linked_prediction_template: String,
    /// Descriptive influence-channel tags copied from the content template;
    /// surfaced for audit/UI and not branched on by runtime effects.
    #[serde(default)]
    pub channels: Vec<String>,
    /// Target categories.
    pub target_categories: Vec<String>,
    /// Target SKUs.
    pub targets: Vec<String>,
    /// Target catalog display names.
    pub target_names: Vec<String>,
    /// Start game time.
    pub starts_at_ms: i64,
    /// Resolution game time.
    pub resolves_at_ms: i64,
    /// Duration in game ticks.
    pub duration_ticks: u64,
    /// Bounded demand shock in bps.
    pub demand_shock_bps: i64,
    /// Bounded supply/reference shock in bps.
    pub supply_shock_bps: i64,
    /// Bounded attention shock in bps.
    pub attention_bps: i64,
    /// Whether bounded effects were applied once.
    pub effects_applied: bool,
    /// `scheduled`, `active` or `resolved`.
    pub status: String,
    /// Resolved outcome (`None` while scheduled/active).
    #[serde(default)]
    pub outcome_yes: Option<bool>,
    /// Resolution game time.
    #[serde(default)]
    pub resolved_at_ms: Option<i64>,
    /// Season index when scheduled.
    #[serde(default)]
    pub season_index: Option<u64>,
}

/// Public T57 event-market overview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventsView {
    /// Whether T57 event markets are enabled.
    pub enabled: bool,
    /// Scheduled/active event rows.
    pub scheduled: Vec<MarketEventView>,
    /// Resolved event history rows (oldest first, bounded).
    pub history: Vec<MarketEventView>,
    /// Total scheduled count.
    pub total_scheduled: u64,
    /// Total resolved count.
    pub total_resolved: u64,
    /// Total YES outcomes.
    pub total_yes: u64,
    /// Total NO outcomes.
    pub total_no: u64,
    /// Total bounded effect applications.
    pub effects_applied_count: u64,
}
