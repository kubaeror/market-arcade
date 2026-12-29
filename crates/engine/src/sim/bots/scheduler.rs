//! Bounded, deterministic multi-venue agent action scheduler (Task T30).
//!
//! Replaces the legacy single global venue slot and per-tick full 1k-agent
//! orchestration loop with a bounded fair scheduler:
//! - active agents are bucketed by archetype in deterministic id order;
//! - a persistent per-archetype turn cursor advances by the bounded selection
//!   each tick, guaranteeing fairness within `fairness_window_ticks` while
//!   never looping more than `agent_actions_per_tick` agents per tick;
//! - every archetype executes its legacy primary strategy on its deterministic
//!   cadence (preserving existing behavior/tests) and additional real venue
//!   actions (Exchange/OTC/Quiet/Wanted/Lots/Predictions/Circle/Vault/Armory
//!   and the profile-gated Games hook) on cooldown-scoped turns;
//! - bounded opportunity queues are rebuilt once per tick from the T34 book
//!   index, owner index, venue maps and deterministic samples instead of
//!   scanning full order books/catalogs/inventories per action.
//!
//! Scheduler state is compact and deterministic: per-archetype cursors and
//! cumulative bounded metrics are persisted with serde defaults (omitted while
//! empty so legacy snapshots remain byte-identical); per-tick runtime stats and
//! last-turn timestamps are transient. The `SimulationSchedulerConfig` caps are
//! honored directly and exported so T48 can add deadline/catch-up handling on
//! top without changing the scheduler contract.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use serde::{Deserialize, Serialize};

use super::{BotFirm, SchedulerStep, archetype_cadence, fnv1a_local};
use crate::market::OrderSide;
use crate::sim::{SpeedSemantics, TickStagePhase};
use crate::valuation::mul_div_sat;
use crate::wanted::{WantedAd, WantedStatus};
use crate::world::World;
use domain::rng::splitmix64;

