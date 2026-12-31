//! Bounded persisted per-agent model state (beliefs, signal queue, learning).
//!
//! State is sparse and compact: `AgentModelState::default()` serializes as an
//! empty object and is omitted from `BotFirm` snapshots while empty. Hard
//! caps are enforced on every mutation and during snapshot hydration so legacy
//! or hand-edited snapshots can never store unbounded model memory.

use domain::content::config::SimulationAgentModelsConfig;
use serde::{Deserialize, Serialize};

use super::profile::{AgentBehaviorProfile, MAX_INVENTORY_SKEW_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS};

/// Hard cap on persisted signal-memory entries per agent (even if config is
/// larger). Keeps worst-case persisted model memory bounded.
pub const MAX_PERSISTED_SIGNAL_ENTRIES: usize = 6;
/// Hard per-agent serialized model-state byte budget (excluding static
/// profile, which is derived and never persisted).
pub const MAX_AGENT_MODEL_STATE_BYTES: usize = 1_024;
/// Hard cap on a single stored signal delta in bps.
pub const MAX_STORED_SIGNAL_DELTA_BPS: i64 = 2_000;
/// Hard cap on stored SKU identifiers kept in signal memory (UTF-8 bytes).
pub const MAX_SIGNAL_SKU_LEN: usize = 64;
/// Hard cap on persisted learning step counters.
pub const MAX_PERSISTED_LEARNING_STEPS: u32 = 1_000_000;

/// Source/kind of one delivered agent signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentSignalKind {
    /// Public news/wire/attention signal.
    #[default]
    News,
    /// Analyst consensus/estimate signal.
    Analyst,
    /// Market tape/flow signal.
    Flow,
    /// Regime/macro signal.
    Regime,
    /// Private/delayed signal delivered to one agent.
    Private,
}

/// One compact remembered signal entry in an agent's bounded queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSignalMemory {
    /// Affected SKU (bounded to [`MAX_SIGNAL_SKU_LEN`] bytes).
    pub sku: String,
    /// Signed signal delta in bps (bounded to ±[`MAX_STORED_SIGNAL_DELTA_BPS`]).
    pub delta_bps: i32,
    /// Observation game tick (never in the future of the observer).
    pub observed_tick: u64,
    /// Signal kind.
    #[serde(default)]
    pub kind: AgentSignalKind,
}

/// Persisted bounded per-agent model state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentModelState {
    /// Learned persistent belief bias in bps (bounded by config).
    #[serde(default)]
    pub learned_bias_bps: i64,
    /// Learned value-weight delta in bps (bounded).
    #[serde(default)]
    pub learned_value_weight_delta_bps: i64,
    /// Number of realized outcome observations processed.
    #[serde(default)]
    pub learning_steps: u32,
    /// Bounded remembered signal queue (oldest first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signal_memory: Vec<AgentSignalMemory>,
    /// Last scheduler decision tick recorded for this agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_decision_tick: Option<u64>,
}

