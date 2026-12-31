use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Maximum distinct successful actors retained per venue in metrics.
const MAX_SUCCESS_ACTORS_PER_VENUE: usize = 64;

/// One scheduler venue/action family. Ordered canonically for metrics/tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotVenue {
    /// Primary Market strategy actions (orders, trades, market liquidity).
    Market,
    /// VAULT730 retail checkout / buyback actions.
    Vault,
    /// Exchange offer create/counter/accept actions.
    Exchange,
    /// OTC negotiated block trades.
    Otc,
    /// Quiet Desk indications, deal creation, counter/accept lifecycle.
    Quiet,
    /// Wanted Board create/fulfill/cancel actions (expiry owned by venue tick).
    Wanted,
    /// Bundle/Auction/Liquidation lot create/buy/consign/bid actions.
    Lots,
    /// Prediction market participation across multiple archetypes.
    Predictions,
    /// Collector Circle certification.
    Circle,
    /// Profile-gated Games Arcade case/battle/upgrader hooks.
    Games,
    /// Unboxer containers, trade-ups, sticker craft and output listing.
    Craft,
    /// Armory Pass purchase and redemption.
    Armory,
}

impl BotVenue {
    /// All venue families in canonical deterministic order.
    pub const ALL: [Self; 12] = [
        Self::Market,
        Self::Vault,
        Self::Exchange,
        Self::Otc,
        Self::Quiet,
        Self::Wanted,
        Self::Lots,
        Self::Predictions,
        Self::Circle,
        Self::Games,
        Self::Craft,
        Self::Armory,
    ];

    /// Stable `snake_case` key used by metrics and reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::Vault => "vault",
            Self::Exchange => "exchange",
            Self::Otc => "otc",
            Self::Quiet => "quiet",
            Self::Wanted => "wanted",
            Self::Lots => "lots",
            Self::Predictions => "predictions",
            Self::Circle => "circle",
            Self::Games => "games",
            Self::Craft => "craft",
            Self::Armory => "armory",
        }
    }
}

/// Per venue/archetype activity counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotActivityCounters {
    /// Actions that produced a real engine mutation.
    #[serde(default)]
    pub successful: u64,
    /// Actions attempted but rejected/failed by the engine.
    #[serde(default)]
    pub failed: u64,
    /// Actions skipped due to eligibility, cooldown, inventory or opportunity gaps.
    #[serde(default)]
    pub skipped: u64,
    /// Fair-turn slots where no venue/opportunity could be served (starvation).
    #[serde(default)]
    pub starved: u64,
}

impl BotActivityCounters {
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.successful == 0 && self.failed == 0 && self.skipped == 0 && self.starved == 0
    }

    fn add(&mut self, other: Self) {
        self.successful = self.successful.saturating_add(other.successful);
        self.failed = self.failed.saturating_add(other.failed);
        self.skipped = self.skipped.saturating_add(other.skipped);
        self.starved = self.starved.saturating_add(other.starved);
    }

    fn record(&mut self, outcome: BotActionOutcome) {
        match outcome {
            BotActionOutcome::Success => {
                self.successful = self.successful.saturating_add(1);
            }
            BotActionOutcome::Failed => {
                self.failed = self.failed.saturating_add(1);
            }
            BotActionOutcome::Skipped => {
                self.skipped = self.skipped.saturating_add(1);
            }
            BotActionOutcome::Starved => {
                self.starved = self.starved.saturating_add(1);
            }
        }
    }
}

/// Bounded cumulative scheduler activity metrics keyed by venue/archetype.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotActivityMetrics {
    /// Venue key → archetype key → counters (fixed bounded key space).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_venue_archetype: BTreeMap<String, BTreeMap<String, BotActivityCounters>>,
    /// Bounded sample of distinct successful actor ids per venue.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub success_actors_by_venue: BTreeMap<String, Vec<String>>,
}