/// Maximum bounded opportunity entries retained per queue.
const OPPORTUNITY_LIMIT: usize = 64;
/// Maximum bounded book-index SKUs inspected while building gap queues.
const BOOK_GAP_SKU_LIMIT: usize = 48;
/// Maximum map entries inspected per opportunity source each tick.
const OPPORTUNITY_MAP_SCAN_LIMIT: usize = 256;
/// Maximum Quiet counterparties inspected per tick.
const QUIET_COUNTERPARTY_LIMIT: usize = 8;
/// Maximum SKU groups inspected per Quiet counterparty per tick.
const QUIET_SKU_SCAN_LIMIT: usize = 4;
/// Maximum inventory ids inspected per Quiet SKU group per tick.
const QUIET_ITEM_SCAN_LIMIT: usize = 4;
/// Maximum Quiet counterparty-item candidates retained per tick.
const QUIET_OPPORTUNITY_LIMIT: usize = 32;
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

    fn record(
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

fn overdue_upper_bound(tick_index: u64, fairness_window: u64) -> Option<u64> {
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
    fn active_count(&self) -> usize {
        self.active_by_archetype.values().map(Vec::len).sum()
    }

    fn register_agent(&mut self, firm_id: &str, archetype: &str, first_seen_tick: u64) {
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

    fn remove_agent(&mut self, firm_id: &str, archetype: &str) -> Option<BotSchedulerSlot> {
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

    fn mark_turn(&mut self, firm_id: &str, tick_index: u64, first_seen: Option<u64>) {
        if let Some(first_seen) = first_seen {
            self.unserved_order
                .remove(&(first_seen, firm_id.to_string()));
        }
        if let Some(previous) = self.last_turns.insert(firm_id.to_string(), tick_index) {
            self.turn_order.remove(&(previous, firm_id.to_string()));
        }
        self.turn_order.insert((tick_index, firm_id.to_string()));
    }

    fn flat_len_filtered(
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
    fn flat_slot_at_filtered(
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

    fn overdue_count(&self, tick_index: u64, fairness_window: u64) -> usize {
        let Some(upper) = overdue_upper_bound(tick_index, fairness_window) else {
            return 0;
        };
        self.turn_order.range(..(upper, String::new())).count()
    }

    fn fairness_snapshot(&self, tick_index: u64, fairness_window: u64) -> (u32, u64) {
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

/// Bounded Quiet counterparty item candidate built once per tick from the
/// owner/SKU inventory index instead of scanning global inventories per action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BotQuietOpportunity {
    pub(crate) counterparty_id: String,
    pub(crate) receive_instance: Option<String>,
    pub(crate) receive_stack: Option<(String, u64)>,
    pub(crate) fvm_cents: i64,
}

/// Bounded per-tick opportunity queues built once and shared by all actions.
#[derive(Debug, Clone, Default)]
pub(crate) struct BotOpportunityQueues {
    pub(crate) hot_skus: Vec<String>,
    pub(crate) gap_skus: Vec<String>,
    pub(crate) exchange_offer_ids: Vec<String>,
    pub(crate) quiet_indication_ids: Vec<String>,
    pub(crate) quiet_counterparty_items: Vec<BotQuietOpportunity>,
    pub(crate) quiet_open_deal_ids: Vec<String>,
    pub(crate) wanted_open_ads: Vec<WantedAd>,
    pub(crate) live_lot_ids: Vec<String>,
    pub(crate) prediction_market_ids: Vec<String>,
    pub(crate) peer_actors: Vec<String>,
}

/// Bounded opportunity-scan visit counters for tick stats/tests.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BotOpportunityScanStats {
    pub(crate) book_skus_visited: u32,
    pub(crate) entries_scanned: u32,
    pub(crate) quiet_inventory_items_visited: u32,
}

impl World {
    /// Cumulative scheduler activity metrics (bounded per venue/archetype).
    #[must_use]
    pub fn bot_scheduler_metrics(&self) -> &BotActivityMetrics {
        &self.bots.scheduler.metrics
    }

    /// Last processed tick scheduler stats (transient test/future T50 hook).
    #[must_use]
    pub fn bot_scheduler_last_tick_stats(&self) -> &BotSchedulerTickStats {
        &self.bots.scheduler.runtime.stats
    }

    /// Last tick index when `firm_id` received a fair scheduler turn.
    #[must_use]
    pub fn bot_scheduler_last_turn_tick(&self, firm_id: &str) -> Option<u64> {
        self.bots.scheduler.last_turns.get(firm_id).copied()
    }

    /// Persistent per-archetype fair turn cursors (T48 extension hook).
    #[must_use]
    pub fn bot_scheduler_cursors(&self) -> &BTreeMap<String, u64> {
        &self.bots.scheduler.cursors
    }

    /// Cumulative fairness/starvation scheduler counters (T50/T58 hook).
    #[must_use]
    pub fn bot_scheduler_counters(&self) -> BotSchedulerCounters {
        self.bots.scheduler.counters
    }

    /// Active agents tracked by the persistent incremental scheduler index.
    #[must_use]
    pub fn bot_scheduler_active_count(&self) -> usize {
        self.bots.scheduler.active_count()
    }

    /// One-time full rebuild of the persistent scheduler active-agent index
    /// (world/population initialization or legacy snapshot first use). Returns
    /// the number of bot registry rows scanned.
    pub(crate) fn rebuild_scheduler_agent_index(&mut self, tick_index: u64) -> u32 {
        let mut active: BTreeMap<String, Vec<BotSchedulerSlot>> = BTreeMap::new();
        let mut unserved_order = BTreeSet::new();
        let mut turn_order = BTreeSet::new();
        let mut scanned = 0u32;
        for (firm_id, bot) in &self.bots.bots {
            scanned = scanned.saturating_add(1);
            if !bot.is_active()
                || self.firm_actor_is_inactive(&bot.actor_id)
                || self.leagues.bankrupt_firms.contains(firm_id)
            {
                continue;
            }
            let last = self.bots.scheduler.last_turns.get(firm_id).copied();
            let first_seen_tick = last.unwrap_or(tick_index);
            active
                .entry(bot.archetype.clone())
                .or_default()
                .push(BotSchedulerSlot {
                    firm_id: firm_id.clone(),
                    first_seen_tick,
                });
            if let Some(last) = last {
                turn_order.insert((last, firm_id.clone()));
            } else {
                unserved_order.insert((tick_index, firm_id.clone()));
            }
        }
        for queue in active.values_mut() {
            queue.sort_by(|a, b| a.firm_id.cmp(&b.firm_id));
        }
        let previous_cursors = std::mem::take(&mut self.bots.scheduler.cursors);
        let mut cursors = BTreeMap::new();
        for (archetype, queue) in &active {
            let len = u64::try_from(queue.len()).unwrap_or(1).max(1);
            let cursor = previous_cursors
                .get(archetype)
                .copied()
                .unwrap_or(0)
                .wrapping_rem(len);
            cursors.insert(archetype.clone(), cursor);
        }
        let scheduler = &mut self.bots.scheduler;
        scheduler.cursors = cursors;
        scheduler.active_by_archetype = active;
        scheduler.unserved_order = unserved_order;
        scheduler.turn_order = turn_order;
        scheduler.index_ready = true;
        scanned
    }

    /// Ensures the persistent scheduler index exists; legacy snapshots pay one
    /// bounded index rebuild on first use, normal ticks pay zero scans.
    pub(crate) fn ensure_scheduler_agent_index(&mut self, tick_index: u64) -> (u32, u32) {
        if self.bots.scheduler.index_ready {
            (0, 0)
        } else {
            let scanned = self.rebuild_scheduler_agent_index(tick_index);
            (1, scanned)
        }
    }

    /// Incrementally registers one active agent in the persistent index.
    pub(crate) fn scheduler_register_agent(
        &mut self,
        firm_id: &str,
        archetype: &str,
        first_seen_tick: u64,
    ) {
        if self.bots.scheduler.index_ready {
            self.bots
                .scheduler
                .register_agent(firm_id, archetype, first_seen_tick);
        }
    }

    /// Incrementally removes one agent from the persistent index/fairness sets
    /// on retire, bankruptcy, archival or rehydrated lifecycle change.
    pub(crate) fn scheduler_unregister_agent(&mut self, firm_id: &str, archetype: &str) {
        if self.bots.scheduler.index_ready {
            let _ = self.bots.scheduler.remove_agent(firm_id, archetype);
        }
    }

    /// Builds bounded opportunity queues once per tick from the persistent
    /// scheduler index and indexed venue/book views (no full agent scan).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_opportunities(
        &self,
        _tick_index: u64,
    ) -> (BotOpportunityQueues, BotOpportunityScanStats) {
        let mut queues = BotOpportunityQueues::default();
        let now = self.world_time_ms;
        queues.hot_skus = self.bot_hot_skus(24);
        let mut scan = BotOpportunityScanStats::default();
        // Spread/volume gap queue from the indexed T34 book (bounded prefix).
        let mut gaps: Vec<(i64, String)> = Vec::new();
        for sku in self.market.book_index.indexed_skus() {
            if usize::try_from(scan.book_skus_visited).unwrap_or(usize::MAX) >= BOOK_GAP_SKU_LIMIT {
                break;
            }
            scan.book_skus_visited = scan.book_skus_visited.saturating_add(1);
            if sku.is_empty() || !self.is_sku_tradable(sku) {
                continue;
            }
            let Some((bid, _)) = self.market.book_index.best_level(sku, OrderSide::Buy) else {
                continue;
            };
            let Some((ask, _)) = self.market.book_index.best_level(sku, OrderSide::Sell) else {
                continue;
            };
            if bid <= 0 || ask <= bid {
                continue;
            }
            let mid = i64::midpoint(bid, ask);
            if mid <= 0 {
                continue;
            }
            let spread_bps = mul_div_sat(ask.saturating_sub(bid), 10_000, mid);
            if spread_bps >= 350 {
                gaps.push((spread_bps, sku.clone()));
            }
        }
        gaps.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        gaps.truncate(8);
        queues.gap_skus = gaps.into_iter().map(|(_, sku)| sku).collect();

        // Bounded Quiet counterparty item candidates from the owner/SKU index.
        if let Some(index) = self.inventory.owner_index.as_ref() {
            let mut quiet_candidates: Vec<(i64, String, String, BotQuietOpportunity)> = Vec::new();
            for counterparty in self
                .quiet
                .counterparties
                .values()
                .take(QUIET_COUNTERPARTY_LIMIT)
            {
                let owner = &counterparty.actor_id;
                if let Some(by_sku) = index.stacks.get(owner) {
                    for (sku, ids) in by_sku.iter().take(QUIET_SKU_SCAN_LIMIT) {
                        if !self.is_sku_tradable(sku) {
                            continue;
                        }
                        for id in ids.iter().take(QUIET_ITEM_SCAN_LIMIT) {
                            scan.quiet_inventory_items_visited =
                                scan.quiet_inventory_items_visited.saturating_add(1);
                            let Some(stack) = self.inventory.stacks.get(id) else {
                                continue;
                            };
                            if stack.owner_id != *owner
                                || stack.qty == 0
                                || stack.is_locked_for(now, domain::enums::TradePlatform::NonMarket)
                                || stack.is_collateral()
                            {
                                continue;
                            }
                            let fvm = self.venue_unit_fvm_cents(sku, None);
                            if fvm <= 0 {
                                continue;
                            }
                            quiet_candidates.push((
                                fvm,
                                counterparty.id.clone(),
                                format!("stack:{sku}:{id}"),
                                BotQuietOpportunity {
                                    counterparty_id: counterparty.id.clone(),
                                    receive_instance: None,
                                    receive_stack: Some((sku.clone(), 1)),
                                    fvm_cents: fvm,
                                },
                            ));
                        }
                    }
                }
                if let Some(by_sku) = index.instances.get(owner) {
                    for (sku, ids) in by_sku.iter().take(QUIET_SKU_SCAN_LIMIT) {
                        if !self.is_sku_tradable(sku) {
                            continue;
                        }
                        for id in ids.iter().take(QUIET_ITEM_SCAN_LIMIT) {
                            scan.quiet_inventory_items_visited =
                                scan.quiet_inventory_items_visited.saturating_add(1);
                            let Some(instance) = self.inventory.instances.get(id) else {
                                continue;
                            };
                            if instance.owner_id != *owner
                                || instance.is_escrowed()
                                || instance.is_collateral()
                                || instance
                                    .is_locked_for(now, domain::enums::TradePlatform::NonMarket)
                            {
                                continue;
                            }
                            let fvm = self.venue_unit_fvm_cents(sku, Some(id));
                            if fvm <= 0 {
                                continue;
                            }
                            quiet_candidates.push((
                                fvm,
                                counterparty.id.clone(),
                                format!("instance:{sku}:{id}"),
                                BotQuietOpportunity {
                                    counterparty_id: counterparty.id.clone(),
                                    receive_instance: Some(id.clone()),
                                    receive_stack: None,
                                    fvm_cents: fvm,
                                },
                            ));
                        }
                    }
                }
            }
            quiet_candidates.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
            quiet_candidates.truncate(QUIET_OPPORTUNITY_LIMIT);
            queues.quiet_counterparty_items = quiet_candidates
                .into_iter()
                .map(|(_, _, _, item)| item)
                .collect();
        }

        for offer in self
            .exchange
            .offers
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.exchange_offer_ids.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if offer.status.is_open() && offer.expires_at_ms > now {
                queues.exchange_offer_ids.push(offer.id.clone());
            }
        }
        for indication in self
            .quiet
            .indications
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.quiet_indication_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if indication.qty_remaining > 0 && indication.expires_at_ms > now {
                queues.quiet_indication_ids.push(indication.id.clone());
            }
        }
        for deal in self
            .quiet
            .deals
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.quiet_open_deal_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if deal.status.is_open() && deal.expires_at_ms > now {
                queues.quiet_open_deal_ids.push(deal.id.clone());
            }
        }
        for ad in self
            .wanted
            .ads
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.wanted_open_ads.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if ad.status == WantedStatus::Open && ad.expires_at_ms > now {
                queues.wanted_open_ads.push(ad.clone());
            }
        }
        for lot in self
            .lots
            .lots
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.live_lot_ids.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if lot.status == crate::lots::LotStatus::Live && lot.end_at_ms > now {
                queues.live_lot_ids.push(lot.id.clone());
            }
        }
        for market in self
            .predictions
            .markets
            .values()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.prediction_market_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if market.status == crate::predictions::PredictionMarketStatus::Open
                && now < market.close_at_ms
            {
                queues.prediction_market_ids.push(market.id.clone());
            }
        }
        // Deterministic cross-archetype peer sample from the persistent index.
        let archetypes: Vec<&String> = self.bots.scheduler.active_by_archetype.keys().collect();
        let mut offset = 0usize;
        let mut peer_steps = 0usize;
        while queues.peer_actors.len() < OPPORTUNITY_LIMIT
            && !archetypes.is_empty()
            && peer_steps < OPPORTUNITY_MAP_SCAN_LIMIT
        {
            let mut added = false;
            for archetype in &archetypes {
                if peer_steps >= OPPORTUNITY_MAP_SCAN_LIMIT {
                    break;
                }
                peer_steps = peer_steps.saturating_add(1);
                scan.entries_scanned = scan.entries_scanned.saturating_add(1);
                let Some(queue) = self.bots.scheduler.active_by_archetype.get(*archetype) else {
                    continue;
                };
                if let Some(slot) = queue.get(offset)
                    && let Some(bot) = self.bots.bots.get(&slot.firm_id)
                {
                    queues.peer_actors.push(bot.actor_id.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
            offset = offset.saturating_add(1);
            if offset > OPPORTUNITY_LIMIT {
                break;
            }
        }
        (queues, scan)
    }

    fn primary_venue_for(archetype: &str) -> BotVenue {
        match archetype {
            "unboxer_alchemist" => BotVenue::Craft,
            "analyst" => BotVenue::Predictions,
            _ => BotVenue::Market,
        }
    }

    fn secondary_venue_plan(archetype: &str) -> &'static [BotVenue] {
        match archetype {
            "market_maker" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Otc,
                BotVenue::Quiet,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Armory,
            ],
            "flipper" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Quiet,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "sniper" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "collector_fund" | "whale" => &[
                BotVenue::Exchange,
                BotVenue::Otc,
                BotVenue::Quiet,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "casual_cohort" => &[
                BotVenue::Vault,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Armory,
            ],
            // Unboxer/alchemist primary Craft owns containers/trade-ups/stickers;
            // Circle lets eligible uncertified pulls be certified instead of
            // being dumped into market escrow. Analyst primary Predictions owns
            // prediction participation; other arms have no secondary venues.
            "unboxer_alchemist" => &[BotVenue::Circle],
            _ => &[],
        }
    }

    fn venue_cadence(venue: BotVenue) -> u64 {
        match venue {
            BotVenue::Market => 6,
            BotVenue::Vault | BotVenue::Predictions => 24,
            BotVenue::Exchange
            | BotVenue::Otc
            | BotVenue::Quiet
            | BotVenue::Wanted
            | BotVenue::Circle
            | BotVenue::Games => 48,
            BotVenue::Lots => 36,
            BotVenue::Craft => 20,
            BotVenue::Armory => 72,
        }
    }

    fn venue_due(firm_id: &str, venue: BotVenue, tick_index: u64) -> bool {
        let cadence = Self::venue_cadence(venue).max(1);
        let salt = fnv1a_local(firm_id.as_bytes()) ^ fnv1a_local(venue.as_str().as_bytes());
        tick_index.wrapping_add(salt).is_multiple_of(cadence)
    }

    fn primary_cadence_due(&self, firm_id: &str, archetype: &str, tick_index: u64) -> bool {
        let cadence = archetype_cadence(archetype).max(1);
        let offset = domain::rng::splitmix64(self.seed ^ fnv1a_local(firm_id.as_bytes())) % cadence;
        tick_index.wrapping_add(offset).is_multiple_of(cadence)
    }

    /// Deterministic high-activity bonus turn check: only when the effective
    /// calendar multiplier exceeds neutral 10 000 bps, the cadence shortens
    /// deterministically while baseline due slots are never removed.
    fn seasonal_cadence_extra_due(
        &self,
        firm_id: &str,
        venue: BotVenue,
        base_cadence: u64,
        tick_index: u64,
        activity_bps: i64,
    ) -> bool {
        if activity_bps <= 10_000 || base_cadence <= 1 {
            return false;
        }
        let clamped = activity_bps.clamp(10_001, 50_000);
        let scaled =
            (u128::from(base_cadence) * 10_000 / u128::try_from(clamped).unwrap_or(50_000)).max(1);
        let Ok(scaled) = u64::try_from(scaled) else {
            return false;
        };
        if scaled >= base_cadence {
            return false;
        }
        let salt = fnv1a_local(firm_id.as_bytes())
            ^ fnv1a_local(venue.as_str().as_bytes()).rotate_left(13);
        let offset = splitmix64(self.seed ^ salt) % scaled;
        tick_index.wrapping_add(offset).is_multiple_of(scaled)
    }

    fn execute_primary_action(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        _tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let revision_before = self.revision;
        match firm.archetype.as_str() {
            "market_maker" => self.bot_market_maker(firm, hot, now_ms),
            "flipper" => self.bot_flipper(firm, hot, now_ms),
            "sniper" => self.bot_sniper(firm, hot, now_ms),
            "collector_fund" => self.bot_collector(firm, hot, now_ms),
            "whale" => self.bot_whale(firm, hot, now_ms),
            "casual_cohort" => self.bot_casual(firm, hot, now_ms),
            "unboxer_alchemist" => self.bot_unboxer(firm, hot, now_ms),
            "analyst" => self.bot_analyst(firm, now_ms),
            _ => return BotActionOutcome::Skipped,
        }
        if self.revision == revision_before {
            BotActionOutcome::Skipped
        } else {
            BotActionOutcome::Success
        }
    }

    fn execute_secondary_action(
        &mut self,
        firm: &BotFirm,
        venue: BotVenue,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        match venue {
            BotVenue::Vault => self.bot_vault_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Exchange => self.bot_exchange_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Otc => self.bot_otc_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Quiet => self.bot_quiet_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Wanted => self.bot_wanted_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Lots => self.bot_lots_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Predictions => {
                self.bot_prediction_venue_action(firm, opp, tick_index, now_ms)
            }
            BotVenue::Circle => self.bot_circle_venue_action(firm, now_ms),
            BotVenue::Games => self.bot_games_venue_action(firm, tick_index, now_ms),
            BotVenue::Armory => {
                if self.bot_armory_activity(&firm.id, now_ms) {
                    BotActionOutcome::Success
                } else {
                    BotActionOutcome::Skipped
                }
            }
            BotVenue::Market | BotVenue::Craft => BotActionOutcome::Skipped,
        }
    }

    /// Runs one bounded fair scheduler tick over the persistent incremental
    /// active-agent index. Called from `on_sim_bots_actions` after bot
    /// initialization, index sync, and book-cache setup.
    #[allow(dead_code)]
    pub(crate) fn bot_run_scheduler_tick(
        &mut self,
        tick_index: u64,
        now_ms: i64,
        opp: &BotOpportunityQueues,
        scan: BotOpportunityScanStats,
        scheduler_index_rebuilds: u32,
        active_agents_scanned: u32,
    ) {
        self.bot_run_scheduler_tick_observed(
            tick_index,
            now_ms,
            opp,
            scan,
            scheduler_index_rebuilds,
            active_agents_scanned,
            |_, _, _, _| {},
        );
    }

    /// Observed variant of [`World::bot_run_scheduler_tick`]: emits pure
    /// `(SchedulerStep, TickStagePhase::Start/End, venue, archetype)` events
    /// around action execution, post-action bookkeeping and finalize. The
    /// observer performs no timing or I/O on its own.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub(crate) fn bot_run_scheduler_tick_observed<F>(
        &mut self,
        tick_index: u64,
        now_ms: i64,
        opp: &BotOpportunityQueues,
        scan: BotOpportunityScanStats,
        scheduler_index_rebuilds: u32,
        active_agents_scanned: u32,
        mut observer: F,
    ) where
        F: FnMut(SchedulerStep, TickStagePhase, Option<BotVenue>, &str),
    {
        if !self.bots.scheduler.index_ready {
            let scanned = self.rebuild_scheduler_agent_index(tick_index);
            // Fallback for direct callers; normal orchestration passes the
            // rebuild/scan snapshot explicitly.
            let _ = scanned;
        }
        let mut scheduler = std::mem::take(&mut self.bots.scheduler);
        let config = self.rules.simulation.scheduler.clone();
        let configured_max_total =
            usize::try_from(config.agent_actions_per_tick).unwrap_or(usize::MAX);
        let configured_max_arch =
            usize::try_from(config.max_actions_per_archetype_per_tick).unwrap_or(usize::MAX);
        let max_venue =
            usize::try_from(config.max_actions_per_venue_per_tick).unwrap_or(usize::MAX);
        let max_per_agent = usize::try_from(config.max_actions_per_agent_per_tick)
            .unwrap_or(1)
            .max(1);
        let fairness_window = config.fairness_window_ticks.max(1);
        let window_usize = usize::try_from(fairness_window)
            .unwrap_or(usize::MAX)
            .max(1);
        let active_count = scheduler.active_count();
        let speed = self.market_active_speed();
        let semantics = SpeedSemantics::from_config(&self.rules.simulation.volatility);
        let scheduler_budget_bps = semantics.scheduler_action_budget_bps(speed);
        let calendar_view = self.calendar_activity_view(now_ms);
        let calendar_activity_multiplier_bps =
            self.calendar_activity_multiplier_from_view(&calendar_view, None, None);
        let calendar_base_multiplier = calendar_view.base_activity_multiplier_bps.max(1);
        let scaled_total = usize::try_from(
            semantics.scaled_scheduler_budget(config.agent_actions_per_tick, speed),
        )
        .unwrap_or(configured_max_total);
        let min_required_total = active_count.div_ceil(window_usize).max(1);
        let base_max_total = scaled_total
            .max(min_required_total)
            .min(configured_max_total)
            .max(1);
        let seasonal_scaled_total = usize::try_from(mul_div_sat(
            i64::try_from(scaled_total).unwrap_or(i64::MAX),
            calendar_base_multiplier,
            10_000,
        ))
        .unwrap_or(scaled_total);
        let mut effective_total = base_max_total.max(seasonal_scaled_total);
        let burst_actions_cap = calendar_view.active_burst.as_ref().map_or(0, |burst| {
            let scaled_extra = mul_div_sat(
                i64::try_from(effective_total).unwrap_or(i64::MAX),
                burst.bonus_bps,
                10_000,
            );
            let cap = usize::try_from(self.rules.simulation.calendar.max_burst_actions_per_tick)
                .unwrap_or(usize::MAX);
            usize::try_from(scaled_extra.max(0)).unwrap_or(0).min(cap)
        });
        effective_total = effective_total.saturating_add(burst_actions_cap);
        let max_total = effective_total
            .max(min_required_total)
            .min(configured_max_total)
            .max(1);
        let largest_arch = scheduler
            .active_by_archetype
            .values()
            .map(Vec::len)
            .max()
            .unwrap_or(0);
        let min_required_arch = largest_arch.div_ceil(window_usize).max(1);
        let scaled_arch = usize::try_from(
            semantics.scaled_scheduler_budget(config.max_actions_per_archetype_per_tick, speed),
        )
        .unwrap_or(configured_max_arch);
        let base_max_arch = scaled_arch
            .max(min_required_arch)
            .min(configured_max_arch)
            .max(1);
        let seasonal_max_arch = usize::try_from(mul_div_sat(
            i64::try_from(scaled_arch).unwrap_or(i64::MAX),
            calendar_base_multiplier,
            10_000,
        ))
        .unwrap_or(scaled_arch);
        let max_arch = base_max_arch
            .max(seasonal_max_arch)
            .min(configured_max_arch)
            .max(1);
        let arch_count = scheduler.active_by_archetype.len();

        let mut arch_dispatched: BTreeMap<String, usize> = BTreeMap::new();
        let mut venue_dispatched: BTreeMap<BotVenue, usize> = BTreeMap::new();
        let mut selected_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut used_venues: BTreeMap<String, BTreeSet<BotVenue>> = BTreeMap::new();
        let mut extra_exhausted: BTreeSet<String> = BTreeSet::new();
        let mut rival_checked: BTreeSet<String> = BTreeSet::new();
        let mut stats = BotSchedulerTickStats {
            order_book_skus_visited: scan.book_skus_visited,
            opportunity_entries_scanned: scan.entries_scanned,
            quiet_inventory_items_visited: scan.quiet_inventory_items_visited,
            fairness_window_ticks: config.fairness_window_ticks,
            max_actions_per_agent_per_tick: config.max_actions_per_agent_per_tick,
            tick_deadline_ms: config.tick_deadline_ms,
            scheduler_budget_bps,
            calendar_activity_multiplier_bps,
            calendar_season_index: calendar_view.season_index,
            calendar_burst_active: calendar_view.active_burst.is_some(),
            calendar_burst_actions_cap: u32::try_from(burst_actions_cap).unwrap_or(u32::MAX),
            calendar_extra_due_slots: 0,
            effective_actions_per_tick: u32::try_from(max_total).unwrap_or(u32::MAX),
            fairness_min_required_agents: u32::try_from(min_required_total).unwrap_or(u32::MAX),
            inactive_agents_skipped: u32::try_from(
                self.bots.bots.len().saturating_sub(active_count),
            )
            .unwrap_or(u32::MAX),
            active_agents_scanned,
            scheduler_index_rebuilds,
            scheduler_active_agents: u32::try_from(active_count).unwrap_or(u32::MAX),
            ..BotSchedulerTickStats::default()
        };
        stats.fairness_overdue_agents =
            u32::try_from(scheduler.overdue_count(tick_index, fairness_window)).unwrap_or(u32::MAX);
        let mut starved_this_tick = 0u64;
        let mut late_skips_this_tick = 0u32;
        if arch_count > 0 && max_total > 0 {
            let warmed_up = self
                .bots
                .initialized_tick
                .is_none_or(|start| tick_index >= start.saturating_add(8));
            let max_stale_checks = max_total
                .saturating_mul(4)
                .saturating_add(arch_count.saturating_mul(2))
                .saturating_add(16)
                .max(1);
            let mut total = 0usize;
            let mut stale_checks = 0usize;
            let mut overdue_lower: Option<(u64, String)> = None;
            while total < max_total && stale_checks < max_stale_checks {
                let Some((firm_id, archetype, via_overdue, first_seen)) = self
                    .bot_pick_scheduler_agent(
                        &mut scheduler,
                        tick_index,
                        fairness_window,
                        max_per_agent,
                        max_arch,
                        &selected_counts,
                        &arch_dispatched,
                        &extra_exhausted,
                        &mut stats,
                        &mut stale_checks,
                        max_stale_checks,
                        &mut late_skips_this_tick,
                        &mut overdue_lower,
                    )
                else {
                    break;
                };
                let Some(firm) = self.bot_firm_snapshot(&firm_id) else {
                    stale_checks = stale_checks.saturating_add(1);
                    late_skips_this_tick = late_skips_this_tick.saturating_add(1);
                    scheduler.remove_agent(&firm_id, &archetype);
                    continue;
                };
                if !firm.is_active() || self.firm_actor_is_inactive(&firm.actor_id) {
                    stale_checks = stale_checks.saturating_add(1);
                    late_skips_this_tick = late_skips_this_tick.saturating_add(1);
                    scheduler.remove_agent(&firm_id, &archetype);
                    continue;
                }
                if via_overdue
                    && let Some(queue) = scheduler.active_by_archetype.get(&archetype)
                    && let Ok(pos) =
                        queue.binary_search_by(|slot| slot.firm_id.as_str().cmp(&firm_id))
                {
                    scheduler.cursors.insert(
                        archetype.clone(),
                        u64::try_from((pos + 1) % queue.len().max(1)).unwrap_or(0),
                    );
                }
                let prior_turns = selected_counts.get(&firm_id).copied().unwrap_or(0);
                self.bot_roll_week(&firm_id, now_ms);
                self.bot_maybe_repay_credit(&firm, now_ms);

                let primary_venue = Self::primary_venue_for(&firm.archetype);
                let primary_base_due =
                    self.primary_cadence_due(&firm_id, &firm.archetype, tick_index);
                let primary_activity = self.calendar_activity_multiplier_from_view(
                    &calendar_view,
                    Some(&firm.archetype),
                    Some(primary_venue.as_str()),
                );
                let primary_extra_due = !primary_base_due
                    && self.seasonal_cadence_extra_due(
                        &firm_id,
                        primary_venue,
                        archetype_cadence(&firm.archetype),
                        tick_index,
                        primary_activity,
                    );
                let primary_due = primary_base_due || primary_extra_due;
                let primary_used = used_venues
                    .get(&firm_id)
                    .is_some_and(|venues| venues.contains(&primary_venue));
                let mut chosen_venue: Option<BotVenue> = None;
                let mut chosen_extra_due = false;
                if primary_due
                    && !primary_used
                    && venue_dispatched.get(&primary_venue).copied().unwrap_or(0) < max_venue
                {
                    chosen_venue = Some(primary_venue);
                    chosen_extra_due = primary_extra_due;
                } else if warmed_up {
                    let mut candidates: Vec<BotVenue> =
                        Self::secondary_venue_plan(&firm.archetype).to_vec();
                    if self.profile(&firm.actor_id).is_some()
                        || self.bot_game_demand_agent_eligible(&firm)
                    {
                        candidates.push(BotVenue::Games);
                    }
                    if !candidates.is_empty() {
                        let start = usize::try_from(
                            tick_index.wrapping_add(fnv1a_local(firm_id.as_bytes())),
                        )
                        .unwrap_or(0)
                            % candidates.len();
                        for step in 0..candidates.len() {
                            let venue = candidates[(start + step) % candidates.len()];
                            if used_venues
                                .get(&firm_id)
                                .is_some_and(|venues| venues.contains(&venue))
                            {
                                continue;
                            }
                            if venue_dispatched.get(&venue).copied().unwrap_or(0) >= max_venue {
                                continue;
                            }
                            let base_due = Self::venue_due(&firm_id, venue, tick_index);
                            let activity = self.calendar_activity_multiplier_from_view(
                                &calendar_view,
                                Some(&firm.archetype),
                                Some(venue.as_str()),
                            );
                            let extra_due = !base_due
                                && self.seasonal_cadence_extra_due(
                                    &firm_id,
                                    venue,
                                    Self::venue_cadence(venue),
                                    tick_index,
                                    activity,
                                );
                            if base_due || extra_due {
                                chosen_venue = Some(venue);
                                chosen_extra_due = extra_due;
                                break;
                            }
                        }
                    }
                }
                if prior_turns >= 1 && chosen_venue.is_none() {
                    // Extra per-agent slots are only consumed when another
                    // due venue is actually available; otherwise mark the
                    // agent exhausted for the remainder of this tick.
                    extra_exhausted.insert(firm_id.clone());
                    stale_checks = stale_checks.saturating_add(1);
                    continue;
                }

                let outcome = if let Some(venue) = chosen_venue {
                    *venue_dispatched.entry(venue).or_insert(0) += 1;
                    used_venues
                        .entry(firm_id.clone())
                        .or_default()
                        .insert(venue);
                    if chosen_extra_due {
                        stats.calendar_extra_due_slots =
                            stats.calendar_extra_due_slots.saturating_add(1);
                    }
                    stats
                        .venue_actions
                        .entry(venue.as_str().to_string())
                        .and_modify(|count| *count = count.saturating_add(1))
                        .or_insert(1);
                    observer(
                        SchedulerStep::ExecuteAction,
                        TickStagePhase::Start,
                        Some(venue),
                        &firm.archetype,
                    );
                    let outcome = if venue == primary_venue && primary_due {
                        self.execute_primary_action(&firm, &opp.hot_skus, tick_index, now_ms)
                    } else {
                        self.execute_secondary_action(&firm, venue, opp, tick_index, now_ms)
                    };
                    observer(
                        SchedulerStep::ExecuteAction,
                        TickStagePhase::End,
                        Some(venue),
                        &firm.archetype,
                    );
                    scheduler
                        .metrics
                        .record(venue, &firm.archetype, outcome, &firm.actor_id);
                    outcome
                } else if primary_due {
                    starved_this_tick = starved_this_tick.saturating_add(1);
                    BotActionOutcome::Starved
                } else {
                    BotActionOutcome::Skipped
                };
                if chosen_venue.is_none() {
                    scheduler.metrics.record(
                        primary_venue,
                        &firm.archetype,
                        outcome,
                        &firm.actor_id,
                    );
                }
                observer(
                    SchedulerStep::PostAction,
                    TickStagePhase::Start,
                    chosen_venue,
                    &firm.archetype,
                );
                if outcome == BotActionOutcome::Success {
                    self.bot_note_action(&firm_id, now_ms);
                    let regime_changed = {
                        let regime = self.sim_regime_label_ref();
                        self.bots
                            .bots
                            .get(&firm_id)
                            .is_some_and(|bot| bot.memory.last_regime != regime)
                    };
                    if regime_changed {
                        let regime = self.sim_regime_label_ref().to_string();
                        if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
                            bot.memory.last_regime = regime;
                        }
                    }
                }
                if rival_checked.insert(firm_id.clone()) {
                    self.bot_compete_rivals(&firm_id, now_ms);
                }
                if via_overdue {
                    stats.fairness_overdue_served = stats.fairness_overdue_served.saturating_add(1);
                }
                *arch_dispatched.entry(firm.archetype.clone()).or_insert(0) += 1;
                *selected_counts.entry(firm_id.clone()).or_insert(0) += 1;
                scheduler.mark_turn(
                    &firm_id,
                    tick_index,
                    if via_overdue { None } else { Some(first_seen) },
                );
                *stats.agent_actions.entry(firm_id.clone()).or_insert(0) += 1;
                *stats
                    .archetype_actions
                    .entry(firm.archetype.clone())
                    .or_insert(0) += 1;
                stats.total_actions = stats.total_actions.saturating_add(1);
                total = total.saturating_add(1);
                observer(
                    SchedulerStep::PostAction,
                    TickStagePhase::End,
                    chosen_venue,
                    &firm.archetype,
                );
            }
        }
        observer(SchedulerStep::Finalize, TickStagePhase::Start, None, "");
        let (violations, max_gap) = scheduler.fairness_snapshot(tick_index, fairness_window);
        stats.fairness_window_violations = violations;
        stats.fairness_max_gap_ticks = max_gap;
        stats.starvation_late_skips = late_skips_this_tick;
        stats.inactive_agents_skipped = u32::try_from(
            self.bots
                .bots
                .len()
                .saturating_sub(scheduler.active_count()),
        )
        .unwrap_or(u32::MAX);
        scheduler.counters.total_actions = scheduler
            .counters
            .total_actions
            .saturating_add(u64::from(stats.total_actions));
        scheduler.counters.starved = scheduler.counters.starved.saturating_add(starved_this_tick);
        scheduler.counters.late_skips = scheduler
            .counters
            .late_skips
            .saturating_add(u64::from(late_skips_this_tick));
        scheduler.counters.fairness_violations = scheduler
            .counters
            .fairness_violations
            .saturating_add(u64::from(violations));
        scheduler.counters.fairness_ticks = scheduler.counters.fairness_ticks.saturating_add(1);
        scheduler.counters.max_fairness_gap_ticks =
            scheduler.counters.max_fairness_gap_ticks.max(max_gap);
        scheduler.counters.agent_index_rebuilds = scheduler
            .counters
            .agent_index_rebuilds
            .saturating_add(u64::from(scheduler_index_rebuilds));
        scheduler.counters.agent_slots_visited = scheduler
            .counters
            .agent_slots_visited
            .saturating_add(u64::from(stats.scheduler_agents_visited));
        scheduler.runtime.last_tick = Some(tick_index);
        scheduler.runtime.stats = stats;
        self.bots.scheduler = scheduler;
        observer(SchedulerStep::Finalize, TickStagePhase::End, None, "");
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn bot_pick_scheduler_agent(
        &self,
        scheduler: &mut BotSchedulerState,
        tick_index: u64,
        fairness_window: u64,
        max_per_agent: usize,
        max_arch: usize,
        selected_counts: &BTreeMap<String, usize>,
        arch_dispatched: &BTreeMap<String, usize>,
        extra_exhausted: &BTreeSet<String>,
        stats: &mut BotSchedulerTickStats,
        stale_checks: &mut usize,
        stale_limit: usize,
        late_skips: &mut u32,
        overdue_lower: &mut Option<(u64, String)>,
    ) -> Option<(String, String, bool, u64)> {
        let max_pick_visits = scheduler
            .active_by_archetype
            .len()
            .max(1)
            .saturating_mul(8)
            .max(64);
        let mut visited_this_pick = 0usize;
        if let Some(overdue_upper) = overdue_upper_bound(tick_index, fairness_window) {
            loop {
                if *stale_checks >= stale_limit || visited_this_pick >= max_pick_visits {
                    return None;
                }
                let next = match overdue_lower.clone() {
                    Some(key) => scheduler
                        .turn_order
                        .range((
                            Bound::Excluded(key),
                            Bound::Excluded((overdue_upper, String::new())),
                        ))
                        .next()
                        .cloned(),
                    None => scheduler
                        .turn_order
                        .range(..(overdue_upper, String::new()))
                        .next()
                        .cloned(),
                };
                let Some(key) = next else {
                    break;
                };
                *overdue_lower = Some(key.clone());
                visited_this_pick = visited_this_pick.saturating_add(1);
                let firm_id = key.1.clone();
                stats.scheduler_agents_visited = stats.scheduler_agents_visited.saturating_add(1);
                let Some(bot) = self.bots.bots.get(&firm_id) else {
                    scheduler.turn_order.remove(&key);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    continue;
                };
                let archetype = bot.archetype.clone();
                let active = bot.is_active()
                    && !self.firm_actor_is_inactive(&bot.actor_id)
                    && !self.leagues.bankrupt_firms.contains(&firm_id);
                if !active {
                    scheduler.remove_agent(&firm_id, &archetype);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    continue;
                }
                let count = selected_counts.get(&firm_id).copied().unwrap_or(0);
                let arch_done = arch_dispatched.get(&archetype).copied().unwrap_or(0) >= max_arch;
                if count < max_per_agent && !arch_done && !extra_exhausted.contains(&firm_id) {
                    return Some((firm_id, archetype, true, key.0));
                }
                *stale_checks = stale_checks.saturating_add(1);
            }
        }
        loop {
            if *stale_checks >= stale_limit || visited_this_pick >= max_pick_visits {
                return None;
            }
            let flat_len = scheduler.flat_len_filtered(arch_dispatched, max_arch, max_per_agent);
            if flat_len == 0 {
                return None;
            }
            let start = usize::try_from(
                scheduler
                    .agent_cursor
                    .wrapping_rem(u64::try_from(flat_len).unwrap_or(1)),
            )
            .unwrap_or(0);
            let mut restart = false;
            for step in 0..flat_len {
                if *stale_checks >= stale_limit || visited_this_pick >= max_pick_visits {
                    return None;
                }
                let ordinal = (start + step) % flat_len;
                let Some((archetype, slot)) = scheduler
                    .flat_slot_at_filtered(ordinal, arch_dispatched, max_arch, max_per_agent)
                    .map(|(arch, slot)| (arch.to_string(), slot.clone()))
                else {
                    break;
                };
                let firm_id = slot.firm_id;
                let first_seen = slot.first_seen_tick;
                visited_this_pick = visited_this_pick.saturating_add(1);
                stats.scheduler_agents_visited = stats.scheduler_agents_visited.saturating_add(1);
                let Some(bot) = self.bots.bots.get(&firm_id) else {
                    scheduler.remove_agent(&firm_id, &archetype);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    restart = true;
                    break;
                };
                let active = bot.is_active()
                    && !self.firm_actor_is_inactive(&bot.actor_id)
                    && !self.leagues.bankrupt_firms.contains(&firm_id);
                if !active {
                    scheduler.remove_agent(&firm_id, &archetype);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    restart = true;
                    break;
                }
                let count = selected_counts.get(&firm_id).copied().unwrap_or(0);
                let arch_done = arch_dispatched.get(&archetype).copied().unwrap_or(0) >= max_arch;
                if count < max_per_agent && !arch_done && !extra_exhausted.contains(&firm_id) {
                    scheduler.agent_cursor = u64::try_from((ordinal + 1) % flat_len).unwrap_or(0);
                    if let Some(queue) = scheduler.active_by_archetype.get(&archetype)
                        && let Ok(pos) =
                            queue.binary_search_by(|slot| slot.firm_id.as_str().cmp(&firm_id))
                    {
                        scheduler.cursors.insert(
                            archetype.clone(),
                            u64::try_from((pos + 1) % queue.len().max(1)).unwrap_or(0),
                        );
                    }
                    return Some((firm_id, archetype, false, first_seen));
                }
                *stale_checks = stale_checks.saturating_add(1);
            }
            if restart {
                continue;
            }
            return None;
        }
    }
}

