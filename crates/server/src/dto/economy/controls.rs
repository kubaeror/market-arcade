//! Operator economy control state and request/response DTOs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Live operator control state (not cached; can change without a world tick).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize)]
pub struct EconomyControlsState {
    /// Whether the operator pause flag freezes virtual-time advance.
    pub paused: bool,
    /// Configured tick length in game milliseconds.
    pub tick_ms: u64,
    /// Maximum ticks accepted by one operator step request.
    pub max_step_ticks: u64,
    /// Whether a player session is active.
    pub active_session: bool,
    /// Whether catch-up work is currently in progress.
    pub catching_up: bool,
    /// Whether a catch-up worker exited while catch-up remained pending.
    pub catchup_failed: bool,
    /// Whether this process currently owns a healthy writer guard.
    pub writer_lock_healthy: bool,
    /// Whether the latest persistence attempt failed.
    pub last_persistence_failed: bool,
}

/// Request for `POST /api/operator/economy/pause`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PauseEconomyRequest {
    /// Desired pause state.
    pub paused: bool,
    /// Typed confirmation: `PAUSE` when true, `RESUME` when false.
    pub confirm: String,
}

/// Response for `POST /api/operator/economy/pause`.
#[derive(Debug, Clone, Serialize)]
pub struct PauseEconomyResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time.
    pub world_time_ms: i64,
    /// Resulting pause state.
    pub paused: bool,
    /// Whether the pause flag changed.
    pub changed: bool,
}

/// Request for `POST /api/operator/economy/step`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepEconomyRequest {
    /// Bounded number of ticks to advance (1..=240).
    pub ticks: u64,
    /// Typed confirmation: must equal `STEP`.
    pub confirm: String,
}

/// Response for `POST /api/operator/economy/step`.
#[derive(Debug, Clone, Serialize)]
pub struct StepEconomyResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time.
    pub world_time_ms: i64,
    /// Ticks advanced.
    pub ticks: u64,
    /// Cumulative ticks processed.
    pub ticks_processed: u64,
    /// Whether the world remains paused.
    pub paused: bool,
}

/// Request for `POST /api/operator/economy/population`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PopulationControlRequest {
    /// `seed` (initial population) or `scale` (bounded replenishment).
    pub mode: String,
    /// Stress band scaling (seed only).
    #[serde(default)]
    pub stress: bool,
    /// Typed confirmation: `SEED` for seed, `SCALE` for scale.
    pub confirm: String,
}

/// Response for `POST /api/operator/economy/population`.
#[derive(Debug, Clone, Serialize)]
pub struct PopulationControlResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time.
    pub world_time_ms: i64,
    /// Applied mode (`seed` or `scale`).
    pub mode: String,
    /// Stress scaling request flag.
    pub stress: bool,
    /// Active agents before the control.
    pub active_agents_before: usize,
    /// Active agents after the control.
    pub active_agents_after: usize,
    /// Active agents added.
    pub active_delta: usize,
    /// Active counts by canonical archetype after the control.
    pub by_archetype: BTreeMap<String, usize>,
    /// Warning text about destructive full-wipe reset semantics.
    pub warning: String,
}
