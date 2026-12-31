//! Scheduler, liquidity, volatility and agent-model settings.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

use super::super::invalid_config;
use super::SimulationPopulationConfig;
use super::validate_bps_range;

/// Bounded scheduler action, fairness and deadline budgets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationSchedulerConfig {
    /// Maximum agent actions processed per tick.
    pub agent_actions_per_tick: u32,
    /// Rolling window over which every agent/archetype gets fair turns.
    pub fairness_window_ticks: u64,
    /// Maximum actions one agent may take per tick.
    pub max_actions_per_agent_per_tick: u32,
    /// Maximum actions one archetype may take per tick.
    pub max_actions_per_archetype_per_tick: u32,
    /// Maximum actions any single venue may process per tick.
    pub max_actions_per_venue_per_tick: u32,
    /// Soft wall-clock deadline budget for one live tick batch (ms).
    pub tick_deadline_ms: u64,
    /// Soft wall-clock deadline budget for one catch-up batch (ms).
    pub catchup_deadline_ms: u64,
    /// Maximum ticks advanced in one catch-up batch.
    pub max_catchup_ticks_per_batch: u32,
}

impl Default for SimulationSchedulerConfig {
    fn default() -> Self {
        Self {
            agent_actions_per_tick: 500,
            fairness_window_ticks: 20,
            max_actions_per_agent_per_tick: 4,
            max_actions_per_archetype_per_tick: 120,
            max_actions_per_venue_per_tick: 160,
            tick_deadline_ms: 250,
            catchup_deadline_ms: 5_000,
            max_catchup_ticks_per_batch: 64,
        }
    }
}

impl SimulationSchedulerConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.agent_actions_per_tick == 0 || self.agent_actions_per_tick > 100_000 {
            return Err(invalid_config(
                "simulation.scheduler.agent_actions_per_tick must be within 1..=100000",
            ));
        }
        if self.fairness_window_ticks == 0 {
            return Err(invalid_config(
                "simulation.scheduler.fairness_window_ticks must be positive",
            ));
        }
        for (label, value) in [
            (
                "max_actions_per_agent_per_tick",
                self.max_actions_per_agent_per_tick,
            ),
            (
                "max_actions_per_archetype_per_tick",
                self.max_actions_per_archetype_per_tick,
            ),
            (
                "max_actions_per_venue_per_tick",
                self.max_actions_per_venue_per_tick,
            ),
        ] {
            if value == 0 || value > self.agent_actions_per_tick {
                return Err(invalid_config(format!(
                    "simulation.scheduler.{label} must be within 1..=agent_actions_per_tick"
                )));
            }
        }
        if self.tick_deadline_ms == 0
            || self.catchup_deadline_ms == 0
            || self.max_catchup_ticks_per_batch == 0
        {
            return Err(invalid_config(
                "simulation.scheduler deadline/catch-up budgets must be positive",
            ));
        }
        if self.max_catchup_ticks_per_batch > 10_000 {
            return Err(invalid_config(
                "simulation.scheduler.max_catchup_ticks_per_batch must be <= 10000",
            ));
        }
        Ok(())
    }

    pub(super) fn validate_population_coherence(
        &self,
        population: &SimulationPopulationConfig,
    ) -> Result<(), DomainError> {
        if !population.enabled || population.bands.is_empty() {
            return Ok(());
        }
        let window = u128::from(self.fairness_window_ticks.max(1));
        let total_slots = u128::from(self.agent_actions_per_tick) * window;
        let total_agents: u128 = population
            .bands
            .values()
            .map(|count| u128::from(*count))
            .sum();
        if total_agents > total_slots {
            return Err(invalid_config(
                "simulation.scheduler agent_actions_per_tick * fairness_window_ticks must cover all active population bands",
            ));
        }
        let archetype_slots = u128::from(self.max_actions_per_archetype_per_tick) * window;
        if let Some((archetype, count)) = population
            .bands
            .iter()
            .find(|(_, count)| u128::from(**count) > archetype_slots)
        {
            return Err(invalid_config(format!(
                "simulation.scheduler max_actions_per_archetype_per_tick * fairness_window_ticks cannot serve archetype `{archetype}` band of {count} within the window"
            )));
        }
        Ok(())
    }
}

/// Account-backed liquidity desk coverage, depth and legacy fallback flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationLiquidityConfig {
    /// Number of deterministic SKU shards covered by liquidity desks.
    pub desk_shards: u32,
    /// Minimum independent desk accounts quoting each tradable SKU.
    pub min_desks_per_sku: u8,
    /// Price levels per side derived for each desk mandate.
    pub levels_per_side: u8,
    /// Quote lifetime in game ticks.
    pub quote_ttl_ticks: u64,
    /// Minimum ticks between desk requotes.
    pub requote_interval_ticks: u64,
    /// Maximum units quoted per price level.
    pub max_quote_units: u64,
    /// Maximum notional value of a single quote (cents).
    pub max_quote_notional_cents: i64,
    /// Maximum marked inventory units assigned to one desk.
    pub max_desk_inventory_units: u64,
    /// Maximum active quote levels per desk.
    pub max_quotes_per_desk: u32,
    /// Allows legacy anonymous executable quotes only when simulation is off.
    pub allow_legacy_anonymous_quotes: bool,
    /// Allows display-only indicative fallback only when simulation is off.
    pub allow_indicative_fallback: bool,
}