impl World {
    /// Realized Vault retail/buyback action (bounded indexed selection).
    pub(crate) fn bot_vault_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        _tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let mut attempted = false;
        let mut candidates: Vec<String> = firm
            .focus_skus
            .iter()
            .chain(opp.hot_skus.iter())
            .chain(opp.gap_skus.iter())
            .filter(|sku| {
                self.catalog.sku(sku).is_some_and(|meta| {
                    meta.stackable && !matches!(meta.category.as_str(), "cases_capsules" | "keys")
                }) && self.is_sku_tradable(sku)
            })
            .cloned()
            .collect();
        candidates.sort();
        candidates.dedup();
        for sku in candidates.into_iter().take(4) {
            attempted = true;
            if self.bot_buy_vault_sku(&firm.id, &sku, 1, now_ms) {
                return BotActionOutcome::Success;
            }
        }
        let allow_sell = matches!(
            firm.archetype.as_str(),
            "market_maker" | "flipper" | "sniper" | "casual_cohort"
        );
        if allow_sell && let Some((sku, qty)) = self.bot_unlocked_stack(&firm.actor_id, None) {
            let sell_qty = qty.clamp(1, 2);
            attempted = true;
            if self.bot_sell_vault_sku(&firm.id, &sku, sell_qty, now_ms) {
                return BotActionOutcome::Success;
            }
        }
        if attempted {
            BotActionOutcome::Failed
        } else {
            BotActionOutcome::Skipped
        }
    }

    /// Shared Games Arcade hook (cases/battle/upgrader) routed through the
    /// T54 demand planner. Generated agents are gated by `game_demand` config;
    /// disabled mode preserves the legacy profile-only 3-phase behavior.
    pub(crate) fn bot_games_venue_action(
        &mut self,
        firm: &BotFirm,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        self.bot_game_demand_games_action(firm, tick_index, now_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::{BotSchedulerState, overdue_upper_bound};

    #[test]
    fn overdue_window_math_ignores_ticks_before_window() {
        assert_eq!(overdue_upper_bound(3, 20), None);
        assert_eq!(overdue_upper_bound(19, 20), None);
        assert_eq!(overdue_upper_bound(20, 20), Some(1));
        let mut state = BotSchedulerState::default();
        state.turn_order.insert((0, "firm_a".to_string()));
        state.last_turns.insert("firm_a".to_string(), 0);
        assert_eq!(state.overdue_count(3, 20), 0);
        assert_eq!(state.overdue_count(19, 20), 0);
        assert_eq!(state.overdue_count(20, 20), 1);
    }

    #[test]
    fn register_agent_reactivation_uses_max_last_turn_and_first_seen() {
        let mut state = BotSchedulerState::default();
        state.last_turns.insert("firm_a".to_string(), 1);
        state.register_agent("firm_a", "flipper", 10);
        assert_eq!(state.last_turns.get("firm_a"), Some(&10));
        assert!(state.turn_order.contains(&(10, "firm_a".to_string())));
        assert!(!state.turn_order.contains(&(1, "firm_a".to_string())));
        let (violations, gap) = state.fairness_snapshot(12, 5);
        assert_eq!(violations, 0);
        assert_eq!(gap, 2);

        state.remove_agent("firm_a", "flipper");
        state.last_turns.insert("firm_a".to_string(), 50);
        state.register_agent("firm_a", "flipper", 10);
        assert_eq!(state.last_turns.get("firm_a"), Some(&50));
        assert!(state.turn_order.contains(&(50, "firm_a".to_string())));
        let (violations, gap) = state.fairness_snapshot(51, 5);
        assert_eq!(violations, 0);
        assert_eq!(gap, 1);
    }
}