impl AgentModelState {
    /// Whether this state carries no persisted information.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.learned_bias_bps == 0
            && self.learned_value_weight_delta_bps == 0
            && self.learning_steps == 0
            && self.signal_memory.is_empty()
            && self.last_decision_tick.is_none()
    }

    /// Effective signal-memory cap honoring both config and hard cap.
    #[must_use]
    pub fn signal_capacity(config: &SimulationAgentModelsConfig) -> usize {
        usize::from(config.max_signal_memory_entries).clamp(1, MAX_PERSISTED_SIGNAL_ENTRIES)
    }

    /// Enforces every persisted cap; used on hydration and before writes.
    pub fn enforce_caps(&mut self, config: &SimulationAgentModelsConfig, current_tick: u64) {
        let _ = self.normalize_caps(config, current_tick);
        self.enforce_byte_budget();
    }

    /// Applies the same age/cap normalization as hydration on live tick state.
    ///
    /// Every live write path (signal delivery, outcome learning, decision tick)
    /// enforces the serialized byte budget on mutation. When normalization
    /// changes nothing the bounded shape is unchanged, so the byte-budget check
    /// (which serializes to JSON) stays off the steady-state tick path; when
    /// normalization changes the shape, the budget is re-enforced.
    pub(crate) fn prune_live_state(
        &mut self,
        config: &SimulationAgentModelsConfig,
        current_tick: u64,
    ) {
        if self.normalize_caps(config, current_tick) {
            self.enforce_byte_budget();
        }
    }

    fn normalize_caps(&mut self, config: &SimulationAgentModelsConfig, current_tick: u64) -> bool {
        let mut changed = false;
        let max_dev = i64::try_from(config.max_belief_deviation_bps)
            .unwrap_or(2_500)
            .clamp(0, 10_000);
        let learned_bias = self.learned_bias_bps.clamp(-max_dev, max_dev);
        if learned_bias != self.learned_bias_bps {
            self.learned_bias_bps = learned_bias;
            changed = true;
        }
        let value_weight = self
            .learned_value_weight_delta_bps
            .clamp(-MAX_LEARNED_WEIGHT_DELTA_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS);
        if value_weight != self.learned_value_weight_delta_bps {
            self.learned_value_weight_delta_bps = value_weight;
            changed = true;
        }
        if self.learning_steps > MAX_PERSISTED_LEARNING_STEPS {
            self.learning_steps = MAX_PERSISTED_LEARNING_STEPS;
            changed = true;
        }
        if let Some(last_tick) = self.last_decision_tick.as_mut()
            && *last_tick > current_tick
        {
            *last_tick = current_tick;
            changed = true;
        }
        let decay_ticks = u64::from(config.signal_decay_ticks)
            .min(u64::from(config.memory_horizon_ticks))
            .max(1);
        let before_len = self.signal_memory.len();
        self.signal_memory.retain(|entry| {
            entry.observed_tick <= current_tick
                && current_tick.saturating_sub(entry.observed_tick) <= decay_ticks
                && !entry.sku.trim().is_empty()
        });
        if self.signal_memory.len() != before_len {
            changed = true;
        }
        for entry in &mut self.signal_memory {
            let old_len = entry.sku.len();
            truncate_sku(&mut entry.sku);
            if entry.sku.len() != old_len {
                changed = true;
            }
            let delta = i32::try_from(
                i64::from(entry.delta_bps)
                    .clamp(-MAX_STORED_SIGNAL_DELTA_BPS, MAX_STORED_SIGNAL_DELTA_BPS),
            )
            .unwrap_or(0);
            if delta != entry.delta_bps {
                entry.delta_bps = delta;
                changed = true;
            }
        }
        let cap = Self::signal_capacity(config);
        if self.signal_memory.len() > cap {
            let overflow = self.signal_memory.len() - cap;
            self.signal_memory.drain(0..overflow);
            changed = true;
        }
        changed
    }

    /// Deterministically prunes oldest signal entries until the serialized
    /// persisted-state byte budget is satisfied.
    fn enforce_byte_budget(&mut self) {
        while !self.signal_memory.is_empty()
            && self.serialized_bytes() > MAX_AGENT_MODEL_STATE_BYTES
        {
            self.signal_memory.remove(0);
        }
        if self.serialized_bytes() > MAX_AGENT_MODEL_STATE_BYTES {
            self.signal_memory.clear();
            self.last_decision_tick = None;
        }
    }

    /// Appends/updates one remembered signal and enforces the queue cap.
    pub(crate) fn push_signal(
        &mut self,
        sku: &str,
        delta_bps: i64,
        kind: AgentSignalKind,
        tick: u64,
        config: &SimulationAgentModelsConfig,
    ) {
        let mut sku = sku.trim().to_string();
        truncate_sku(&mut sku);
        if sku.is_empty() {
            return;
        }
        let delta = i32::try_from(
            delta_bps.clamp(-MAX_STORED_SIGNAL_DELTA_BPS, MAX_STORED_SIGNAL_DELTA_BPS),
        )
        .unwrap_or(0);
        // Coalesce repeated deliveries for the same SKU/kind instead of growing
        // the queue with redundant entries.
        if let Some(existing) = self
            .signal_memory
            .iter_mut()
            .find(|entry| entry.sku == sku && entry.kind == kind)
        {
            existing.delta_bps = i32::try_from(
                i64::from(existing.delta_bps)
                    .saturating_add(i64::from(delta))
                    .clamp(-MAX_STORED_SIGNAL_DELTA_BPS, MAX_STORED_SIGNAL_DELTA_BPS),
            )
            .unwrap_or(0);
            existing.observed_tick = existing.observed_tick.max(tick);
            return;
        }
        self.signal_memory.push(AgentSignalMemory {
            sku,
            delta_bps: delta,
            observed_tick: tick,
            kind,
        });
        let cap = Self::signal_capacity(config);
        if self.signal_memory.len() > cap {
            let overflow = self.signal_memory.len() - cap;
            self.signal_memory.drain(0..overflow);
        }
        self.enforce_byte_budget();
    }

    /// Decayed sum of remembered signals for `sku` at `tick`.
    #[must_use]
    pub fn signal_sum_bps(
        &self,
        sku: &str,
        tick: u64,
        config: &SimulationAgentModelsConfig,
    ) -> i64 {
        let mut total = 0i64;
        let decay = i64::from(config.signal_decay_ticks.max(1));
        let horizon = u64::from(config.memory_horizon_ticks).max(1);
        for entry in &self.signal_memory {
            if entry.sku != sku || entry.observed_tick > tick {
                continue;
            }
            let age = tick.saturating_sub(entry.observed_tick);
            if age > horizon {
                continue;
            }
            let remaining = (decay - i64::try_from(age).unwrap_or(decay)).max(0);
            if remaining <= 0 {
                continue;
            }
            total = total.saturating_add(crate::valuation::mul_div_sat(
                i64::from(entry.delta_bps),
                remaining,
                decay,
            ));
        }
        let max_dev = i64::try_from(config.max_belief_deviation_bps)
            .unwrap_or(2_500)
            .clamp(0, 10_000);
        total.clamp(-max_dev, max_dev)
    }

    /// Clamps learned parameters and enforces the byte budget after live
    /// writes (hydration uses `enforce_caps`/`normalize_caps` instead).
    ///
    /// This static/config-level clamp intentionally does not take
    /// `current_tick` and does not clamp `last_decision_tick`; live decision
    /// callers only write scheduler ticks <= the current tick, and
    /// future-tick clamping is enforced by `normalize_caps` on hydration and
    /// live tick pruning (which receive `current_tick`).
    pub(crate) fn clamp_bounds(&mut self, config: &SimulationAgentModelsConfig) {
        let max_dev = i64::try_from(config.max_belief_deviation_bps)
            .unwrap_or(2_500)
            .clamp(0, 10_000);
        self.learned_bias_bps = self.learned_bias_bps.clamp(-max_dev, max_dev);
        self.learned_value_weight_delta_bps = self
            .learned_value_weight_delta_bps
            .clamp(-MAX_LEARNED_WEIGHT_DELTA_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS);
        self.learning_steps = self.learning_steps.min(MAX_PERSISTED_LEARNING_STEPS);
        self.enforce_byte_budget();
    }
}