/// Compact persisted scheduler fairness/starvation counters for T50/T58.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotSchedulerCounters {
    /// Total fair-turn action slots processed.
    #[serde(default)]
    pub total_actions: u64,
    /// Slots whose primary venue/opportunity was starved.
    #[serde(default)]
    pub starved: u64,
    /// Selected agents skipped late because they became inactive/stale.
    #[serde(default)]
    pub late_skips: u64,
    /// Tick-level fairness window violations across active agents.
    #[serde(default)]
    pub fairness_violations: u64,
    /// Ticks observed by the scheduler.
    #[serde(default)]
    pub fairness_ticks: u64,
    /// Worst observed tick gap between scheduler turns for an active agent.
    #[serde(default)]
    pub max_fairness_gap_ticks: u64,
    /// Full active-registry index rebuilds (legacy load/first tick only).
    #[serde(default)]
    pub agent_index_rebuilds: u64,
    /// Cumulative agent slots inspected by fair selection.
    #[serde(default)]
    pub agent_slots_visited: u64,
}

impl BotSchedulerCounters {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.total_actions == 0
            && self.starved == 0
            && self.late_skips == 0
            && self.fairness_violations == 0
            && self.fairness_ticks == 0
            && self.max_fairness_gap_ticks == 0
            && self.agent_index_rebuilds == 0
            && self.agent_slots_visited == 0
    }
}

/// One persisted active-agent slot in the fair per-archetype queues.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotSchedulerSlot {
    /// Firm id (stable deterministic queue key).
    pub firm_id: String,
    /// Tick index when the agent became active/served baseline.
    #[serde(default)]
    pub first_seen_tick: u64,
}

impl BotActivityMetrics {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_venue_archetype.is_empty() && self.success_actors_by_venue.is_empty()
    }

    /// Counters for one venue/archetype pair.
    #[must_use]
    pub fn counters(&self, venue: BotVenue, archetype: &str) -> BotActivityCounters {
        self.by_venue_archetype
            .get(venue.as_str())
            .and_then(|by_arch| by_arch.get(archetype))
            .copied()
            .unwrap_or_default()
    }

    /// Summed counters across all archetypes for one venue.
    #[must_use]
    pub fn venue_totals(&self, venue: BotVenue) -> BotActivityCounters {
        let mut total = BotActivityCounters::default();
        if let Some(by_arch) = self.by_venue_archetype.get(venue.as_str()) {
            for counters in by_arch.values() {
                total.add(*counters);
            }
        }
        total
    }

    /// Summed counters across all venues for one archetype.
    #[must_use]
    pub fn archetype_totals(&self, archetype: &str) -> BotActivityCounters {
        let mut total = BotActivityCounters::default();
        for by_arch in self.by_venue_archetype.values() {
            if let Some(counters) = by_arch.get(archetype) {
                total.add(*counters);
            }
        }
        total
    }

    /// Deterministic bounded list of distinct actors with successes on `venue`.
    #[must_use]
    pub fn venue_success_actors(&self, venue: BotVenue) -> &[String] {
        self.success_actors_by_venue
            .get(venue.as_str())
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn record(
        &mut self,
        venue: BotVenue,
        archetype: &str,
        outcome: BotActionOutcome,
        actor_id: &str,
    ) {
        let counters = self
            .by_venue_archetype
            .entry(venue.as_str().to_string())
            .or_default()
            .entry(archetype.to_string())
            .or_default();
        counters.record(outcome);
        if outcome == BotActionOutcome::Success {
            let actors = self
                .success_actors_by_venue
                .entry(venue.as_str().to_string())
                .or_default();
            if actors.len() < MAX_SUCCESS_ACTORS_PER_VENUE
                && !actors.iter().any(|existing| existing == actor_id)
            {
                actors.push(actor_id.to_string());
                actors.sort();
            }
        }
    }
}

/// Internal action outcome used for counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BotActionOutcome {
    Success,
    Failed,
    Skipped,
    Starved,
}

