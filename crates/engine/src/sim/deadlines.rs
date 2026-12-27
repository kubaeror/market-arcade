//! Deterministic deadline pipeline (Task T48).
//!
//! Every crossed tick boundary executes the full fixed hook order through
//! [`DeadlineStage`], independent of the bounded agent action budget. Each
//! stage receives the exact `tick_end_ms` timestamp and is wrapped by
//! [`World::run_deadline_stage`], which records bounded cumulative counters and
//! per-tick stats (stage runs, duplicate/late stage skips and skipped-tick
//! gaps) for T50/T58 observability without wall-clock or randomness.
//!
//! Timed deadlines owned by existing hooks fire on the first tick whose
//! `tick_end_ms >= deadline`: exchange offers, wanted ads, Quiet deals and lots
//! in [`DeadlineStage::Venues`]; promo availability/cooling in
//! [`DeadlineStage::Vault`]; credit interest/loans/margin grace in
//! [`DeadlineStage::Credit`]; booms/macro events in
//! [`DeadlineStage::WorldEvents`]; prediction close/resolve in
//! [`DeadlineStage::Predictions`]; Armory rotation in
//! [`DeadlineStage::Progression`]. Game actions settle atomically when
//! submitted (no pending timed game deadline state), so the bounded Games hook
//! remains inside the per-tick bot stage and cannot starve deadline stages.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::world::World;

/// One canonical tick-pipeline stage in deterministic execution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeadlineStage {
    Calendar,
    Venues,
    Bots,
    Vault,
    Credit,
    Market,
    WorldEvents,
    Predictions,
    Regime,
    Watchlist,
    Maintenance,
    Office,
    Progression,
}

impl DeadlineStage {
    /// All stages in canonical tick-pipeline order.
    pub const ALL: [Self; 13] = [
        Self::Calendar,
        Self::Venues,
        Self::Bots,
        Self::Vault,
        Self::Credit,
        Self::Market,
        Self::WorldEvents,
        Self::Predictions,
        Self::Regime,
        Self::Watchlist,
        Self::Maintenance,
        Self::Office,
        Self::Progression,
    ];

    /// Stable `snake_case` key used by counters and stats.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Venues => "venues",
            Self::Bots => "bots",
            Self::Vault => "vault",
            Self::Credit => "credit",
            Self::Market => "market",
            Self::WorldEvents => "world_events",
            Self::Predictions => "predictions",
            Self::Regime => "regime",
            Self::Watchlist => "watchlist",
            Self::Maintenance => "maintenance",
            Self::Office => "office",
            Self::Progression => "progression",
        }
    }
}

/// Transient per-tick deadline pipeline stats (never serialized).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeadlineTickStats {
    /// Processed tick index.
    pub tick_index: u64,
    /// Stages executed this tick in canonical order.
    pub stages: Vec<String>,
    /// Stage invocations skipped for a duplicate/out-of-order tick.
    pub late_skips: u32,
    /// Skipped tick boundaries detected for any stage in this tick.
    pub missed_stage_ticks: u64,
    /// Soft live tick deadline budget copied from config (ms).
    pub tick_deadline_ms: u64,
}

/// Transient deadline runtime state (persisted counters live alongside).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeadlineRuntime {
    /// Last tick represented by `stats`.
    pub last_tick: Option<u64>,
    /// Last tick pipeline stats.
    pub stats: DeadlineTickStats,
}

/// Compact persisted deadline pipeline counters (omitted while default).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeadlineState {
    /// Last fully processed tick index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tick_index: Option<u64>,
    /// Last processed tick per stage key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stage_last_tick: BTreeMap<String, u64>,
    /// Total tick boundaries processed through the pipeline.
    #[serde(default)]
    pub ticks: u64,
    /// Cumulative stage executions.
    #[serde(default)]
    pub stage_runs: u64,
    /// Duplicate/out-of-order stage invocations skipped idempotently.
    #[serde(default)]
    pub late_skips: u64,
    /// Skipped tick gaps observed before a stage ran.
    #[serde(default)]
    pub missed_stage_ticks: u64,
    /// Transient per-tick stats (never serialized).
    #[serde(skip, default)]
    pub runtime: DeadlineRuntime,
}