impl Default for SimulationLiquidityConfig {
    fn default() -> Self {
        Self {
            desk_shards: 32,
            min_desks_per_sku: 2,
            levels_per_side: 3,
            quote_ttl_ticks: 5,
            requote_interval_ticks: 1,
            max_quote_units: 100,
            max_quote_notional_cents: 5_000_000,
            max_desk_inventory_units: 250_000,
            max_quotes_per_desk: 8_192,
            allow_legacy_anonymous_quotes: false,
            allow_indicative_fallback: false,
        }
    }
}

impl SimulationLiquidityConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.desk_shards == 0 || self.desk_shards > 1_024 {
            return Err(invalid_config(
                "simulation.liquidity.desk_shards must be within 1..=1024",
            ));
        }
        if self.min_desks_per_sku < 2 || u32::from(self.min_desks_per_sku) > self.desk_shards {
            return Err(invalid_config(
                "simulation.liquidity.min_desks_per_sku must be at least 2 and <= desk_shards",
            ));
        }
        if !(1..=5).contains(&self.levels_per_side) {
            return Err(invalid_config(
                "simulation.liquidity.levels_per_side must be within 1..=5",
            ));
        }
        if self.quote_ttl_ticks == 0
            || self.quote_ttl_ticks > 10_000
            || self.requote_interval_ticks == 0
            || self.requote_interval_ticks > self.quote_ttl_ticks
        {
            return Err(invalid_config(
                "simulation.liquidity quote TTL/requote interval must be positive with requote <= TTL",
            ));
        }
        if self.max_quote_units == 0
            || self.max_quote_notional_cents <= 0
            || self.max_desk_inventory_units == 0
            || self.max_quotes_per_desk == 0
        {
            return Err(invalid_config(
                "simulation.liquidity capacity caps must be positive",
            ));
        }
        Ok(())
    }
}

/// Deterministic all-SKU speed-aware price dynamics anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationVolatilityConfig {
    /// Maximum symmetric daily drift in bps.
    pub daily_drift_max_bps: u64,
    /// Daily mean-reversion pull toward the anchor in bps.
    pub daily_mean_reversion_bps: u64,
    /// Per-tick mean-reversion pull toward the anchor in bps.
    pub tick_mean_reversion_bps: u64,
    /// Maximum single-tick move in bps.
    pub max_tick_move_bps: u64,
    /// Lower hard collar as a share of the catalog anchor in bps (3,500 = 0.35x).
    pub collar_min_bps: u64,
    /// Upper hard collar as a share of the catalog anchor in bps (25,000 = 2.5x).
    pub collar_max_bps: u64,
    /// Momentum contribution weight in bps.
    pub momentum_weight_bps: u64,
    /// Volatility-clustering contribution weight in bps.
    pub volatility_clustering_weight_bps: u64,
    /// Maximum single event/pressure shock in bps.
    pub event_shock_max_bps: u64,
    /// Target typical 24 h range `[min, max]` for low-liquidity SKUs.
    pub target_daily_range_low_liquidity_bps: Vec<u64>,
    /// Target typical 24 h range `[min, max]` for high-liquidity SKUs.
    pub target_daily_range_high_liquidity_bps: Vec<u64>,
    /// Upper bound of the speed-amplification multiplier in bps (35,000 = 3.5x).
    pub speed_amplification_max_bps: u64,
}

impl Default for SimulationVolatilityConfig {
    fn default() -> Self {
        Self {
            daily_drift_max_bps: 1_200,
            daily_mean_reversion_bps: 800,
            tick_mean_reversion_bps: 25,
            max_tick_move_bps: 500,
            collar_min_bps: 3_500,
            collar_max_bps: 25_000,
            momentum_weight_bps: 1_500,
            volatility_clustering_weight_bps: 2_000,
            event_shock_max_bps: 5_000,
            target_daily_range_low_liquidity_bps: vec![500, 1_500],
            target_daily_range_high_liquidity_bps: vec![200, 600],
            speed_amplification_max_bps: 35_000,
        }
    }
}

