//! `simulation` configuration section: a staged, additive contract for the
//! full autonomous-agent simulation, all-SKU price dynamics, account-backed
//! liquidity, scheduling, models, fundamentals and optional P1/P2 extensions.
//!
//! Every nested section carries `#[serde(default)]` and `deny_unknown_fields`
//! so partial/legacy `config.json` documents decode with complete defaults
//! while misspelled fields are rejected in the importer authoring model and
//! runtime parser alike. Defaults keep `population.enabled = false` (the
//! legacy 28-bot roster stays untouched until T48/T61), keep player game EV/RTP
//! untouched (`game_demand.enabled = false`) and keep optional P1/P2 surfaces
//! disabled (`rfq`, `stream`, `telemetry`, `scenario`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::agent::AGENT_ARCHETYPES;
use crate::error::DomainError;

use super::invalid_config;

/// Default population band counts by archetype (sum = 1,000 active agents).
///
/// `market_maker` is the canonical liquidity-desk archetype id.
pub const DEFAULT_POPULATION_BANDS: [(&str, u32); 8] = [
    ("market_maker", 100),
    ("flipper", 220),
    ("sniper", 120),
    ("collector_fund", 90),
    ("whale", 50),
    ("unboxer_alchemist", 120),
    ("casual_cohort", 250),
    ("analyst", 50),
];

/// Supported trade-hold profiles for `order_profile`.
pub const TRADE_HOLD_PROFILES: [&str; 2] = ["game_30m", "realism_7d"];

/// Known scheduler venue keys accepted by calendar activity overrides.
pub const CALENDAR_VENUE_IDS: [&str; 12] = [
    "market",
    "vault",
    "exchange",
    "otc",
    "quiet",
    "wanted",
    "lots",
    "predictions",
    "circle",
    "games",
    "craft",
    "armory",
];

/// Hard upper bound for configured calendar activity multiplier maps.
pub const MAX_CALENDAR_MULTIPLIER_KEYS: usize = 32;
/// Hard upper bound for one calendar activity multiplier in bps (5x).
pub const MAX_CALENDAR_MULTIPLIER_BPS: u64 = 50_000;

/// Default active-agent population bands (sum 1,000).
#[must_use]
pub fn default_population_bands() -> BTreeMap<String, u32> {
    DEFAULT_POPULATION_BANDS
        .iter()
        .map(|(archetype, count)| ((*archetype).to_owned(), *count))
        .collect()
}

/// Top-level `simulation` section of `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationConfig {
    /// Population bands, lifecycle and staged activation (T28/T29/T48/T61).
    pub population: SimulationPopulationConfig,
    /// Bounded fair scheduler budgets (T30/T48).
    pub scheduler: SimulationSchedulerConfig,
    /// Account-backed liquidity desk coverage and capacity (T35/T36/T41b).
    pub liquidity: SimulationLiquidityConfig,
    /// Deterministic all-SKU speed-aware price dynamics (T40).
    pub volatility: SimulationVolatilityConfig,
    /// Bounded agent traits, attention, memory and learning (T43).
    pub agent_models: SimulationAgentModelsConfig,
    /// Demand cycles, forecasts, hedging and EV inputs (T42/T44).
    #[serde(default)]
    pub fundamentals: SimulationFundamentalsConfig,
    /// News/analyst signal delivery and attention caps (T53/T56).
    pub news_diffusion: SimulationNewsDiffusionConfig,
    /// NPC rivalry tracking and challenge caps (T53/T56).
    pub rivalry: SimulationRivalryConfig,
    /// NPC game demand knobs (T54; player EV/RTP unchanged).
    pub game_demand: SimulationGameDemandConfig,
    /// Deterministic game-epoch seasonality, buckets and burst caps (T55).
    pub calendar: SimulationCalendarConfig,
    /// Whether narrative/faction metadata participates (T33; default true).
    pub narratives_enabled: bool,
    /// Advanced order flags, fees, latency/queue and trade-hold profile (T38).
    pub order_profile: SimulationOrderProfileConfig,
    /// RFQ/dark-pool contract flags and caps (T39; disabled by default).
    pub rfq: SimulationRfqConfig,
    /// Streaming event contract flags and caps (T39; disabled by default).
    pub stream: SimulationStreamConfig,
    /// Operator telemetry sampling caps (T52; disabled by default).
    pub telemetry: SimulationTelemetryConfig,
    /// Offline scenario runner caps (T52; disabled by default).
    pub scenario: SimulationScenarioConfig,
    /// Agent operating costs, payroll, dividends and external investors
    /// (Task T14; disabled by default).
    pub agent_business: SimulationAgentBusinessConfig,
    /// Config-gated index-basket and event-linked derivative instruments
    /// (Task T45; disabled by default and omitted from serialized defaults).
    #[serde(
        default,
        skip_serializing_if = "SimulationInstrumentsConfig::is_default"
    )]
    pub instruments: SimulationInstrumentsConfig,
    /// Config-gated P1 realism systems: sponsorships/ownership flows, public
    /// analyst track records and rumor cycles, negotiation/auction depth and
    /// cross-archetype prediction participation (Task T56; disabled by default
    /// and omitted from serialized defaults).
    #[serde(default, skip_serializing_if = "SimulationRealismConfig::is_default")]
    pub realism: SimulationRealismConfig,
    /// Config-gated P2 narrative/regulatory/esports tournament event markets
    /// linked to predictions and T45 instruments (Task T57; disabled by default
    /// and omitted from serialized defaults).
    #[serde(
        default,
        skip_serializing_if = "SimulationMarketEventsConfig::is_default"
    )]
    pub market_events: SimulationMarketEventsConfig,
}

impl Default for SimulationConfig {
    fn default() -> Self {
        Self {
            population: SimulationPopulationConfig::default(),
            scheduler: SimulationSchedulerConfig::default(),
            liquidity: SimulationLiquidityConfig::default(),
            volatility: SimulationVolatilityConfig::default(),
            agent_models: SimulationAgentModelsConfig::default(),
            fundamentals: SimulationFundamentalsConfig::default(),
            news_diffusion: SimulationNewsDiffusionConfig::default(),
            rivalry: SimulationRivalryConfig::default(),
            game_demand: SimulationGameDemandConfig::default(),
            calendar: SimulationCalendarConfig::default(),
            narratives_enabled: true,
            order_profile: SimulationOrderProfileConfig::default(),
            rfq: SimulationRfqConfig::default(),
            stream: SimulationStreamConfig::default(),
            telemetry: SimulationTelemetryConfig::default(),
            scenario: SimulationScenarioConfig::default(),
            agent_business: SimulationAgentBusinessConfig::default(),
            instruments: SimulationInstrumentsConfig::default(),
            realism: SimulationRealismConfig::default(),
            market_events: SimulationMarketEventsConfig::default(),
        }
    }
}

