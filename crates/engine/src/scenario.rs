//! Config-gated offline multi-world scenario runner and capped/redacted
//! telemetry export (Task T52).
//!
//! The runner is pure and deterministic: each scenario builds an isolated
//! [`World`] from the loaded catalog/content/config and a fixed deterministic
//! epoch, applies validated overrides, advances the requested simulated days
//! and returns aggregate metrics. It never touches a live production world or
//! persistence store. Feature access is gated by
//! `simulation.scenario.enabled` (and telemetry export additionally by
//! `simulation.telemetry.enabled`), both disabled by default.
//!
//! Scenario payloads use strict schemas (`deny_unknown_fields`) and bounded
//! integer ranges. Telemetry exports contain only aggregate integer metrics
//! (no profile names/ids, session cookies, secrets or operator keys), use
//! fixed field ordering and are deterministically capped by sample count and
//! serialized byte size.

use std::collections::BTreeMap;

use domain::catalog::Catalog;
use domain::content::config::GameConfig;
use domain::content::{AGENT_ARCHETYPES, ContentBundle};
use serde::{Deserialize, Serialize};

use crate::economy::money_supply;
use crate::error::WorldError;
use crate::event_log::world_fingerprint;
use crate::world::{World, initialize_new_world};

/// Deterministic base world clock for offline scenarios (tick-aligned below).
pub const SCENARIO_BASE_TIME_MS: i64 = 1_700_006_400_000;
/// Hard upper bound for scenario days regardless of config.
pub const MAX_SCENARIO_DAYS_HARD: u32 = 365;
/// Maximum characters in a scenario id.
pub const MAX_SCENARIO_ID_CHARS: usize = 64;
/// Telemetry export format version.
pub const TELEMETRY_FORMAT_VERSION: u16 = 1;
/// Maximum telemetry samples retained in one export.
pub const MAX_TELEMETRY_SAMPLES: usize = 512;
/// Hard byte cap for one bounded telemetry export JSON body.
pub const MAX_TELEMETRY_EXPORT_BYTES: usize = 256 * 1024;
/// Fixed redaction marker returned in every telemetry export.
pub const TELEMETRY_REDACTION: &str = "aggregate_only_no_pii";

/// Strict offline/operator scenario payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioSpec {
    /// Stable scenario identifier (1..=64 ASCII safe chars).
    pub id: String,
    /// Deterministic world seed.
    pub seed: u64,
    /// Simulated game days (1..=configured `max_days`).
    pub days: u32,
    /// Optional active speed preset override (must be allowed by config).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<u64>,
    /// Optional population config overrides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub population: Option<ScenarioPopulationOverride>,
    /// Optional deterministic volatility overrides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volatility: Option<ScenarioVolatilityOverride>,
    /// Optional world-rule overrides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<ScenarioRulesOverride>,
}

/// Strict population overrides for a scenario run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ScenarioPopulationOverride {
    /// Enables generated population seeding for the scenario world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Whether curated founders count against bands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_founders: Option<bool>,
    /// Band count overrides keyed by canonical archetype (merged over defaults).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bands: Option<BTreeMap<String, u32>>,
    /// Optional stress multiplier override in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stress_multiplier_bps: Option<u32>,
    /// Optional active-agent cap override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_active: Option<u32>,
    /// Optional archived-agent cap override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_archived: Option<u32>,
}

/// Strict deterministic volatility overrides for a scenario run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ScenarioVolatilityOverride {
    /// Maximum symmetric daily drift in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_drift_max_bps: Option<u64>,
    /// Daily mean-reversion pull in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_mean_reversion_bps: Option<u64>,
    /// Per-tick mean-reversion pull in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_mean_reversion_bps: Option<u64>,
    /// Maximum single-tick move in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tick_move_bps: Option<u64>,
    /// Maximum single event/pressure shock in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_shock_max_bps: Option<u64>,
    /// Momentum weight in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub momentum_weight_bps: Option<u64>,
    /// Upper bound of the speed amplification multiplier in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_amplification_max_bps: Option<u64>,
}