/// Transient per-tick scheduler runtime stats (never serialized).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BotSchedulerTickStats {
    /// Total fair-turn action slots processed this tick (bounded).
    pub total_actions: u32,
    /// Agent firm id → action slots processed this tick.
    pub agent_actions: BTreeMap<String, u32>,
    /// Archetype → action slots processed this tick.
    pub archetype_actions: BTreeMap<String, u32>,
    /// Venue key → action slots processed this tick.
    pub venue_actions: BTreeMap<String, u32>,
    /// Bounded book-index SKUs inspected while building opportunity queues.
    pub order_book_skus_visited: u32,
    /// Bounded opportunity-map entries scanned while rebuilding queues.
    pub opportunity_entries_scanned: u32,
    /// Bounded Quiet inventory index entries inspected while rebuilding queues.
    pub quiet_inventory_items_visited: u32,
    /// Fairness window budget enforced by overdue-first selection.
    pub fairness_window_ticks: u64,
    /// Active agents overdue at the start of the tick.
    pub fairness_overdue_agents: u32,
    /// Action slots assigned to overdue agents this tick.
    pub fairness_overdue_served: u32,
    /// Active agents still missing a turn inside the fairness window.
    pub fairness_window_violations: u32,
    /// Per-agent action cap enforced from `SimulationSchedulerConfig`.
    pub max_actions_per_agent_per_tick: u32,
    /// Deadline hook budget copied from `SimulationSchedulerConfig` (T48).
    pub tick_deadline_ms: u64,
    /// Speed-scaled action budget share in bps (10 000 at x1).
    pub scheduler_budget_bps: i64,
    /// T55 deterministic season/bucket/burst activity multiplier in bps.
    pub calendar_activity_multiplier_bps: i64,
    /// Current deterministic season index.
    pub calendar_season_index: u64,
    /// Whether a deterministic daily burst window is active this tick.
    pub calendar_burst_active: bool,
    /// Burst extra-action cap applied when a burst is active (0 otherwise).
    pub calendar_burst_actions_cap: u32,
    /// Extra due selections enabled by high-activity calendar windows.
    pub calendar_extra_due_slots: u32,
    /// Effective per-tick action budget after speed scaling and fairness floor.
    pub effective_actions_per_tick: u32,
    /// Minimum slots per tick required to cover active agents in the window.
    pub fairness_min_required_agents: u32,
    /// Inactive/retired/bankrupt agents skipped without scheduler turns.
    pub inactive_agents_skipped: u32,
    /// Late skips of selected agents that became inactive/stale.
    pub starvation_late_skips: u32,
    /// Worst active-agent turn gap observed at the end of this tick.
    pub fairness_max_gap_ticks: u64,
    /// Full active-agent registry rows scanned to rebuild the index this tick
    /// (zero after initialization/hydration rebuild).
    pub active_agents_scanned: u32,
    /// Active-agent slots inspected for selection/fairness this tick (bounded
    /// by the action budget, not total active population).
    pub scheduler_agents_visited: u32,
    /// Full scheduler index rebuilds performed this tick.
    pub scheduler_index_rebuilds: u32,
    /// Active agents tracked by the persistent scheduler index.
    pub scheduler_active_agents: u32,
}

/// Transient scheduler runtime state (cursors/metrics are persisted separately).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BotSchedulerRuntime {
    /// Last processed tick stats.
    pub last_tick: Option<u64>,
    /// Last tick stats.
    pub stats: BotSchedulerTickStats,
}

/// Compact persisted scheduler state stored in `BotsState`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BotSchedulerState {
    /// Persistent fair per-archetype turn cursors.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cursors: BTreeMap<String, u64>,
    /// Persistent last selected tick per agent for window enforcement.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub last_turns: BTreeMap<String, u64>,
    /// Persistent weighted round-robin cursor over the deterministic flat
    /// active-agent order (interleaved across archetypes proportionally).
    #[serde(default, skip_serializing_if = "is_zero_cursor")]
    pub agent_cursor: u64,
    /// Whether the persistent incremental active-agent index is initialized.
    #[serde(default, skip_serializing_if = "is_false")]
    pub index_ready: bool,
    /// Persistent active agents grouped by archetype in sorted firm-id order.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub active_by_archetype: BTreeMap<String, Vec<BotSchedulerSlot>>,
    /// Active agents never served yet keyed by `(first_seen_tick, firm_id)`.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub unserved_order: BTreeSet<(u64, String)>,
    /// Served active agents keyed by `(last_turn_tick, firm_id)`.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub turn_order: BTreeSet<(u64, String)>,
    /// Bounded cumulative activity metrics.
    #[serde(default, skip_serializing_if = "BotActivityMetrics::is_empty")]
    pub metrics: BotActivityMetrics,
    /// Cumulative fairness/starvation counters (omitted while zero).
    #[serde(default, skip_serializing_if = "BotSchedulerCounters::is_empty")]
    pub counters: BotSchedulerCounters,
    /// Transient per-tick stats (never serialized).
    #[serde(skip, default)]
    pub runtime: BotSchedulerRuntime,
}