impl SimulationConfig {
    /// Validates every simulation section and cross-section invariants.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid section
    /// or bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        self.population.validate()?;
        self.scheduler.validate()?;
        self.scheduler
            .validate_population_coherence(&self.population)?;
        self.liquidity.validate()?;
        self.volatility.validate()?;
        self.agent_models.validate()?;
        self.fundamentals.validate()?;
        self.news_diffusion.validate()?;
        self.rivalry.validate()?;
        self.game_demand.validate()?;
        self.calendar.validate()?;
        self.order_profile.validate()?;
        self.rfq.validate()?;
        self.stream.validate()?;
        self.telemetry.validate()?;
        self.scenario.validate()?;
        self.agent_business.validate()?;
        self.instruments.validate()?;
        self.realism.validate()?;
        self.market_events.validate()?;
        if self.population.enabled {
            if self.liquidity.allow_legacy_anonymous_quotes {
                return Err(invalid_config(
                    "simulation.liquidity.allow_legacy_anonymous_quotes must be false when population is enabled",
                ));
            }
            if self.liquidity.allow_indicative_fallback {
                return Err(invalid_config(
                    "simulation.liquidity.allow_indicative_fallback must be false when population is enabled",
                ));
            }
        }
        Ok(())
    }
}

/// Population bands, founders, stress scaling and lifecycle caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationPopulationConfig {
    /// Enables the generated agent population (staged false until T48/T61).
    pub enabled: bool,
    /// Whether curated `firms.json` founders count against their bands.
    pub include_founders: bool,
    /// Active band counts keyed by canonical archetype id (`market_maker` is
    /// the liquidity desk; `analyst` is the analyst/research pool).
    pub bands: BTreeMap<String, u32>,
    /// Stress population multiplier in bps over the base band total
    /// (20,000 = 2x = 2,000 active agents for the default 1,000 bands).
    pub stress_multiplier_bps: u32,
    /// Hard cap on active agents, including stress populations.
    pub max_active: u32,
    /// Hard cap on archived former/bankrupt identities retained for history.
    pub max_archived: u32,
    /// Game ticks between procedural entry checks.
    pub birth_cadence_ticks: u64,
    /// Game ticks between retirement checks.
    pub retire_cadence_ticks: u64,
    /// Delay ticks before a retired/bankrupt slot is replenished.
    pub replenish_delay_ticks: u64,
    /// Maximum new agents admitted per game tick.
    pub max_births_per_tick: u32,
    /// Maximum agents retired per game tick.
    pub max_retirements_per_tick: u32,
}

impl Default for SimulationPopulationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            include_founders: true,
            bands: default_population_bands(),
            stress_multiplier_bps: 20_000,
            max_active: 2_000,
            max_archived: 4_000,
            birth_cadence_ticks: 12,
            retire_cadence_ticks: 288,
            replenish_delay_ticks: 72,
            max_births_per_tick: 4,
            max_retirements_per_tick: 4,
        }
    }
}

impl SimulationPopulationConfig {
    /// Validates band keys/counts, lifecycle caps and stress bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.max_active == 0 || self.max_active > 100_000 {
            return Err(invalid_config(
                "simulation.population.max_active must be within 1..=100000",
            ));
        }
        if self.max_archived == 0 || self.max_archived > 1_000_000 {
            return Err(invalid_config(
                "simulation.population.max_archived must be within 1..=1000000",
            ));
        }
        if !(10_000..=30_000).contains(&self.stress_multiplier_bps) {
            return Err(invalid_config(
                "simulation.population.stress_multiplier_bps must be within 10000..=30000",
            ));
        }
        if self.birth_cadence_ticks == 0
            || self.retire_cadence_ticks == 0
            || self.max_births_per_tick == 0
            || self.max_retirements_per_tick == 0
        {
            return Err(invalid_config(
                "simulation.population lifecycle cadence/caps must be positive",
            ));
        }
        if self.bands.is_empty() {
            if self.enabled {
                return Err(invalid_config(
                    "simulation.population.bands must not be empty when population is enabled",
                ));
            }
            return Ok(());
        }
        let mut total = 0_u64;
        for (archetype, count) in &self.bands {
            if !AGENT_ARCHETYPES.contains(&archetype.as_str()) {
                return Err(invalid_config(format!(
                    "simulation.population.bands contains unknown archetype `{archetype}`"
                )));
            }
            if self.enabled && *count == 0 {
                return Err(invalid_config(format!(
                    "simulation.population.bands.{archetype} must be positive when population is enabled"
                )));
            }
            total = total.saturating_add(u64::from(*count));
        }
        if self.enabled {
            for archetype in AGENT_ARCHETYPES {
                if !self.bands.contains_key(archetype) {
                    return Err(invalid_config(format!(
                        "simulation.population.bands missing archetype `{archetype}`"
                    )));
                }
            }
        }
        if total > u64::from(self.max_active) {
            return Err(invalid_config(
                "simulation.population.bands total exceeds max_active",
            ));
        }
        let stress_total = total.saturating_mul(u64::from(self.stress_multiplier_bps)) / 10_000;
        if stress_total > u64::from(self.max_active) {
            return Err(invalid_config(
                "simulation.population stress total exceeds max_active",
            ));
        }
        Ok(())
    }
}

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
    fn validate(&self) -> Result<(), DomainError> {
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

    fn validate_population_coherence(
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
    fn validate(&self) -> Result<(), DomainError> {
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
    fn validate(&self) -> Result<(), DomainError> {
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
    fn validate(&self) -> Result<(), DomainError> {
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

/// Demand cycle, forecast, hedging and EV-input settings (T42/T44).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationFundamentalsConfig {
    /// Enables fundamental/demand models. When false, T42 fundamental anchors
    /// are market-only (no EV/scarcity/agent overrides), sparse flow recording
    /// and fundamental pressure are disabled.
    pub enabled: bool,
    /// Demand cycle length in game ticks.
    pub demand_cycle_ticks: u64,
    /// Demand cycle amplitude in bps.
    pub demand_amplitude_bps: u64,
    /// Forecast horizon in game ticks.
    pub forecast_horizon_ticks: u32,
    /// Bounded forecast error in bps.
    pub forecast_error_bps: u64,
    /// Enables hedging behavior for forward/inventory risk.
    pub hedging_enabled: bool,
    /// Maximum hedged share of exposure in bps.
    pub max_hedge_ratio_bps: u64,
    /// Rebalance interval in game ticks.
    pub hedge_rebalance_interval_ticks: u64,
    /// Case-opening EV weight in bps.
    pub case_ev_weight_bps: u64,
    /// Trade-up EV weight in bps.
    pub trade_up_weight_bps: u64,
    /// Scarcity/float weight in bps.
    pub scarcity_weight_bps: u64,
    /// Demand sensitivity to price/pressure in bps.
    pub demand_sensitivity_bps: u64,
    /// Supply-pressure weight in bps.
    pub supply_pressure_weight_bps: u64,
    /// Enables T44 demand cycles and recorded demand shocks in fundamental
    /// anchors (default false keeps legacy T42 anchors/dynamics untouched).
    #[serde(default, skip_serializing_if = "is_false")]
    pub demand_cycles_enabled: bool,
    /// Enables automatic T44 analyst forecast tracking on analyst ticks
    /// (default false keeps snapshots free of forecast state).
    #[serde(default, skip_serializing_if = "is_false")]
    pub forecast_tracking_enabled: bool,
}

impl Default for SimulationFundamentalsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            demand_cycle_ticks: 288,
            demand_amplitude_bps: 1_500,
            forecast_horizon_ticks: 576,
            forecast_error_bps: 2_000,
            hedging_enabled: true,
            max_hedge_ratio_bps: 5_000,
            hedge_rebalance_interval_ticks: 12,
            case_ev_weight_bps: 4_000,
            trade_up_weight_bps: 2_000,
            scarcity_weight_bps: 2_000,
            demand_sensitivity_bps: 2_500,
            supply_pressure_weight_bps: 2_000,
            demand_cycles_enabled: false,
            forecast_tracking_enabled: false,
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// `simulation.instruments` config: config-gated index-basket and event-linked
/// derivative contracts with real escrow, bounded state and deterministic
/// settlement (Task T45). Disabled by default and omitted from serialized
/// defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationInstrumentsConfig {
    /// Enables instrument creation, trading and deterministic settlement.
    pub enabled: bool,
    /// Maximum retained instrument records.
    pub max_instruments: u32,
    /// Maximum legs in one index-basket instrument.
    pub max_basket_legs: u8,
    /// Maximum notional cost per actor per instrument in cents.
    pub max_position_cents: i64,
    /// Maximum total escrow (issuer collateral + pool cash) per instrument.
    pub max_pool_cents: i64,
    /// Maximum aggregate payout/outstanding shares per instrument in cents.
    pub max_payout_cents: i64,
    /// Trading fee in bps routed to the House Treasury.
    pub fee_bps: u64,
    /// Minimum displayed YES price in cents (1..=99).
    pub price_min_cents: u8,
    /// Maximum displayed YES price in cents (1..=99).
    pub price_max_cents: u8,
}

impl Default for SimulationInstrumentsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_instruments: 16,
            max_basket_legs: 8,
            max_position_cents: 1_000_000,
            max_pool_cents: 10_000_000,
            max_payout_cents: 10_000_000,
            fee_bps: 100,
            price_min_cents: 1,
            price_max_cents: 99,
        }
    }
}