/// Strict world-rule overrides for a scenario run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ScenarioRulesOverride {
    /// Optional deterministic tick length in game milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_ms: Option<u64>,
    /// Maximum active non-retired profiles on the isolated scenario world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_profiles: Option<usize>,
    /// Maximum units per single order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_order_units: Option<u64>,
    /// Maximum pending open orders per owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pending_orders: Option<u64>,
    /// Default trade lock multiplier in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_lock_multiplier_default_bps: Option<u64>,
}

/// Strict batch payload accepted by the operator scenario route and CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioBatch {
    /// Scenario definitions executed sequentially in isolated worlds.
    pub scenarios: Vec<ScenarioSpec>,
}

/// One aggregate telemetry sample (integer metrics only; no PII/secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetrySample {
    /// Ticks processed at the sample point.
    pub tick: u64,
    /// Virtual world time at the sample point.
    pub world_time_ms: i64,
    /// Total live money supply in integer cents.
    pub total_money_cents: i64,
    /// Tracked external net inflow in integer cents.
    pub external_net_inflow_cents: i64,
    /// Conservation residual in integer cents (zero when conserved).
    pub conservation_residual_cents: i64,
    /// Active autonomous agents.
    pub active_agents: usize,
    /// Retained public tape prints.
    pub tape_fills: u64,
    /// Retained public tape gross volume in integer cents.
    pub tape_volume_cents: i64,
    /// Regime volatility in bps.
    pub volatility_bps: i64,
    /// Market index value in micros.
    pub index_value_micros: i64,
    /// 24h market index change in bps.
    pub index_change_24h_bps: i64,
}

/// Capped, redacted telemetry export for one scenario world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryExport {
    /// Export envelope format version.
    pub format_version: u16,
    /// Fixed redaction contract marker.
    pub redaction: String,
    /// Validated scenario id (no names/ids/PII).
    pub scenario_id: String,
    /// Deterministic world seed.
    pub seed: u64,
    /// Simulated game days.
    pub days: u32,
    /// Active speed used.
    pub speed: u64,
    /// Sample interval in game ticks.
    pub sample_interval_ticks: u32,
    /// Total samples produced before caps.
    pub samples_total: u64,
    /// Samples retained in this export.
    pub samples_retained: usize,
    /// Whether any sample was dropped by retention/byte caps.
    pub truncated: bool,
    /// Deterministic state fingerprint of the final scenario world.
    pub state_fingerprint: u64,
    /// Aggregate samples ordered by ascending tick.
    pub samples: Vec<TelemetrySample>,
}

impl TelemetryExport {
    /// Serializes the export deterministically, dropping the oldest samples
    /// until the JSON fits [`MAX_TELEMETRY_EXPORT_BYTES`].
    ///
    /// # Errors
    ///
    /// Returns [`ScenarioError::TelemetryExportTooLarge`] when even metadata
    /// plus the newest sample cannot fit, or serialization fails.
    pub fn to_json_string_bounded(&self) -> Result<String, ScenarioError> {
        let full = serde_json::to_string(self)
            .map_err(|err| ScenarioError::Serialization(err.to_string()))?;
        if full.len() <= MAX_TELEMETRY_EXPORT_BYTES {
            return Ok(full);
        }
        let total = self.samples.len();
        let mut low = 0usize;
        let mut high = total.saturating_sub(1);
        let mut best: Option<String> = None;
        while low <= high {
            let mid = low + (high - low) / 2;
            let mut trial = self.clone();
            trial.samples = if mid == 0 {
                Vec::new()
            } else {
                self.samples[total - mid..].to_vec()
            };
            trial.samples_retained = trial.samples.len();
            trial.truncated = true;
            let rendered = serde_json::to_string(&trial)
                .map_err(|err| ScenarioError::Serialization(err.to_string()))?;
            if rendered.len() <= MAX_TELEMETRY_EXPORT_BYTES {
                best = Some(rendered);
                low = mid.saturating_add(1);
            } else if mid == 0 {
                break;
            } else {
                high = mid - 1;
            }
        }
        best.ok_or(ScenarioError::TelemetryExportTooLarge)
    }
}