impl PartialEq for BotSchedulerState {
    fn eq(&self, other: &Self) -> bool {
        self.cursors == other.cursors
            && self.last_turns == other.last_turns
            && self.agent_cursor == other.agent_cursor
            && self.index_ready == other.index_ready
            && self.active_by_archetype == other.active_by_archetype
            && self.unserved_order == other.unserved_order
            && self.turn_order == other.turn_order
            && self.metrics == other.metrics
            && self.counters == other.counters
    }
}

impl Eq for BotSchedulerState {}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_cursor(value: &u64) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

pub(super) fn overdue_upper_bound(tick_index: u64, fairness_window: u64) -> Option<u64> {
    if tick_index < fairness_window.max(1) {
        None
    } else {
        Some(tick_index.saturating_sub(fairness_window).saturating_add(1))
    }
}

fn scheduler_arch_eligible(
    arch_dispatched: &BTreeMap<String, usize>,
    archetype: &str,
    queue_len: usize,
    max_arch: usize,
    max_per_agent: usize,
) -> bool {
    let dispatched = arch_dispatched.get(archetype).copied().unwrap_or(0);
    dispatched < max_arch && dispatched < queue_len.saturating_mul(max_per_agent.max(1))
}

impl BotSchedulerState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cursors.is_empty()
            && self.last_turns.is_empty()
            && self.agent_cursor == 0
            && !self.index_ready
            && self.active_by_archetype.is_empty()
            && self.unserved_order.is_empty()
            && self.turn_order.is_empty()
            && self.metrics.is_empty()
            && self.counters.is_empty()
    }

    #[must_use]
    pub(super) fn active_count(&self) -> usize {
        self.active_by_archetype.values().map(Vec::len).sum()
    }

    pub(super) fn register_agent(&mut self, firm_id: &str, archetype: &str, first_seen_tick: u64) {
        let slot = BotSchedulerSlot {
            firm_id: firm_id.to_string(),
            first_seen_tick,
        };
        let queue = self
            .active_by_archetype
            .entry(archetype.to_string())
            .or_default();
        let Err(pos) = queue.binary_search_by(|slot| slot.firm_id.as_str().cmp(firm_id)) else {
            return;
        };
        let was_empty = queue.is_empty();
        let cursor = self.cursors.entry(archetype.to_string()).or_insert(0);
        if !was_empty && pos <= usize::try_from(*cursor).unwrap_or(usize::MAX) {
            *cursor = cursor.saturating_add(1);
        } else if was_empty {
            *cursor = 0;
        }
        queue.insert(pos, slot);
        let len = queue.len();
        let cursor = self.cursors.entry(archetype.to_string()).or_insert(0);
        *cursor = (*cursor).min(u64::try_from(len.saturating_sub(1)).unwrap_or(0));
        if let Some(last) = self.last_turns.get(firm_id).copied() {
            let baseline = last.max(first_seen_tick);
            self.last_turns.insert(firm_id.to_string(), baseline);
            self.turn_order.insert((baseline, firm_id.to_string()));
            self.unserved_order
                .remove(&(first_seen_tick, firm_id.to_string()));
        } else {
            self.unserved_order
                .insert((first_seen_tick, firm_id.to_string()));
        }
    }

    pub(super) fn remove_agent(
        &mut self,
        firm_id: &str,
        archetype: &str,
    ) -> Option<BotSchedulerSlot> {
        let queue = self.active_by_archetype.get_mut(archetype)?;
        let pos = queue
            .binary_search_by(|slot| slot.firm_id.as_str().cmp(firm_id))
            .ok()?;
        let slot = queue.remove(pos);
        let len = queue.len();
        if len == 0 {
            self.active_by_archetype.remove(archetype);
            self.cursors.remove(archetype);
        } else if let Some(cursor) = self.cursors.get_mut(archetype) {
            let mut index = usize::try_from(*cursor).unwrap_or(0);
            if pos < index {
                index = index.saturating_sub(1);
            }
            if index >= len {
                index = 0;
            }
            *cursor = u64::try_from(index).unwrap_or(0);
        }
        self.unserved_order
            .remove(&(slot.first_seen_tick, firm_id.to_string()));
        if let Some(last) = self.last_turns.get(firm_id).copied() {
            self.turn_order.remove(&(last, firm_id.to_string()));
        }
        Some(slot)
    }

    pub(super) fn mark_turn(&mut self, firm_id: &str, tick_index: u64, first_seen: Option<u64>) {
        if let Some(first_seen) = first_seen {
            self.unserved_order
                .remove(&(first_seen, firm_id.to_string()));
        }
        if let Some(previous) = self.last_turns.insert(firm_id.to_string(), tick_index) {
            self.turn_order.remove(&(previous, firm_id.to_string()));
        }
        self.turn_order.insert((tick_index, firm_id.to_string()));
    }

    pub(super) fn flat_len_filtered(
        &self,
        arch_dispatched: &BTreeMap<String, usize>,
        max_arch: usize,
        max_per_agent: usize,
    ) -> usize {
        self.active_by_archetype
            .iter()
            .filter(|(archetype, queue)| {
                !queue.is_empty()
                    && scheduler_arch_eligible(
                        arch_dispatched,
                        archetype,
                        queue.len(),
                        max_arch,
                        max_per_agent,
                    )
            })
            .map(|(_, queue)| queue.len())
            .sum()
    }

    /// Maps a deterministic flat cursor ordinal to the old level-major
    /// archetype-interleaved slot order without materializing that list.
    /// Archetypes that are capped or fully selected are excluded before
    /// ordinal math so cap-saturated ticks do not walk blocked slots.
    pub(super) fn flat_slot_at_filtered(
        &self,
        ordinal: usize,
        arch_dispatched: &BTreeMap<String, usize>,
        max_arch: usize,
        max_per_agent: usize,
    ) -> Option<(&str, &BotSchedulerSlot)> {
        let eligible = |archetype: &str, queue: &Vec<BotSchedulerSlot>| {
            !queue.is_empty()
                && scheduler_arch_eligible(
                    arch_dispatched,
                    archetype,
                    queue.len(),
                    max_arch,
                    max_per_agent,
                )
        };
        let mut max_len = 0usize;
        let mut any = false;
        for (archetype, queue) in &self.active_by_archetype {
            if eligible(archetype, queue) {
                any = true;
                max_len = max_len.max(queue.len());
            }
        }
        if !any {
            return None;
        }
        let before = |level: usize| -> usize {
            self.active_by_archetype
                .iter()
                .filter(|(archetype, queue)| eligible(archetype, queue))
                .map(|(_, queue)| queue.len().min(level))
                .sum()
        };
        let total = before(max_len);
        if ordinal >= total {
            return None;
        }
        let mut low = 0usize;
        let mut high = max_len;
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            if before(mid) <= ordinal {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        let level = low;
        let mut offset = ordinal.saturating_sub(before(level));
        for (archetype, queue) in &self.active_by_archetype {
            if eligible(archetype, queue) && queue.len() > level {
                if offset == 0 {
                    return Some((archetype.as_str(), &queue[level]));
                }
                offset = offset.saturating_sub(1);
            }
        }
        None
    }

    pub(super) fn overdue_count(&self, tick_index: u64, fairness_window: u64) -> usize {
        let Some(upper) = overdue_upper_bound(tick_index, fairness_window) else {
            return 0;
        };
        self.turn_order.range(..(upper, String::new())).count()
    }

    pub(super) fn fairness_snapshot(&self, tick_index: u64, fairness_window: u64) -> (u32, u64) {
        let cutoff = tick_index.saturating_sub(fairness_window);
        let unserved = self.unserved_order.range(..(cutoff, String::new())).count();
        let served = self.turn_order.range(..(cutoff, String::new())).count();
        let violations = u32::try_from(unserved.saturating_add(served)).unwrap_or(u32::MAX);
        let oldest = self
            .unserved_order
            .first()
            .map(|key| key.0)
            .into_iter()
            .chain(self.turn_order.first().map(|key| key.0))
            .min();
        let max_gap = oldest.map_or(0, |start| tick_index.saturating_sub(start));
        (violations, max_gap)
    }
}