impl SimulationInstrumentsConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates instrument retention, leg, cap, fee and price bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.max_instruments == 0 || self.max_instruments > 1_024 {
            return Err(invalid_config(
                "simulation.instruments.max_instruments must be within 1..=1024",
            ));
        }
        if self.max_basket_legs == 0 || self.max_basket_legs > 32 {
            return Err(invalid_config(
                "simulation.instruments.max_basket_legs must be within 1..=32",
            ));
        }
        for (label, value) in [
            ("max_position_cents", self.max_position_cents),
            ("max_pool_cents", self.max_pool_cents),
            ("max_payout_cents", self.max_payout_cents),
        ] {
            if value <= 0 || value > 1_000_000_000_000 {
                return Err(invalid_config(format!(
                    "simulation.instruments.{label} must be positive and <= 1000000000000"
                )));
            }
        }
        if self.max_position_cents > self.max_payout_cents {
            return Err(invalid_config(
                "simulation.instruments.max_position_cents must be <= max_payout_cents",
            ));
        }
        if self.fee_bps > 10_000 {
            return Err(invalid_config(
                "simulation.instruments.fee_bps must be <= 10000",
            ));
        }
        if self.price_min_cents == 0
            || self.price_max_cents < self.price_min_cents
            || self.price_max_cents > 99
        {
            return Err(invalid_config(
                "simulation.instruments price bounds must satisfy 1 <= min <= max <= 99",
            ));
        }
        Ok(())
    }
}

/// `simulation.realism` config: sponsorships/ownership contracts, public
/// analyst track records and rumor cycles, negotiation/auction depth and
/// cross-archetype prediction participation (Task T56). Disabled by default and
/// omitted from serialized defaults so legacy worlds stay byte-clean.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationRealismConfig {
    /// Master switch for all T56 realism systems.
    pub enabled: bool,
    /// Enables sponsor/ownership/league-prize contracts.
    pub sponsorships_enabled: bool,
    /// Enables public rumor cycles driven by T44 forecast track records.
    pub rumor_cycles_enabled: bool,
    /// Enables negotiation round caps and Wanted counteroffers.
    pub negotiation_depth_enabled: bool,
    /// Enables auction sniping/bid-shading strategy events.
    pub auction_strategy_enabled: bool,
    /// Enables cross-archetype prediction participation/information scoring.
    pub prediction_depth_enabled: bool,
    /// Maximum retained sponsor contracts.
    pub max_sponsor_contracts: u32,
    /// Maximum retained sponsor payment records.
    pub max_sponsor_payments: u32,
    /// Maximum retained sponsor/league story records.
    pub max_sponsor_stories: u32,
    /// Maximum single sponsor payment/contract amount in cents.
    pub max_sponsor_payment_cents: i64,
    /// Maximum sponsor contract duration in game ticks.
    pub max_sponsor_duration_ticks: u64,
    /// Maximum negotiation/counteroffer rounds per thread.
    pub max_negotiation_rounds: u8,
    /// Maximum retained negotiation records.
    pub max_negotiation_records: u32,
    /// Maximum retained auction strategy events.
    pub max_auction_events: u32,
    /// Maximum bid-shading discount below the bot's reservation bid in bps.
    pub auction_snipe_shade_bps: u64,
    /// Maximum retained prediction participation records.
    pub max_prediction_participation_records: u32,
    /// Maximum information-score bonus in bps.
    pub prediction_information_bonus_cap_bps: u64,
    /// Ticks between automatic rumor cycle openings.
    pub rumor_cycle_interval_ticks: u64,
    /// Lifetime of one rumor cycle in game ticks.
    pub rumor_cycle_ttl_ticks: u64,
    /// Maximum concurrently open rumor cycles.
    pub max_active_rumor_cycles: u8,
    /// Maximum retained rumor cycle records.
    pub max_rumor_cycles: u32,
}

impl Default for SimulationRealismConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sponsorships_enabled: true,
            rumor_cycles_enabled: true,
            negotiation_depth_enabled: true,
            auction_strategy_enabled: true,
            prediction_depth_enabled: true,
            max_sponsor_contracts: 32,
            max_sponsor_payments: 128,
            max_sponsor_stories: 32,
            max_sponsor_payment_cents: 1_000_000,
            max_sponsor_duration_ticks: 4_032,
            max_negotiation_rounds: 3,
            max_negotiation_records: 128,
            max_auction_events: 32,
            auction_snipe_shade_bps: 250,
            max_prediction_participation_records: 64,
            prediction_information_bonus_cap_bps: 500,
            rumor_cycle_interval_ticks: 288,
            rumor_cycle_ttl_ticks: 288,
            max_active_rumor_cycles: 4,
            max_rumor_cycles: 32,
        }
    }
}