/// Deterministic aggregate metrics for one scenario run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioMetrics {
    /// Ticks processed.
    pub ticks_processed: u64,
    /// Final virtual world time.
    pub world_time_ms: i64,
    /// Active autonomous agents at the end.
    pub active_agents: usize,
    /// Active population counts keyed by archetype.
    pub population_bands: BTreeMap<String, usize>,
    /// Total live money supply in integer cents.
    pub total_money_cents: i64,
    /// Tracked external net inflow in integer cents.
    pub external_net_inflow_cents: i64,
    /// Conservation residual in integer cents.
    pub conservation_residual_cents: i64,
    /// Whether money supply is conserved.
    pub conservation_ok: bool,
    /// House Treasury fees in integer cents.
    pub house_fees_cents: i64,
    /// Retained public tape prints.
    pub tape_fills: u64,
    /// Retained public tape gross volume in integer cents.
    pub tape_volume_cents: i64,
    /// Resolved prediction markets.
    pub predictions_resolved: u64,
    /// Regime volatility in bps.
    pub volatility_bps: i64,
    /// Market index value in micros.
    pub index_value_micros: i64,
    /// 24h market index change in bps.
    pub index_change_24h_bps: i64,
    /// Deterministic state fingerprint of the final scenario world.
    pub state_fingerprint: u64,
}

/// Result of one isolated scenario run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioRunResult {
    /// Scenario id.
    pub scenario_id: String,
    /// Scenario seed.
    pub seed: u64,
    /// Simulated game days.
    pub days: u32,
    /// Effective active speed.
    pub speed: u64,
    /// Deterministic aggregate metrics.
    pub metrics: ScenarioMetrics,
    /// Optional telemetry export (present only when telemetry is enabled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<TelemetryExport>,
}

/// Structured scenario error with stable code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScenarioError {
    /// Scenario runner is disabled by config (`simulation.scenario.enabled=false`).
    #[error("scenario runner is disabled by simulation.scenario.enabled")]
    Disabled,
    /// Telemetry export is disabled by config (`simulation.telemetry.enabled=false`).
    #[error("telemetry export is disabled by simulation.telemetry.enabled")]
    TelemetryDisabled,
    /// Scenario payload failed strict schema/range validation.
    #[error("invalid scenario: {0}")]
    InvalidScenario(String),
    /// Batch exceeds configured scenario limits.
    #[error("scenario limit exceeded: {0}")]
    LimitExceeded(String),
    /// Telemetry export cannot fit the byte cap.
    #[error("telemetry export exceeds the bounded byte cap")]
    TelemetryExportTooLarge,
    /// Deterministic world initialization/simulation error.
    #[error("scenario world error: {0}")]
    World(String),
    /// Serialization error.
    #[error("scenario serialization failed: {0}")]
    Serialization(String),
}

impl ScenarioError {
    /// Stable machine-readable error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Disabled => "scenario_disabled",
            Self::TelemetryDisabled => "telemetry_disabled",
            Self::InvalidScenario(_) => "invalid_scenario",
            Self::LimitExceeded(_) => "scenario_limit_exceeded",
            Self::TelemetryExportTooLarge => "telemetry_export_too_large",
            Self::World(_) | Self::Serialization(_) => "internal_error",
        }
    }
}

#[allow(clippy::needless_pass_by_value)]
fn world_error(err: WorldError) -> ScenarioError {
    ScenarioError::World(err.to_string())
}

/// Parses a strict scenario batch JSON document.
///
/// # Errors
///
/// Returns [`ScenarioError::InvalidScenario`] for malformed JSON or unknown
/// fields and [`ScenarioError::LimitExceeded`] for an oversized body.
pub fn parse_scenario_batch_json(input: &str) -> Result<ScenarioBatch, ScenarioError> {
    if input.len() > 1024 * 1024 {
        return Err(ScenarioError::LimitExceeded(
            "scenario payload exceeds 1 MiB".to_string(),
        ));
    }
    serde_json::from_str(input)
        .map_err(|err| ScenarioError::InvalidScenario(format!("malformed JSON: {err}")))
}