impl SimulationVolatilityConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.daily_drift_max_bps == 0 || self.daily_drift_max_bps > 10_000 {
            return Err(invalid_config(
                "simulation.volatility.daily_drift_max_bps must be within 1..=10000",
            ));
        }
        if self.daily_mean_reversion_bps == 0 || self.daily_mean_reversion_bps > 10_000 {
            return Err(invalid_config(
                "simulation.volatility.daily_mean_reversion_bps must be within 1..=10000",
            ));
        }
        if self.tick_mean_reversion_bps == 0 || self.tick_mean_reversion_bps > 1_000 {
            return Err(invalid_config(
                "simulation.volatility.tick_mean_reversion_bps must be within 1..=1000",
            ));
        }
        if self.max_tick_move_bps == 0 || self.max_tick_move_bps > 5_000 {
            return Err(invalid_config(
                "simulation.volatility.max_tick_move_bps must be within 1..=5000",
            ));
        }
        if self.collar_min_bps == 0
            || self.collar_min_bps >= 10_000
            || self.collar_max_bps <= 10_000
            || self.collar_max_bps > 100_000
        {
            return Err(invalid_config(
                "simulation.volatility collar_min_bps must be below 10000 and collar_max_bps above 10000",
            ));
        }
        if self.momentum_weight_bps > 10_000 {
            return Err(invalid_config(
                "simulation.volatility.momentum_weight_bps must be <= 10000",
            ));
        }
        if self.volatility_clustering_weight_bps > 10_000 {
            return Err(invalid_config(
                "simulation.volatility.volatility_clustering_weight_bps must be <= 10000",
            ));
        }
        if self.event_shock_max_bps == 0 || self.event_shock_max_bps > 50_000 {
            return Err(invalid_config(
                "simulation.volatility.event_shock_max_bps must be within 1..=50000",
            ));
        }
        validate_bps_range(
            &self.target_daily_range_low_liquidity_bps,
            "volatility.target_daily_range_low_liquidity_bps",
        )?;
        validate_bps_range(
            &self.target_daily_range_high_liquidity_bps,
            "volatility.target_daily_range_high_liquidity_bps",
        )?;
        if self.target_daily_range_low_liquidity_bps[0]
            < self.target_daily_range_high_liquidity_bps[0]
            || self.target_daily_range_low_liquidity_bps[1]
                < self.target_daily_range_high_liquidity_bps[1]
        {
            return Err(invalid_config(
                "simulation.volatility low-liquidity target range must be at least the high-liquidity range",
            ));
        }
        if !(10_000..=40_000).contains(&self.speed_amplification_max_bps) {
            return Err(invalid_config(
                "simulation.volatility.speed_amplification_max_bps must be within 10000..=40000",
            ));
        }
        Ok(())
    }
}

/// Bounded agent-model traits, focus, attention, memory and learning caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationAgentModelsConfig {
    /// Enables heterogeneous agent models (T43).
    pub enabled: bool,
    /// Maximum strategy traits assigned to one agent.
    pub max_traits_per_agent: u8,
    /// Maximum focus SKUs tracked per agent.
    pub max_focus_skus_per_agent: u8,
    /// Attention units available per agent per tick.
    pub attention_budget_per_tick: u8,
    /// Maximum attention candidates evaluated per tick.
    pub max_attention_candidates: u16,
    /// Memory horizon in game ticks.
    pub memory_horizon_ticks: u32,
    /// Maximum remembered signal entries per agent.
    pub max_signal_memory_entries: u16,
    /// Learning rate in bps per observation.
    pub learning_rate_bps: u64,
    /// Maximum absolute model weight in bps.
    pub max_model_weight_bps: u64,
    /// Maximum belief deviation from the shared anchor in bps.
    pub max_belief_deviation_bps: u64,
    /// Decay horizon for observed signals in game ticks.
    pub signal_decay_ticks: u32,
}

impl Default for SimulationAgentModelsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_traits_per_agent: 6,
            max_focus_skus_per_agent: 8,
            attention_budget_per_tick: 16,
            max_attention_candidates: 64,
            memory_horizon_ticks: 2_880,
            max_signal_memory_entries: 64,
            learning_rate_bps: 500,
            max_model_weight_bps: 10_000,
            max_belief_deviation_bps: 2_500,
            signal_decay_ticks: 288,
        }
    }
}

impl SimulationAgentModelsConfig {
    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.max_traits_per_agent == 0 || self.max_traits_per_agent > 32 {
            return Err(invalid_config(
                "simulation.agent_models.max_traits_per_agent must be within 1..=32",
            ));
        }
        if self.max_focus_skus_per_agent == 0 || self.max_focus_skus_per_agent > 32 {
            return Err(invalid_config(
                "simulation.agent_models.max_focus_skus_per_agent must be within 1..=32",
            ));
        }
        if self.attention_budget_per_tick == 0
            || self.max_attention_candidates < u16::from(self.attention_budget_per_tick)
        {
            return Err(invalid_config(
                "simulation.agent_models attention caps must be positive with candidates >= budget",
            ));
        }
        if self.memory_horizon_ticks == 0
            || self.max_signal_memory_entries == 0
            || self.signal_decay_ticks == 0
        {
            return Err(invalid_config(
                "simulation.agent_models memory caps must be positive",
            ));
        }
        if self.learning_rate_bps > 10_000 {
            return Err(invalid_config(
                "simulation.agent_models.learning_rate_bps must be <= 10000",
            ));
        }
        if self.max_model_weight_bps == 0 || self.max_model_weight_bps > 10_000 {
            return Err(invalid_config(
                "simulation.agent_models.max_model_weight_bps must be within 1..=10000",
            ));
        }
        if self.max_belief_deviation_bps > 10_000 {
            return Err(invalid_config(
                "simulation.agent_models.max_belief_deviation_bps must be <= 10000",
            ));
        }
        Ok(())
    }
}