impl SimulationRealismConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates caps/cadence/duration bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        for (label, value, max) in [
            ("max_sponsor_contracts", self.max_sponsor_contracts, 512),
            ("max_sponsor_payments", self.max_sponsor_payments, 2_048),
            ("max_sponsor_stories", self.max_sponsor_stories, 256),
            (
                "max_negotiation_records",
                self.max_negotiation_records,
                2_048,
            ),
            ("max_auction_events", self.max_auction_events, 512),
            (
                "max_prediction_participation_records",
                self.max_prediction_participation_records,
                2_048,
            ),
            ("max_rumor_cycles", self.max_rumor_cycles, 2_048),
        ] {
            if value == 0 || value > max {
                return Err(invalid_config(format!(
                    "simulation.realism.{label} must be within 1..={max}"
                )));
            }
        }
        if self.max_sponsor_payment_cents <= 0 || self.max_sponsor_payment_cents > 1_000_000_000_000
        {
            return Err(invalid_config(
                "simulation.realism.max_sponsor_payment_cents must be positive and <= 1000000000000",
            ));
        }
        if self.max_sponsor_duration_ticks == 0 || self.max_sponsor_duration_ticks > 100_000 {
            return Err(invalid_config(
                "simulation.realism.max_sponsor_duration_ticks must be within 1..=100000",
            ));
        }
        if self.max_negotiation_rounds == 0 || self.max_negotiation_rounds > 16 {
            return Err(invalid_config(
                "simulation.realism.max_negotiation_rounds must be within 1..=16",
            ));
        }
        if self.auction_snipe_shade_bps > 1_000 {
            return Err(invalid_config(
                "simulation.realism.auction_snipe_shade_bps must be <= 1000",
            ));
        }
        if self.prediction_information_bonus_cap_bps > 10_000 {
            return Err(invalid_config(
                "simulation.realism.prediction_information_bonus_cap_bps must be <= 10000",
            ));
        }
        if self.rumor_cycle_interval_ticks == 0
            || self.rumor_cycle_interval_ticks > 100_000
            || self.rumor_cycle_ttl_ticks == 0
            || self.rumor_cycle_ttl_ticks > 100_000
        {
            return Err(invalid_config(
                "simulation.realism rumor cycle interval/ttl must be within 1..=100000",
            ));
        }
        if self.max_active_rumor_cycles == 0
            || self.max_active_rumor_cycles > 32
            || u32::from(self.max_active_rumor_cycles) > self.max_rumor_cycles
        {
            return Err(invalid_config(
                "simulation.realism.max_active_rumor_cycles must be 1..=32 and <= max_rumor_cycles",
            ));
        }
        Ok(())
    }
}

/// `simulation.market_events` config: config-gated P2 narrative, regulatory
/// and esports-tournament event markets linked to predictions/T45 instruments
/// (Task T57). Disabled by default and omitted from serialized defaults.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationMarketEventsConfig {
    /// Master switch for T57 event-market scheduling/effects/resolution.
    pub enabled: bool,
    /// Enables tournament/esports templates.
    pub tournament_enabled: bool,
    /// Enables regulatory templates.
    pub regulatory_enabled: bool,
    /// Enables narrative/scandal templates.
    pub narrative_enabled: bool,
    /// Game ticks between automatic template scheduling.
    pub schedule_interval_ticks: u64,
    /// Game ticks between schedule and event start.
    pub lead_ticks: u64,
    /// Minimum event duration in game ticks.
    pub min_duration_ticks: u64,
    /// Maximum event duration in game ticks.
    pub max_duration_ticks: u64,
    /// Maximum concurrently scheduled/active events.
    pub max_active_events: u8,
    /// Maximum retained resolved event history records.
    pub max_history_events: u32,
    /// Maximum target SKUs per event effect.
    pub max_target_skus: u8,
    /// Maximum absolute demand shock in bps.
    pub max_demand_shock_bps: u64,
    /// Maximum absolute supply/reference shock in bps.
    pub max_supply_shock_bps: u64,
    /// Maximum attention shock in bps.
    pub max_attention_bps: u64,
}

impl Default for SimulationMarketEventsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            tournament_enabled: true,
            regulatory_enabled: true,
            narrative_enabled: true,
            schedule_interval_ticks: 288,
            lead_ticks: 0,
            min_duration_ticks: 2,
            max_duration_ticks: 144,
            max_active_events: 4,
            max_history_events: 32,
            max_target_skus: 4,
            max_demand_shock_bps: 1_500,
            max_supply_shock_bps: 500,
            max_attention_bps: 2_500,
        }
    }
}

impl SimulationMarketEventsConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates schedule/cap/shock bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the first invalid bound.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.schedule_interval_ticks == 0 || self.schedule_interval_ticks > 100_000 {
            return Err(invalid_config(
                "simulation.market_events.schedule_interval_ticks must be within 1..=100000",
            ));
        }
        if self.lead_ticks > 100_000 {
            return Err(invalid_config(
                "simulation.market_events.lead_ticks must be <= 100000",
            ));
        }
        if self.min_duration_ticks == 0
            || self.max_duration_ticks < self.min_duration_ticks
            || self.max_duration_ticks > 100_000
        {
            return Err(invalid_config(
                "simulation.market_events durations must satisfy 1 <= min <= max <= 100000",
            ));
        }
        if self.max_active_events == 0 || self.max_active_events > 16 {
            return Err(invalid_config(
                "simulation.market_events.max_active_events must be within 1..=16",
            ));
        }
        if self.max_history_events == 0 || self.max_history_events > 128 {
            return Err(invalid_config(
                "simulation.market_events.max_history_events must be within 1..=128",
            ));
        }
        if self.max_target_skus == 0 || self.max_target_skus > 8 {
            return Err(invalid_config(
                "simulation.market_events.max_target_skus must be within 1..=8",
            ));
        }
        if self.max_demand_shock_bps == 0 || self.max_demand_shock_bps > 5_000 {
            return Err(invalid_config(
                "simulation.market_events.max_demand_shock_bps must be within 1..=5000",
            ));
        }
        if self.max_supply_shock_bps == 0 || self.max_supply_shock_bps > 5_000 {
            return Err(invalid_config(
                "simulation.market_events.max_supply_shock_bps must be within 1..=5000",
            ));
        }
        if self.max_attention_bps == 0 || self.max_attention_bps > 10_000 {
            return Err(invalid_config(
                "simulation.market_events.max_attention_bps must be within 1..=10000",
            ));
        }
        Ok(())
    }
}

impl SimulationFundamentalsConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.demand_cycle_ticks < 4 {
            return Err(invalid_config(
                "simulation.fundamentals.demand_cycle_ticks must be >= 4",
            ));
        }
        if self.forecast_horizon_ticks == 0 || self.hedge_rebalance_interval_ticks == 0 {
            return Err(invalid_config(
                "simulation.fundamentals horizon/interval must be positive",
            ));
        }
        for (label, value) in [
            ("demand_amplitude_bps", self.demand_amplitude_bps),
            ("forecast_error_bps", self.forecast_error_bps),
            ("max_hedge_ratio_bps", self.max_hedge_ratio_bps),
            ("case_ev_weight_bps", self.case_ev_weight_bps),
            ("trade_up_weight_bps", self.trade_up_weight_bps),
            ("scarcity_weight_bps", self.scarcity_weight_bps),
            ("demand_sensitivity_bps", self.demand_sensitivity_bps),
            (
                "supply_pressure_weight_bps",
                self.supply_pressure_weight_bps,
            ),
        ] {
            if value > 10_000 {
                return Err(invalid_config(format!(
                    "simulation.fundamentals.{label} must be <= 10000"
                )));
            }
        }
        Ok(())
    }
}

