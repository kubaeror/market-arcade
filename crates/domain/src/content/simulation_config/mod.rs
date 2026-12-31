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

mod agent_business;
mod behavior;
mod core;
mod extensions;
mod market;
mod orders;
mod population;
mod realism;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

use super::invalid_config;

pub use agent_business::SimulationAgentBusinessConfig;
pub use behavior::{
    CALENDAR_VENUE_IDS, MAX_CALENDAR_MULTIPLIER_BPS, MAX_CALENDAR_MULTIPLIER_KEYS,
    SimulationCalendarConfig, SimulationGameDemandConfig, SimulationNewsDiffusionConfig,
    SimulationRivalryConfig,
};
pub use core::{
    SimulationAgentModelsConfig, SimulationLiquidityConfig, SimulationSchedulerConfig,
    SimulationVolatilityConfig,
};
pub use extensions::{
    SimulationRfqConfig, SimulationScenarioConfig, SimulationStreamConfig,
    SimulationTelemetryConfig,
};
pub use market::{
    SimulationFundamentalsConfig, SimulationInstrumentsConfig, SimulationMarketEventsConfig,
};
pub use orders::{SimulationOrderProfileConfig, TRADE_HOLD_PROFILES};
pub use population::{
    DEFAULT_POPULATION_BANDS, SimulationPopulationConfig, default_population_bands,
};
pub use realism::SimulationRealismConfig;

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

fn validate_bps_range(range: &[u64], label: &str) -> Result<(), DomainError> {
    match range {
        [min, max] if *min > 0 && min < max => Ok(()),
        _ => Err(invalid_config(format!(
            "simulation.{label} must be [positive min, larger max]"
        ))),
    }
}