fn validate_scenario_id(id: &str) -> Result<String, ScenarioError> {
    let trimmed = id.trim();
    let count = trimmed.chars().count();
    if count == 0 || count > MAX_SCENARIO_ID_CHARS {
        return Err(ScenarioError::InvalidScenario(format!(
            "id must be 1..={MAX_SCENARIO_ID_CHARS} characters"
        )));
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':'))
    {
        return Err(ScenarioError::InvalidScenario(
            "id may only contain letters, digits, '_', '-', '.' and ':'".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

#[allow(clippy::too_many_lines)]
fn apply_overrides(spec: &ScenarioSpec, config: &mut GameConfig) -> Result<(), ScenarioError> {
    if let Some(population) = &spec.population {
        if let Some(enabled) = population.enabled {
            config.simulation.population.enabled = enabled;
        }
        if let Some(include_founders) = population.include_founders {
            config.simulation.population.include_founders = include_founders;
        }
        if let Some(bands) = &population.bands {
            for (archetype, count) in bands {
                if !AGENT_ARCHETYPES.contains(&archetype.as_str()) {
                    return Err(ScenarioError::InvalidScenario(format!(
                        "unknown population archetype `{archetype}`"
                    )));
                }
                if *count == 0 {
                    return Err(ScenarioError::InvalidScenario(format!(
                        "population band `{archetype}` must be positive"
                    )));
                }
                config
                    .simulation
                    .population
                    .bands
                    .insert(archetype.clone(), *count);
            }
        }
        if let Some(stress) = population.stress_multiplier_bps {
            config.simulation.population.stress_multiplier_bps = stress;
        }
        if let Some(max_active) = population.max_active {
            config.simulation.population.max_active = max_active;
        }
        if let Some(max_archived) = population.max_archived {
            config.simulation.population.max_archived = max_archived;
        }
    }
    if let Some(volatility) = &spec.volatility {
        let target = &mut config.simulation.volatility;
        if let Some(value) = volatility.daily_drift_max_bps {
            target.daily_drift_max_bps = value;
        }
        if let Some(value) = volatility.daily_mean_reversion_bps {
            target.daily_mean_reversion_bps = value;
        }
        if let Some(value) = volatility.tick_mean_reversion_bps {
            target.tick_mean_reversion_bps = value;
        }
        if let Some(value) = volatility.max_tick_move_bps {
            target.max_tick_move_bps = value;
        }
        if let Some(value) = volatility.event_shock_max_bps {
            target.event_shock_max_bps = value;
        }
        if let Some(value) = volatility.momentum_weight_bps {
            target.momentum_weight_bps = value;
        }
        if let Some(value) = volatility.speed_amplification_max_bps {
            target.speed_amplification_max_bps = value;
        }
    }
    if let Some(rules) = &spec.rules {
        if let Some(value) = rules.tick_ms {
            if !(1..=86_400_000).contains(&value) {
                return Err(ScenarioError::InvalidScenario(
                    "rules.tick_ms must be within 1..=86400000".to_string(),
                ));
            }
            config.clock.tick_ms = value;
        }
        if let Some(value) = rules.max_profiles
            && !(1..=1_000).contains(&value)
        {
            return Err(ScenarioError::InvalidScenario(
                "rules.max_profiles must be within 1..=1000".to_string(),
            ));
        }
        if let Some(value) = rules.max_order_units
            && !(1..=1_000_000).contains(&value)
        {
            return Err(ScenarioError::InvalidScenario(
                "rules.max_order_units must be within 1..=1000000".to_string(),
            ));
        }
        if let Some(value) = rules.max_pending_orders
            && !(1..=10_000).contains(&value)
        {
            return Err(ScenarioError::InvalidScenario(
                "rules.max_pending_orders must be within 1..=10000".to_string(),
            ));
        }
        if let Some(value) = rules.trade_lock_multiplier_default_bps
            && !(1..=100_000).contains(&value)
        {
            return Err(ScenarioError::InvalidScenario(
                "rules.trade_lock_multiplier_default_bps must be within 1..=100000".to_string(),
            ));
        }
    }
    config
        .validate()
        .map_err(|err| ScenarioError::InvalidScenario(err.to_string()))
}

fn scenario_ticks_per_day(tick_ms: u64) -> Result<u64, ScenarioError> {
    if tick_ms == 0 || !86_400_000u64.is_multiple_of(tick_ms) {
        return Err(ScenarioError::InvalidScenario(
            "clock.tick_ms must be positive and divide 86400000 ms (one game day)".to_string(),
        ));
    }
    Ok(86_400_000 / tick_ms)
}

/// Validates one scenario spec against the loaded config and runner limits.
///
/// # Errors
///
/// Returns [`ScenarioError::Disabled`] when the scenario feature flag is off,
/// or [`ScenarioError::InvalidScenario`] for schema/range violations.
pub fn validate_scenario(spec: &ScenarioSpec, config: &GameConfig) -> Result<(), ScenarioError> {
    if !config.simulation.scenario.enabled {
        return Err(ScenarioError::Disabled);
    }
    let _ = validate_scenario_id(&spec.id)?;
    let max_days = u32::from(config.simulation.scenario.max_days).clamp(1, MAX_SCENARIO_DAYS_HARD);
    if spec.days == 0 || spec.days > max_days {
        return Err(ScenarioError::InvalidScenario(format!(
            "days must be within 1..={max_days}"
        )));
    }
    if !config
        .clock
        .speed_presets
        .contains(&config.clock.default_speed)
    {
        return Err(ScenarioError::InvalidScenario(
            "clock.default_speed must be an allowed clock speed preset".to_string(),
        ));
    }
    let effective_speed = spec.speed.unwrap_or(config.clock.default_speed);
    if effective_speed == 0 || !config.clock.speed_presets.contains(&effective_speed) {
        return Err(ScenarioError::InvalidScenario(
            "speed must be an allowed clock speed preset".to_string(),
        ));
    }
    let mut candidate = config.clone();
    apply_overrides(spec, &mut candidate)?;
    let _ = scenario_ticks_per_day(candidate.clock.tick_ms)?;
    Ok(())
}

/// Runs one isolated deterministic scenario world.
///
/// # Errors
///
/// Returns a structured validation, disabled, limit or world error.
#[allow(clippy::too_many_lines)]
pub fn run_scenario(
    catalog: &Catalog,
    content: &ContentBundle,
    spec: &ScenarioSpec,
) -> Result<ScenarioRunResult, ScenarioError> {
    validate_scenario(spec, &content.config)?;
    let scenario_config = &content.config.simulation.scenario;
    if scenario_config.max_events_per_run == 0 {
        return Err(ScenarioError::LimitExceeded(
            "max_events_per_run must be positive".to_string(),
        ));
    }
    let mut scenario_content = content.clone();
    apply_overrides(spec, &mut scenario_content.config)?;
    let scenario_tick_ms = i64::try_from(scenario_content.config.clock.tick_ms.max(1))
        .unwrap_or(300_000)
        .max(1);
    let scenario_t0 = SCENARIO_BASE_TIME_MS - SCENARIO_BASE_TIME_MS.rem_euclid(scenario_tick_ms);
    let mut world = initialize_new_world(
        catalog,
        &scenario_content,
        &scenario_content.config,
        spec.seed,
        scenario_t0,
    )
    .map_err(world_error)?;
    let speed = spec
        .speed
        .unwrap_or(scenario_content.config.clock.default_speed);
    world.speed = speed;
    if let Some(rules) = &spec.rules {
        if let Some(max_profiles) = rules.max_profiles {
            world.rules.max_profiles = max_profiles;
        }
        if let Some(max_order_units) = rules.max_order_units {
            world.rules.max_order_units = max_order_units;
        }
        if let Some(max_pending_orders) = rules.max_pending_orders {
            world.rules.max_pending_orders = max_pending_orders;
        }
        if let Some(value) = rules.trade_lock_multiplier_default_bps {
            world.rules.trade_lock_multiplier_default_bps = value;
        }
    }
    let ticks_per_day = scenario_ticks_per_day(scenario_content.config.clock.tick_ms)?;
    let total_ticks = u64::from(spec.days).saturating_mul(ticks_per_day);
    let telemetry_cfg = &scenario_content.config.simulation.telemetry;
    let telemetry_enabled = telemetry_cfg.enabled;
    let sample_interval = u64::from(telemetry_cfg.sample_interval_ticks.max(1));
    let max_samples = if telemetry_enabled {
        let retention_samples = u64::from(telemetry_cfg.retention_ticks) / sample_interval;
        usize::try_from(retention_samples.max(1))
            .unwrap_or(MAX_TELEMETRY_SAMPLES)
            .min(MAX_TELEMETRY_SAMPLES)
            .min(
                usize::try_from(scenario_config.max_events_per_run)
                    .unwrap_or(MAX_TELEMETRY_SAMPLES)
                    .max(1),
            )
    } else {
        0
    };
    let mut telemetry = if telemetry_enabled {
        Some(TelemetryExport {
            format_version: TELEMETRY_FORMAT_VERSION,
            redaction: TELEMETRY_REDACTION.to_string(),
            scenario_id: validate_scenario_id(&spec.id)?,
            seed: spec.seed,
            days: spec.days,
            speed,
            sample_interval_ticks: telemetry_cfg.sample_interval_ticks.max(1),
            samples_total: 0,
            samples_retained: 0,
            truncated: false,
            state_fingerprint: 0,
            samples: Vec::new(),
        })
    } else {
        None
    };
    let chunk = if telemetry_enabled {
        sample_interval.min(total_ticks.max(1))
    } else {
        288
    };
    let mut advanced = 0u64;
    while advanced < total_ticks {
        let step = chunk.min(total_ticks - advanced);
        world.advance_ticks(step);
        advanced = advanced.saturating_add(step);
        if let Some(export) = telemetry.as_mut()
            && world.ticks_processed.is_multiple_of(sample_interval)
        {
            export.samples_total = export.samples_total.saturating_add(1);
            if export.samples.len() >= max_samples {
                export.samples.remove(0);
                export.truncated = true;
            }
            export.samples.push(telemetry_sample(&world));
        }
    }
    let supply = money_supply(&world);
    let tape_fills = u64::try_from(world.tape.entries.len()).unwrap_or(u64::MAX);
    let tape_volume_cents = world
        .tape
        .entries
        .iter()
        .map(|entry| entry.gross_cents.max(0))
        .fold(0i64, i64::saturating_add);
    let regime = world.bots.regime.metrics.clone();
    let index = world.market_index_summary(world.world_time_ms);
    let fingerprint =
        world_fingerprint(&world).map_err(|err| ScenarioError::World(err.to_string()))?;
    let metrics = ScenarioMetrics {
        ticks_processed: world.ticks_processed,
        world_time_ms: world.world_time_ms,
        active_agents: world.active_agent_count(),
        population_bands: world.active_agent_band_counts(),
        total_money_cents: supply.total_cents,
        external_net_inflow_cents: supply.external_net_inflow_cents,
        conservation_residual_cents: supply.conservation_residual_cents,
        conservation_ok: supply.conservation_residual_cents == 0,
        house_fees_cents: supply.house_fees_cents,
        tape_fills,
        tape_volume_cents,
        predictions_resolved: world.predictions.resolved_markets,
        volatility_bps: regime.volatility_bps,
        index_value_micros: index.index_value_micros,
        index_change_24h_bps: index.change_24h_bps,
        state_fingerprint: fingerprint,
    };
    if let Some(export) = telemetry.as_mut() {
        export.state_fingerprint = fingerprint;
        export.samples_retained = export.samples.len();
    }
    Ok(ScenarioRunResult {
        scenario_id: validate_scenario_id(&spec.id)?,
        seed: spec.seed,
        days: spec.days,
        speed,
        metrics,
        telemetry,
    })
}

/// Runs a batch of isolated deterministic scenario worlds sequentially.
/// Validation of every scenario happens before any world is built so an
/// invalid payload fails closed without partial work.
///
/// # Errors
///
/// Returns [`ScenarioError::Disabled`] when the flag is off, or a structured
/// validation/limit/world error.
pub fn run_scenarios(
    catalog: &Catalog,
    content: &ContentBundle,
    scenarios: &[ScenarioSpec],
) -> Result<Vec<ScenarioRunResult>, ScenarioError> {
    let config = &content.config;
    if !config.simulation.scenario.enabled {
        return Err(ScenarioError::Disabled);
    }
    let max_scenarios = usize::from(config.simulation.scenario.max_scenarios.max(1));
    if scenarios.is_empty() {
        return Err(ScenarioError::InvalidScenario(
            "scenarios must contain at least one definition".to_string(),
        ));
    }
    if scenarios.len() > max_scenarios {
        return Err(ScenarioError::LimitExceeded(format!(
            "at most {max_scenarios} scenarios are allowed per batch"
        )));
    }
    let mut seen_ids = std::collections::BTreeSet::new();
    for spec in scenarios {
        validate_scenario(spec, config)?;
        let id = validate_scenario_id(&spec.id)?;
        if !seen_ids.insert(id) {
            return Err(ScenarioError::InvalidScenario(
                "scenario ids must be unique within a batch".to_string(),
            ));
        }
    }
    let mut results = Vec::with_capacity(scenarios.len());
    for spec in scenarios {
        results.push(run_scenario(catalog, content, spec)?);
    }
    Ok(results)
}

fn telemetry_sample(world: &World) -> TelemetrySample {
    let supply = money_supply(world);
    let tape_fills = u64::try_from(world.tape.entries.len()).unwrap_or(u64::MAX);
    let tape_volume_cents = world
        .tape
        .entries
        .iter()
        .map(|entry| entry.gross_cents.max(0))
        .fold(0i64, i64::saturating_add);
    let index = world.market_index_summary(world.world_time_ms);
    TelemetrySample {
        tick: world.ticks_processed,
        world_time_ms: world.world_time_ms,
        total_money_cents: supply.total_cents,
        external_net_inflow_cents: supply.external_net_inflow_cents,
        conservation_residual_cents: supply.conservation_residual_cents,
        active_agents: world.active_agent_count(),
        tape_fills,
        tape_volume_cents,
        volatility_bps: world.bots.regime.metrics.volatility_bps,
        index_value_micros: index.index_value_micros,
        index_change_24h_bps: index.change_24h_bps,
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_TELEMETRY_EXPORT_BYTES, TelemetryExport, parse_scenario_batch_json};

    #[test]
    fn batch_parser_rejects_unknown_fields() {
        let valid = r#"{"scenarios":[{"id":"a","seed":1,"days":1}]}"#;
        assert!(parse_scenario_batch_json(valid).is_ok());
        let unknown = r#"{"scenarios":[{"id":"a","seed":1,"days":1,"extra":true}]}"#;
        let err = parse_scenario_batch_json(unknown).expect_err("unknown field rejected");
        assert_eq!(err.code(), "invalid_scenario");
    }

    #[test]
    fn bounded_export_drops_samples_and_respects_byte_cap() {
        let sample = super::TelemetrySample {
            tick: 1,
            world_time_ms: 1,
            total_money_cents: 100,
            external_net_inflow_cents: 100,
            conservation_residual_cents: 0,
            active_agents: 1,
            tape_fills: 0,
            tape_volume_cents: 0,
            volatility_bps: 0,
            index_value_micros: 0,
            index_change_24h_bps: 0,
        };
        let export = TelemetryExport {
            format_version: super::TELEMETRY_FORMAT_VERSION,
            redaction: super::TELEMETRY_REDACTION.to_string(),
            scenario_id: "x".to_string(),
            seed: 1,
            days: 1,
            speed: 1,
            sample_interval_ticks: 1,
            samples_total: 10_000,
            samples_retained: 10_000,
            truncated: false,
            state_fingerprint: 1,
            samples: vec![sample; 10_000],
        };
        let rendered = export.to_json_string_bounded().expect("bounded export");
        assert!(rendered.len() <= MAX_TELEMETRY_EXPORT_BYTES);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).expect("json");
        assert_eq!(parsed["truncated"], true);
        assert_eq!(parsed["redaction"], super::TELEMETRY_REDACTION);
    }
}