/// News/analyst signal delivery, delay, noise and attention caps (T53/T56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationNewsDiffusionConfig {
    /// Enables heterogeneous signal diffusion.
    pub enabled: bool,
    /// Minimum delivery delay in game ticks.
    pub min_delay_ticks: u32,
    /// Maximum delivery delay in game ticks.
    pub max_delay_ticks: u32,
    /// Signal noise in bps.
    pub noise_bps: u64,
    /// Signals delivered per agent attention budget.
    pub attention_budget_per_agent: u8,
    /// Maximum signals generated per tick.
    pub max_signals_per_tick: u32,
    /// Maximum delivery records created by fan-out and processed per tick.
    pub max_deliveries_per_tick: u32,
    /// Maximum signal deliveries delivered to one agent per tick.
    pub max_signals_per_agent_per_tick: u8,
    /// Signal lifetime in game ticks.
    pub signal_ttl_ticks: u32,
    /// Maximum pending undelivered signals.
    pub max_pending_signals: u32,
    /// Maximum recipients per signal delivery.
    pub max_recipients_per_signal: u16,
}

impl Default for SimulationNewsDiffusionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_delay_ticks: 0,
            max_delay_ticks: 6,
            noise_bps: 1_500,
            attention_budget_per_agent: 8,
            max_signals_per_tick: 500,
            max_deliveries_per_tick: 2_000,
            max_signals_per_agent_per_tick: 4,
            signal_ttl_ticks: 144,
            max_pending_signals: 4_000,
            max_recipients_per_signal: 250,
        }
    }
}

impl SimulationNewsDiffusionConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.min_delay_ticks > self.max_delay_ticks {
            return Err(invalid_config(
                "simulation.news_diffusion.max_delay_ticks must be >= min_delay_ticks",
            ));
        }
        if self.noise_bps > 10_000 {
            return Err(invalid_config(
                "simulation.news_diffusion.noise_bps must be <= 10000",
            ));
        }
        if self.max_deliveries_per_tick == 0 {
            return Err(invalid_config(
                "simulation.news_diffusion.max_deliveries_per_tick must be positive",
            ));
        }
        if self.attention_budget_per_agent == 0
            || self.max_signals_per_tick == 0
            || self.max_signals_per_agent_per_tick == 0
            || self.max_signals_per_agent_per_tick > self.attention_budget_per_agent
            || self.signal_ttl_ticks == 0
            || self.max_pending_signals == 0
            || self.max_recipients_per_signal == 0
        {
            return Err(invalid_config(
                "simulation.news_diffusion attention/delivery caps are invalid",
            ));
        }
        Ok(())
    }
}

/// NPC rivalry tracking and challenge caps (T53/T56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationRivalryConfig {
    /// Enables NPC rivalry dynamics.
    pub enabled: bool,
    /// Maximum rivals tracked per agent.
    pub max_tracked_rivals_per_agent: u8,
    /// Maximum concurrent open challenges per agent.
    pub max_open_challenges_per_agent: u8,
    /// Maximum challenges issued per agent per day.
    pub max_challenges_per_day: u8,
    /// Rivalry score rolling window in game ticks.
    pub score_window_ticks: u32,
    /// Daily rivalry score decay in bps.
    pub score_decay_per_day_bps: u64,
    /// Maximum rivalry score change per tick in bps.
    pub max_score_delta_per_tick_bps: u64,
}

impl Default for SimulationRivalryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_tracked_rivals_per_agent: 12,
            max_open_challenges_per_agent: 2,
            max_challenges_per_day: 4,
            score_window_ticks: 2_016,
            score_decay_per_day_bps: 500,
            max_score_delta_per_tick_bps: 2_000,
        }
    }
}

impl SimulationRivalryConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.max_tracked_rivals_per_agent == 0
            || self.max_tracked_rivals_per_agent > 128
            || self.max_open_challenges_per_agent == 0
            || self.max_open_challenges_per_agent > self.max_tracked_rivals_per_agent
        {
            return Err(invalid_config(
                "simulation.rivalry.max_tracked_rivals_per_agent/max_open_challenges_per_agent must be positive with open <= tracked",
            ));
        }
        if self.max_challenges_per_day == 0 || self.max_challenges_per_day > 64 {
            return Err(invalid_config(
                "simulation.rivalry.max_challenges_per_day must be within 1..=64",
            ));
        }
        if self.score_window_ticks == 0
            || self.score_decay_per_day_bps > 10_000
            || self.max_score_delta_per_tick_bps > 10_000
        {
            return Err(invalid_config(
                "simulation.rivalry score window/bounds are invalid",
            ));
        }
        Ok(())
    }
}

/// NPC game-demand knobs (T54); game odds and player EV/RTP are untouched.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationGameDemandConfig {
    /// Enables NPC game demand simulation (staged false).
    pub enabled: bool,
    /// Enables NPC case-opening demand.
    pub cases_enabled: bool,
    /// Enables NPC battle demand.
    pub battles_enabled: bool,
    /// Enables NPC upgrader demand.
    pub upgrader_enabled: bool,
    /// Maximum NPC game actions per tick.
    pub max_npc_actions_per_tick: u32,
    /// Maximum game actions per agent per game day.
    pub max_actions_per_agent_per_day: u8,
    /// Maximum spend per single game action (cents).
    pub max_spend_per_action_cents: i64,
    /// Maximum daily NPC game spend per agent (cents).
    pub max_daily_spend_cents: i64,
    /// NPC demand EV scoring multiplier in micro-units (1.0 = 1,000,000).
    /// Applied only to NPC demand scoring; player game EV/RTP is unchanged.
    pub ev_calibration_micro: u64,
    /// Minimum EV edge in bps required before NPC demand reacts.
    pub min_ev_edge_bps: u64,
}

impl Default for SimulationGameDemandConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            cases_enabled: false,
            battles_enabled: false,
            upgrader_enabled: false,
            max_npc_actions_per_tick: 200,
            max_actions_per_agent_per_day: 8,
            max_spend_per_action_cents: 100_000,
            max_daily_spend_cents: 1_000_000,
            ev_calibration_micro: 1_000_000,
            min_ev_edge_bps: 500,
        }
    }
}