impl PartialEq for DeadlineState {
    fn eq(&self, other: &Self) -> bool {
        self.last_tick_index == other.last_tick_index
            && self.stage_last_tick == other.stage_last_tick
            && self.ticks == other.ticks
            && self.stage_runs == other.stage_runs
            && self.late_skips == other.late_skips
            && self.missed_stage_ticks == other.missed_stage_ticks
    }
}

impl Eq for DeadlineState {}

impl DeadlineState {
    /// Whether no deadline pipeline state/counters exist yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.last_tick_index.is_none()
            && self.stage_last_tick.is_empty()
            && self.ticks == 0
            && self.stage_runs == 0
            && self.late_skips == 0
            && self.missed_stage_ticks == 0
    }

    fn record_stage(&mut self, stage: DeadlineStage, tick_index: u64, deadline_ms: u64) -> bool {
        let key = stage.as_str();
        if let Some(previous) = self.stage_last_tick.get(key).copied() {
            if tick_index <= previous || self.last_tick_index.is_some_and(|last| tick_index < last)
            {
                self.late_skips = self.late_skips.saturating_add(1);
                if self.runtime.last_tick == Some(tick_index) {
                    self.runtime.stats.late_skips = self.runtime.stats.late_skips.saturating_add(1);
                }
                return false;
            }
            if tick_index > previous.saturating_add(1) {
                let gap = tick_index.saturating_sub(previous).saturating_sub(1);
                self.missed_stage_ticks = self.missed_stage_ticks.saturating_add(gap);
                self.runtime.stats.missed_stage_ticks =
                    self.runtime.stats.missed_stage_ticks.saturating_add(gap);
            }
        } else if self.last_tick_index.is_some_and(|last| tick_index < last) {
            self.late_skips = self.late_skips.saturating_add(1);
            if self.runtime.last_tick == Some(tick_index) {
                self.runtime.stats.late_skips = self.runtime.stats.late_skips.saturating_add(1);
            }
            return false;
        }
        if self.runtime.last_tick != Some(tick_index) {
            self.runtime.last_tick = Some(tick_index);
            self.runtime.stats = DeadlineTickStats {
                tick_index,
                tick_deadline_ms: deadline_ms,
                ..DeadlineTickStats::default()
            };
        }
        if self.last_tick_index != Some(tick_index) {
            self.last_tick_index = Some(tick_index);
            self.ticks = self.ticks.saturating_add(1);
            self.runtime.stats.stages.clear();
        }
        self.stage_last_tick.insert(key.to_string(), tick_index);
        self.stage_runs = self.stage_runs.saturating_add(1);
        self.runtime.stats.stages.push(key.to_string());
        true
    }
}

impl World {
    /// Runs one deterministic pipeline stage for `tick_index`, recording
    /// bounded stage counters and exact stage order. Duplicate or
    /// out-of-order stage invocations are counted as late skips and their
    /// hook is not executed (all hooks are idempotent per tick boundary).
    pub(crate) fn run_deadline_stage<F>(&mut self, stage: DeadlineStage, tick_index: u64, hook: F)
    where
        F: FnOnce(&mut World),
    {
        let deadline_ms = self.rules.simulation.scheduler.tick_deadline_ms;
        if self.deadlines.record_stage(stage, tick_index, deadline_ms) {
            hook(self);
        }
    }

    /// Cumulative deterministic deadline pipeline counters.
    #[must_use]
    pub fn deadline_metrics(&self) -> &DeadlineState {
        &self.deadlines
    }

    /// Last processed tick deadline pipeline stats (transient).
    #[must_use]
    pub fn deadline_last_tick_stats(&self) -> &DeadlineTickStats {
        &self.deadlines.runtime.stats
    }
}