fn truncate_sku(sku: &mut String) {
    if sku.len() <= MAX_SIGNAL_SKU_LEN {
        return;
    }
    let mut end = MAX_SIGNAL_SKU_LEN;
    while end > 0 && !sku.is_char_boundary(end) {
        end -= 1;
    }
    sku.truncate(end);
}

/// Read-only public projection of one agent's model state for T50/T53/T58.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentModelReadView {
    /// Firm id.
    pub firm_id: String,
    /// Archetype id.
    pub archetype: String,
    /// Derived effective profile (bounded).
    pub profile: AgentBehaviorProfile,
    /// Learned belief bias in bps.
    pub learned_bias_bps: i64,
    /// Learned value-weight delta in bps.
    pub learned_value_weight_delta_bps: i64,
    /// Number of processed realized outcomes.
    pub learning_steps: u32,
    /// Bounded signal queue length.
    pub signal_queue_len: usize,
    /// Serialized state bytes for this agent.
    pub state_bytes: usize,
    /// Last decision tick, when any.
    #[serde(default)]
    pub last_decision_tick: Option<u64>,
}

/// Bounded aggregate metrics over active agents for T50/T58.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentModelMetrics {
    /// Number of active agents.
    pub active_agents: usize,
    /// Active agents with non-empty persisted model state.
    pub agents_with_state: usize,
    /// Total persisted signal-memory entries across active agents.
    pub total_signal_entries: usize,
    /// Maximum signal queue length observed.
    pub max_signal_queue_len: usize,
    /// Total processed learning steps across active agents.
    pub total_learning_steps: u64,
    /// Total persisted model-state bytes.
    pub total_state_bytes: usize,
    /// Maximum single-agent persisted model-state bytes.
    pub max_state_bytes: usize,
    /// Count of agents that have learned at least one outcome.
    pub agents_with_learning: usize,
    /// Sum of absolute inventory skew caps across active profiles.
    pub inventory_skew_cap_sum_bps: i64,
    /// Number of distinct derived profiles.
    pub distinct_profiles: usize,
}

impl AgentModelState {
    /// Serialized state byte size (JSON) used for budget assertions.
    #[must_use]
    pub fn serialized_bytes(&self) -> usize {
        serde_json::to_vec(self).map_or(0, |bytes| bytes.len())
    }

    /// Keeps the helper constant referenced for documentation/budget tests.
    #[must_use]
    pub const fn max_inventory_skew_bps() -> i64 {
        MAX_INVENTORY_SKEW_BPS
    }
}