impl SimulationGameDemandConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.max_npc_actions_per_tick == 0 {
            return Err(invalid_config(
                "simulation.game_demand.max_npc_actions_per_tick must be positive",
            ));
        }
        if self.max_actions_per_agent_per_day == 0 {
            return Err(invalid_config(
                "simulation.game_demand.max_actions_per_agent_per_day must be positive",
            ));
        }
        if self.max_spend_per_action_cents <= 0 || self.max_daily_spend_cents <= 0 {
            return Err(invalid_config(
                "simulation.game_demand spend caps must be positive",
            ));
        }
        if !(100_000..=2_000_000).contains(&self.ev_calibration_micro) {
            return Err(invalid_config(
                "simulation.game_demand.ev_calibration_micro must be within 100000..=2000000",
            ));
        }
        if self.min_ev_edge_bps > 10_000 {
            return Err(invalid_config(
                "simulation.game_demand.min_ev_edge_bps must be <= 10000",
            ));
        }
        Ok(())
    }
}

/// Deterministic game-epoch calendar seasonality, buckets and burst caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationCalendarConfig {
    /// Enables seasonality/activity multipliers (neutral defaults until T55).
    pub enabled: bool,
    /// Number of deterministic game-time buckets per day.
    pub buckets_per_day: u8,
    /// Season length in game days.
    pub season_days: u16,
    /// Seasonal activity amplitude in bps.
    pub season_amplitude_bps: u64,
    /// Weekday activity multiplier in bps.
    pub weekday_activity_multiplier_bps: u64,
    /// Weekend activity multiplier in bps.
    pub weekend_activity_multiplier_bps: u64,
    /// Off-peak bucket activity multiplier in bps.
    pub offpeak_activity_multiplier_bps: u64,
    /// Peak bucket activity multiplier in bps.
    pub peak_activity_multiplier_bps: u64,
    /// Maximum scheduled activity bursts per game day.
    pub max_bursts_per_day: u8,
    /// Maximum burst actions per tick.
    pub max_burst_actions_per_tick: u32,
    /// Burst window length in game ticks.
    pub burst_window_ticks: u16,
    /// Optional direct archetype activity multipliers in bps (10000 = neutral;
    /// omitted keys use the built-in deterministic sensitivity profile).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub archetype_activity_multipliers_bps: BTreeMap<String, u64>,
    /// Optional direct venue activity multipliers in bps (10000 = neutral;
    /// omitted keys use the built-in deterministic sensitivity profile).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub venue_activity_multipliers_bps: BTreeMap<String, u64>,
}

impl Default for SimulationCalendarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            buckets_per_day: 24,
            season_days: 56,
            season_amplitude_bps: 2_000,
            weekday_activity_multiplier_bps: 9_500,
            weekend_activity_multiplier_bps: 11_000,
            offpeak_activity_multiplier_bps: 8_000,
            peak_activity_multiplier_bps: 12_000,
            max_bursts_per_day: 6,
            max_burst_actions_per_tick: 250,
            burst_window_ticks: 12,
            archetype_activity_multipliers_bps: BTreeMap::new(),
            venue_activity_multipliers_bps: BTreeMap::new(),
        }
    }
}

impl SimulationCalendarConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if !(1..=24).contains(&self.buckets_per_day) {
            return Err(invalid_config(
                "simulation.calendar.buckets_per_day must be within 1..=24",
            ));
        }
        if self.season_days == 0 || self.season_days > 366 {
            return Err(invalid_config(
                "simulation.calendar.season_days must be within 1..=366",
            ));
        }
        if self.season_amplitude_bps > 10_000 {
            return Err(invalid_config(
                "simulation.calendar.season_amplitude_bps must be <= 10000",
            ));
        }
        for (label, value) in [
            (
                "weekday_activity_multiplier_bps",
                self.weekday_activity_multiplier_bps,
            ),
            (
                "weekend_activity_multiplier_bps",
                self.weekend_activity_multiplier_bps,
            ),
            (
                "offpeak_activity_multiplier_bps",
                self.offpeak_activity_multiplier_bps,
            ),
            (
                "peak_activity_multiplier_bps",
                self.peak_activity_multiplier_bps,
            ),
        ] {
            if value == 0 || value > 50_000 {
                return Err(invalid_config(format!(
                    "simulation.calendar.{label} must be within 1..=50000"
                )));
            }
        }
        if self.max_bursts_per_day == 0
            || self.max_bursts_per_day > 100
            || self.max_burst_actions_per_tick == 0
            || self.burst_window_ticks == 0
        {
            return Err(invalid_config(
                "simulation.calendar burst caps must be positive and bounded",
            ));
        }
        validate_calendar_override_map(
            &self.archetype_activity_multipliers_bps,
            "archetype_activity_multipliers_bps",
            &AGENT_ARCHETYPES,
        )?;
        validate_calendar_override_map(
            &self.venue_activity_multipliers_bps,
            "venue_activity_multipliers_bps",
            &CALENDAR_VENUE_IDS,
        )?;
        Ok(())
    }
}

fn validate_calendar_override_map(
    map: &BTreeMap<String, u64>,
    label: &str,
    allowed_keys: &[&str],
) -> Result<(), DomainError> {
    if map.len() > MAX_CALENDAR_MULTIPLIER_KEYS {
        return Err(invalid_config(format!(
            "simulation.calendar.{label} must contain at most {MAX_CALENDAR_MULTIPLIER_KEYS} entries"
        )));
    }
    for (key, value) in map {
        if !allowed_keys.contains(&key.as_str()) {
            return Err(invalid_config(format!(
                "simulation.calendar.{label} contains unknown key `{key}`"
            )));
        }
        if *value == 0 || *value > MAX_CALENDAR_MULTIPLIER_BPS {
            return Err(invalid_config(format!(
                "simulation.calendar.{label}.{key} must be within 1..={MAX_CALENDAR_MULTIPLIER_BPS}"
            )));
        }
    }
    Ok(())
}

/// Advanced order-profile flags, fees, latency/queue and trade-hold profile.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationOrderProfileConfig {
    /// Enables advanced order types (T38).
    pub advanced_orders_enabled: bool,
    /// Enables pegged orders.
    pub pegged_orders_enabled: bool,
    /// Enables stop orders.
    pub stop_orders_enabled: bool,
    /// Enables trailing stops.
    pub trailing_stop_enabled: bool,
    /// Maker fee in bps.
    pub maker_fee_bps: u64,
    /// Taker fee in bps.
    pub taker_fee_bps: u64,
    /// Maker rebate in bps (funded from taker fees when enabled).
    pub maker_rebate_bps: u64,
    /// Base order latency in ticks.
    pub latency_ticks: u32,
    /// Maximum order latency in ticks.
    pub max_latency_ticks: u32,
    /// Maximum open working orders per agent.
    pub max_working_orders_per_agent: u16,
    /// Maximum price-level queue entries tracked per side.
    pub max_queue_depth_per_level: u32,
    /// Maximum ticks an unexecuted queue entry stays pending.
    pub queue_ttl_ticks: u32,
    /// Trade-hold profile id (`game_30m` default, `realism_7d` optional).
    pub trade_hold_profile: String,
    /// Game-profile trade-hold duration in game ms (30 minutes).
    pub trade_hold_ms: u64,
    /// Optional 7-day realism hold duration in game ms.
    pub realism_trade_hold_ms: u64,
    /// Maximum pegged-order offset from reference in bps.
    pub max_pegged_offset_bps: u64,
    /// Maximum stop slippage in bps.
    pub max_stop_slippage_bps: u64,
    /// Trigger evaluation interval in ticks.
    pub trigger_check_interval_ticks: u64,
}

impl Default for SimulationOrderProfileConfig {
    fn default() -> Self {
        Self {
            advanced_orders_enabled: false,
            pegged_orders_enabled: false,
            stop_orders_enabled: false,
            trailing_stop_enabled: false,
            maker_fee_bps: 0,
            taker_fee_bps: 300,
            maker_rebate_bps: 0,
            latency_ticks: 0,
            max_latency_ticks: 2,
            max_working_orders_per_agent: 64,
            max_queue_depth_per_level: 64,
            queue_ttl_ticks: 4,
            trade_hold_profile: "game_30m".to_owned(),
            trade_hold_ms: 1_800_000,
            realism_trade_hold_ms: 604_800_000,
            max_pegged_offset_bps: 500,
            max_stop_slippage_bps: 1_000,
            trigger_check_interval_ticks: 1,
        }
    }
}

impl SimulationOrderProfileConfig {
    /// Selected trade-hold duration in game milliseconds for the active
    /// `trade_hold_profile` id. Consumers must always call this helper rather
    /// than reading either duration field directly.
    #[must_use]
    pub fn active_trade_hold_ms(&self) -> u64 {
        if self.trade_hold_profile.as_str() == "realism_7d" {
            self.realism_trade_hold_ms
        } else {
            self.trade_hold_ms
        }
    }

    /// Whether the realism (7-day) trade-hold profile is selected.
    #[must_use]
    pub fn uses_realism_trade_hold(&self) -> bool {
        self.trade_hold_profile.as_str() == "realism_7d"
    }

    /// Whether the advanced maker/taker fee/rebate schedule is active.
    /// Defaults (`advanced_orders_enabled=false`, maker fee/rebate 0, taker
    /// fee 300) keep the legacy seller-fee schedule untouched; any explicit
    /// fee/rebate override or enabling the advanced profile activates it.
    #[must_use]
    pub fn advanced_fees_active(&self) -> bool {
        self.advanced_orders_enabled
            || self.maker_fee_bps != 0
            || self.maker_rebate_bps != 0
            || self.taker_fee_bps != 300
    }

    fn validate(&self) -> Result<(), DomainError> {
        if self.maker_fee_bps > 10_000 || self.maker_rebate_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile maker fee/rebate must be <= 10000",
            ));
        }
        if self.taker_fee_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile.taker_fee_bps must be <= 10000",
            ));
        }
        if self.maker_rebate_bps > self.taker_fee_bps {
            return Err(invalid_config(
                "simulation.order_profile.maker_rebate_bps must be <= taker_fee_bps",
            ));
        }
        if self.latency_ticks > self.max_latency_ticks || self.max_latency_ticks > 1_000 {
            return Err(invalid_config(
                "simulation.order_profile latency must satisfy latency_ticks <= max_latency_ticks <= 1000",
            ));
        }
        if self.max_working_orders_per_agent == 0
            || self.max_queue_depth_per_level == 0
            || self.queue_ttl_ticks == 0
        {
            return Err(invalid_config(
                "simulation.order_profile queue/order caps must be positive",
            ));
        }
        if !TRADE_HOLD_PROFILES.contains(&self.trade_hold_profile.as_str()) {
            return Err(invalid_config(
                "simulation.order_profile.trade_hold_profile must be `game_30m` or `realism_7d`",
            ));
        }
        if self.trade_hold_ms == 0 || self.realism_trade_hold_ms == 0 {
            return Err(invalid_config(
                "simulation.order_profile trade-hold durations must be positive",
            ));
        }
        if self.realism_trade_hold_ms <= self.trade_hold_ms {
            return Err(invalid_config(
                "simulation.order_profile.realism_trade_hold_ms must exceed trade_hold_ms",
            ));
        }
        if self.max_pegged_offset_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile.max_pegged_offset_bps must be <= 10000",
            ));
        }
        if self.max_stop_slippage_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile.max_stop_slippage_bps must be <= 10000",
            ));
        }
        if self.trigger_check_interval_ticks == 0 {
            return Err(invalid_config(
                "simulation.order_profile.trigger_check_interval_ticks must be positive",
            ));
        }
        Ok(())
    }
}

/// RFQ/dark-pool contract settings (T39, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationRfqConfig {
    /// Enables RFQ/dark-pool flow.
    pub enabled: bool,
    /// Maximum open RFQ requests per agent.
    pub max_open_requests_per_agent: u8,
    /// RFQ request TTL in game ticks.
    pub request_ttl_ticks: u32,
    /// Minimum quote size in units.
    pub min_quote_size_units: u64,
    /// Maximum quote size in units.
    pub max_quote_size_units: u64,
    /// Maximum quotes per RFQ request.
    pub max_quotes_per_request: u8,
    /// Maximum price improvement over reference in bps.
    pub price_improvement_cap_bps: u64,
    /// Maximum RFQ exposure in cents.
    pub exposure_cap_cents: i64,
}

impl Default for SimulationRfqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_open_requests_per_agent: 5,
            request_ttl_ticks: 12,
            min_quote_size_units: 1,
            max_quote_size_units: 1_000,
            max_quotes_per_request: 5,
            price_improvement_cap_bps: 500,
            exposure_cap_cents: 5_000_000,
        }
    }
}

impl SimulationRfqConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.max_open_requests_per_agent == 0 {
            return Err(invalid_config(
                "simulation.rfq.max_open_requests_per_agent must be positive",
            ));
        }
        if self.request_ttl_ticks == 0 {
            return Err(invalid_config(
                "simulation.rfq.request_ttl_ticks must be positive",
            ));
        }
        if self.min_quote_size_units == 0 {
            return Err(invalid_config(
                "simulation.rfq.min_quote_size_units must be positive",
            ));
        }
        if self.min_quote_size_units > self.max_quote_size_units {
            return Err(invalid_config(
                "simulation.rfq.max_quote_size_units must be >= min_quote_size_units",
            ));
        }
        if self.max_quotes_per_request == 0 {
            return Err(invalid_config(
                "simulation.rfq.max_quotes_per_request must be positive",
            ));
        }
        if self.price_improvement_cap_bps > 10_000 {
            return Err(invalid_config(
                "simulation.rfq.price_improvement_cap_bps must be <= 10000",
            ));
        }
        if self.exposure_cap_cents <= 0 {
            return Err(invalid_config(
                "simulation.rfq.exposure_cap_cents must be positive",
            ));
        }
        Ok(())
    }
}

/// Streaming event contract settings (T39, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationStreamConfig {
    /// Enables streaming subscriptions.
    pub enabled: bool,
    /// Maximum stream subscriptions per agent.
    pub max_subscriptions_per_agent: u16,
    /// Maximum queued events before backpressure.
    pub max_queue_events: u32,
    /// Event TTL in game ticks.
    pub event_ttl_ticks: u32,
    /// Maximum events published per tick.
    pub max_events_per_tick: u32,
    /// Heartbeat interval in game ticks.
    pub heartbeat_ticks: u32,
}

impl Default for SimulationStreamConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_subscriptions_per_agent: 32,
            max_queue_events: 512,
            event_ttl_ticks: 12,
            max_events_per_tick: 1_000,
            heartbeat_ticks: 1,
        }
    }
}

impl SimulationStreamConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.max_subscriptions_per_agent == 0
            || self.max_queue_events == 0
            || self.event_ttl_ticks == 0
            || self.max_events_per_tick == 0
            || self.heartbeat_ticks == 0
        {
            return Err(invalid_config(
                "simulation.stream.max_queue_events/max_events_per_tick/heartbeat must be positive",
            ));
        }
        Ok(())
    }
}

/// Operator telemetry sampling settings (T52, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationTelemetryConfig {
    /// Enables telemetry collection.
    pub enabled: bool,
    /// Sampling interval in game ticks.
    pub sample_interval_ticks: u32,
    /// Maximum events recorded per tick.
    pub max_events_per_tick: u32,
    /// Retention horizon in game ticks.
    pub retention_ticks: u32,
    /// Maximum metric series tracked.
    pub max_series: u16,
}

impl Default for SimulationTelemetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sample_interval_ticks: 12,
            max_events_per_tick: 500,
            retention_ticks: 12_000,
            max_series: 256,
        }
    }
}

impl SimulationTelemetryConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.sample_interval_ticks == 0
            || self.max_events_per_tick == 0
            || self.retention_ticks == 0
            || self.max_series == 0
        {
            return Err(invalid_config(
                "simulation.telemetry.retention_ticks/sample_interval/max_series must be positive",
            ));
        }
        Ok(())
    }
}

/// Offline scenario runner caps (T52, disabled by default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationScenarioConfig {
    /// Enables the offline scenario runner.
    pub enabled: bool,
    /// Maximum stored scenario definitions.
    pub max_scenarios: u16,
    /// Maximum concurrent scenario runs.
    pub max_concurrent_runs: u8,
    /// Maximum simulated days per run.
    pub max_days: u16,
    /// Maximum scripted events per run.
    pub max_events_per_run: u32,
}

impl Default for SimulationScenarioConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_scenarios: 16,
            max_concurrent_runs: 1,
            max_days: 30,
            max_events_per_run: 1_000,
        }
    }
}

impl SimulationScenarioConfig {
    fn validate(&self) -> Result<(), DomainError> {
        if self.max_scenarios == 0 || self.max_events_per_run == 0 {
            return Err(invalid_config(
                "simulation.scenario count/events caps must be positive",
            ));
        }
        if !(1..=8).contains(&self.max_concurrent_runs) {
            return Err(invalid_config(
                "simulation.scenario.max_concurrent_runs must be within 1..=8",
            ));
        }
        if self.max_days == 0 || self.max_days > 365 {
            return Err(invalid_config(
                "simulation.scenario.max_days must be within 1..=365",
            ));
        }
        Ok(())
    }
}

/// Agent operating costs, payroll, dividends, ownership shares and external
/// investor flows (Task T14; disabled by default for tiny fixtures).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationAgentBusinessConfig {
    /// Enables business cost/dividend/investor hooks and operations.
    pub enabled: bool,
    /// Game ticks between operating cost assessments.
    pub operating_cost_interval_ticks: u64,
    /// Flat operating cost per assessment in cents.
    pub operating_cost_flat_cents: i64,
    /// Operating cost as bps of live net worth per assessment.
    pub operating_cost_bps: u64,
    /// Hard cap on one operating cost assessment in cents.
    pub max_operating_cost_per_period_cents: i64,
    /// Game ticks between scheduled payroll payments.
    pub payroll_interval_ticks: u64,
    /// Flat scheduled payroll per active agent in cents (0 disables).
    pub payroll_cents_per_period: i64,
    /// Hard cap on one explicit/scheduled payroll payment in cents.
    pub max_payroll_per_period_cents: i64,
    /// Game ticks between scheduled dividend distributions.
    pub dividend_interval_ticks: u64,
    /// Share of positive realized `PnL` distributed per dividend period in bps.
    pub dividend_payout_bps: u64,
    /// Hard cap on one dividend distribution in cents.
    pub max_dividend_per_period_cents: i64,
    /// Maximum distinct shareholders per agent.
    pub max_shareholders_per_agent: u32,
    /// Maximum single external investor contribution in cents.
    pub investor_contribution_max_cents: i64,
    /// Maximum single external investor buyback in cents.
    pub investor_buyback_max_cents: i64,
}

impl Default for SimulationAgentBusinessConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            operating_cost_interval_ticks: 288,
            operating_cost_flat_cents: 100,
            operating_cost_bps: 0,
            max_operating_cost_per_period_cents: 10_000,
            payroll_interval_ticks: 288,
            payroll_cents_per_period: 0,
            max_payroll_per_period_cents: 10_000,
            dividend_interval_ticks: 2_016,
            dividend_payout_bps: 2_000,
            max_dividend_per_period_cents: 50_000,
            max_shareholders_per_agent: 8,
            investor_contribution_max_cents: 1_000_000,
            investor_buyback_max_cents: 1_000_000,
        }
    }
}

impl SimulationAgentBusinessConfig {
    /// Whether the section matches its disabled default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn validate(&self) -> Result<(), DomainError> {
        if self.operating_cost_interval_ticks == 0
            || self.operating_cost_interval_ticks > 100_000
            || self.payroll_interval_ticks == 0
            || self.payroll_interval_ticks > 100_000
            || self.dividend_interval_ticks == 0
            || self.dividend_interval_ticks > 100_000
        {
            return Err(invalid_config(
                "simulation.agent_business intervals must be within 1..=100000 ticks",
            ));
        }
        if self.operating_cost_flat_cents < 0
            || self.max_operating_cost_per_period_cents <= 0
            || self.payroll_cents_per_period < 0
            || self.max_payroll_per_period_cents <= 0
            || self.max_dividend_per_period_cents <= 0
            || self.investor_contribution_max_cents <= 0
            || self.investor_buyback_max_cents <= 0
        {
            return Err(invalid_config(
                "simulation.agent_business monetary caps must be positive and nonnegative",
            ));
        }
        if self.operating_cost_bps > 10_000 || self.dividend_payout_bps > 10_000 {
            return Err(invalid_config(
                "simulation.agent_business bps rates must be <= 10000",
            ));
        }
        if self.max_shareholders_per_agent == 0 || self.max_shareholders_per_agent > 64 {
            return Err(invalid_config(
                "simulation.agent_business.max_shareholders_per_agent must be within 1..=64",
            ));
        }
        Ok(())
    }
}

fn validate_bps_range(range: &[u64], label: &str) -> Result<(), DomainError> {
    match range {
        [min, max] if *min > 0 && min < max => Ok(()),
        _ => Err(invalid_config(format!(
            "simulation.{label} must be [positive min, larger max]"
        ))),
    }
}
