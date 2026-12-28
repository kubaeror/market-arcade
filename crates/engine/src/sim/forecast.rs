//! Task T44 analyst forecast model, deterministic tracking and accuracy
//! scoring. Forecast creation and evaluation use only public/past model inputs
//! (`World::agent_forecast_inputs`) with bounded deterministic noise/bias; no
//! future data, wall clock, OS RNG or network is consulted. State is sparse,
//! capped and omitted from snapshots while empty so config-off/default worlds
//! remain byte-clean.

use std::collections::BTreeMap;

use domain::rng::splitmix64;
use serde::{Deserialize, Serialize};

use crate::valuation::mul_div_sat;
use crate::world::World;

/// Hard cap on pending analyst forecasts retained in state.
pub const MAX_PENDING_FORECASTS: usize = 128;
/// Hard cap on per-firm forecast statistics retained in state.
pub const MAX_ANALYST_FORECAST_STATS: usize = 256;
/// Maximum stored SKU bytes in a forecast record.
pub const MAX_FORECAST_SKU_LEN: usize = 64;
/// Maximum stored firm id bytes in forecast stats.
pub const MAX_FORECAST_FIRM_ID_LEN: usize = 96;

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

/// One pending analyst forecast for a firm/SKU pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalystForecast {
    /// Firm/analyst id.
    pub firm_id: String,
    /// Target SKU.
    pub sku: String,
    /// Tick when the forecast was issued/updated.
    pub issued_tick: u64,
    /// Tick when the forecast matures.
    pub horizon_tick: u64,
    /// Game timestamp when issued/updated.
    pub issued_at_ms: i64,
    /// Public FVM snapshot at issue time (cents).
    pub base_fvm_cents: i64,
    /// Model value/momentum/signal component before bias/noise (bps).
    pub model_signal_bps: i64,
    /// Persistent deterministic firm/SKU bias (bps).
    pub bias_bps: i64,
    /// Predicted FVM change over the horizon (bps, bounded).
    pub predicted_change_bps: i64,
}

/// Bounded per-firm forecast accuracy/bias/score statistics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AnalystForecastStats {
    /// Firm/analyst id.
    #[serde(default)]
    pub firm_id: String,
    /// Forecasts issued.
    #[serde(default)]
    pub issued: u64,
    /// Same firm/SKU updates before maturity.
    #[serde(default)]
    pub updates: u64,
    /// Forecasts evaluated at maturity.
    #[serde(default)]
    pub evaluated: u64,
    /// Directionally correct evaluated forecasts.
    #[serde(default)]
    pub correct: u64,
    /// Running sum of absolute error in bps.
    #[serde(default)]
    pub sum_abs_error_bps: u64,
    /// Running sum of signed error (`predicted - realized`) in bps.
    #[serde(default)]
    pub sum_signed_error_bps: i64,
    /// Last computed skill score in bps (`0..=10000`, higher is better).
    #[serde(default)]
    pub score_bps: i64,
    /// Last computed signed bias in bps (`mean(predicted - realized)`).
    #[serde(default)]
    pub bias_bps: i64,
    /// Last issued tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_forecast_tick: Option<u64>,
    /// Last evaluated tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_evaluated_tick: Option<u64>,
}

/// Persisted sparse T44 forecast state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ForecastState {
    /// Pending forecast records (bounded, sorted deterministically by issue).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<AnalystForecast>,
    /// Per-firm aggregate stats keyed by firm id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stats: BTreeMap<String, AnalystForecastStats>,
    /// Forecasts issued (including updates counting as issued state? no).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub total_issued: u64,
    /// Forecast updates applied before maturity.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub total_updates: u64,
    /// Forecasts evaluated.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub total_evaluated: u64,
    /// Directionally correct evaluated forecasts.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub total_correct: u64,
    /// Last tick processed by the forecast hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tick: Option<u64>,
}

impl ForecastState {
    /// Whether no forecast state has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
            && self.stats.is_empty()
            && self.total_issued == 0
            && self.total_updates == 0
            && self.total_evaluated == 0
            && self.total_correct == 0
            && self.last_tick.is_none()
    }

    fn clamp_caps(&mut self) {
        for forecast in &mut self.pending {
            truncate(&mut forecast.firm_id, MAX_FORECAST_FIRM_ID_LEN);
            truncate(&mut forecast.sku, MAX_FORECAST_SKU_LEN);
            forecast.model_signal_bps = forecast.model_signal_bps.clamp(-10_000, 10_000);
            forecast.predicted_change_bps = forecast.predicted_change_bps.clamp(-10_000, 10_000);
            forecast.bias_bps = forecast.bias_bps.clamp(-10_000, 10_000);
            forecast.base_fvm_cents = forecast.base_fvm_cents.max(1);
            if forecast.horizon_tick < forecast.issued_tick {
                forecast.horizon_tick = forecast.issued_tick;
            }
        }
        if self.pending.len() > MAX_PENDING_FORECASTS {
            let overflow = self.pending.len() - MAX_PENDING_FORECASTS;
            self.pending.drain(0..overflow);
        }
        for (firm_id, stats) in &mut self.stats {
            stats.firm_id = firm_id.clone();
            truncate(&mut stats.firm_id, MAX_FORECAST_FIRM_ID_LEN);
            stats.score_bps = stats.score_bps.clamp(0, 10_000);
            stats.bias_bps = stats.bias_bps.clamp(-100_000, 100_000);
            stats.correct = stats.correct.min(stats.evaluated);
        }
        while self.stats.len() > MAX_ANALYST_FORECAST_STATS {
            let victim = self
                .stats
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    left.evaluated
                        .cmp(&right.evaluated)
                        .then_with(|| left.issued.cmp(&right.issued))
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                break;
            };
            self.stats.remove(&victim);
        }
    }
}

fn truncate(value: &mut String, max_len: usize) {
    if value.len() <= max_len {
        return;
    }
    let mut end = max_len;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn signed_hash(seed: u64, label_a: &[u8], label_b: &[u8], salt: u64, bound: i64) -> i64 {
    if bound <= 0 {
        return 0;
    }
    let mixed = splitmix64(
        seed ^ fnv1a(label_a)
            ^ fnv1a(label_b).rotate_left(23)
            ^ splitmix64(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    );
    let span = u64::try_from(bound.saturating_mul(2).saturating_add(1)).unwrap_or(1);
    i64::try_from(mixed % span.max(1)).unwrap_or(0) - bound
}

/// Read-only aggregate forecast metrics for T50/T56/T58.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForecastMetrics {
    /// Pending forecast count.
    pub pending: usize,
    /// Firms with tracked forecast statistics.
    pub tracked_firms: usize,
    /// Total issued forecast state records.
    pub total_issued: u64,
    /// Total pre-maturity updates.
    pub total_updates: u64,
    /// Total evaluated forecasts.
    pub total_evaluated: u64,
    /// Total directionally correct forecasts.
    pub total_correct: u64,
    /// Evaluated-weighted aggregate skill score in bps.
    pub aggregate_score_bps: i64,
    /// Evaluated-weighted aggregate signed bias in bps.
    pub aggregate_bias_bps: i64,
}

impl World {
    fn forecast_config(&self) -> domain::content::config::SimulationFundamentalsConfig {
        self.rules.simulation.fundamentals.clone()
    }

    fn forecasts_enabled(&self) -> bool {
        self.rules.simulation.fundamentals.enabled && self.rules.simulation.agent_models.enabled
    }

    /// Records or updates one analyst forecast for `(firm_id, sku)` at `now_ms`.
    /// Returns `None` when disabled, invalid or the pending cap is exhausted.
    #[allow(clippy::too_many_lines)]
    pub fn record_analyst_forecast(
        &mut self,
        firm_id: &str,
        sku: &str,
        now_ms: i64,
    ) -> Option<AnalystForecast> {
        if !self.forecasts_enabled() {
            return None;
        }
        let firm_id = firm_id.trim();
        let sku = sku.trim();
        if firm_id.is_empty()
            || sku.is_empty()
            || firm_id.len() > MAX_FORECAST_FIRM_ID_LEN
            || sku.len() > MAX_FORECAST_SKU_LEN
        {
            return None;
        }
        self.catalog.sku(sku)?;
        let firm = self.bots.bots.get(firm_id)?.clone();
        if !firm.is_active() {
            return None;
        }
        let inputs = self.agent_forecast_inputs(firm_id, sku)?;
        let profile = self.agent_effective_behavior_profile(firm_id)?;
        let cfg = self.forecast_config();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        let horizon_ticks = u64::from(cfg.forecast_horizon_ticks.max(1));
        let horizon_tick = tick.saturating_add(horizon_ticks);
        let error_budget = i64::try_from(cfg.forecast_error_bps)
            .unwrap_or(2_000)
            .clamp(0, 10_000);
        let base_fvm = inputs.fvm_cents.max(1);
        let anchor = inputs.fundamental_anchor_cents.max(1);
        let reference = inputs.reference_cents.max(1);
        let anchor_dev = mul_div_sat(anchor.saturating_sub(base_fvm), 10_000, base_fvm);
        let reference_dev = mul_div_sat(anchor.saturating_sub(reference), 10_000, reference);
        let value_weight = profile.value_weight_bps.clamp(0, 10_000);
        let momentum_weight = profile.momentum_weight_bps.clamp(0, 10_000);
        let model_signal = mul_div_sat(anchor_dev, value_weight, 10_000) / 2
            + mul_div_sat(reference_dev, value_weight, 10_000) / 4
            + mul_div_sat(inputs.momentum_bps, momentum_weight, 10_000) / 2
            + mul_div_sat(inputs.public_signal_bps.clamp(-2_000, 2_000), 1, 4)
            + mul_div_sat(inputs.supply_pressure_bps.clamp(-2_000, 2_000), 1, 4);
        let model_signal = model_signal.clamp(-10_000, 10_000);
        let bias_bound = (error_budget / 2).max(0);
        let bias = signed_hash(
            self.seed,
            b"forecast_bias",
            firm_id.as_bytes(),
            fnv1a(sku.as_bytes()),
            bias_bound,
        );
        let noise = signed_hash(
            self.seed,
            b"forecast_noise",
            firm_id.as_bytes(),
            tick ^ fnv1a(sku.as_bytes()).rotate_left(17),
            bias_bound,
        );
        let predicted_change_bps = model_signal
            .saturating_add(bias)
            .saturating_add(noise / 2)
            .clamp(-10_000, 10_000);
        let forecast = AnalystForecast {
            firm_id: firm_id.to_string(),
            sku: sku.to_string(),
            issued_tick: tick,
            horizon_tick,
            issued_at_ms: now_ms,
            base_fvm_cents: base_fvm,
            model_signal_bps: model_signal,
            bias_bps: bias,
            predicted_change_bps,
        };

        // Ensure stats capacity deterministically before inserting a new firm.
        if !self.forecasts.stats.contains_key(firm_id)
            && self.forecasts.stats.len() >= MAX_ANALYST_FORECAST_STATS
        {
            let victim = self
                .forecasts
                .stats
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    left.evaluated
                        .cmp(&right.evaluated)
                        .then_with(|| left.issued.cmp(&right.issued))
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            if let Some(victim) = victim {
                self.forecasts.stats.remove(&victim);
            }
        }

        if let Some(existing) = self
            .forecasts
            .pending
            .iter_mut()
            .find(|entry| entry.firm_id == firm_id && entry.sku == sku)
        {
            *existing = forecast.clone();
            self.forecasts.total_updates = self.forecasts.total_updates.saturating_add(1);
            let stats = self
                .forecasts
                .stats
                .entry(firm_id.to_string())
                .or_insert_with(|| AnalystForecastStats {
                    firm_id: firm_id.to_string(),
                    ..AnalystForecastStats::default()
                });
            stats.firm_id = firm_id.to_string();
            stats.updates = stats.updates.saturating_add(1);
            stats.last_forecast_tick = Some(tick);
            return Some(forecast);
        }

        if self.forecasts.pending.len() >= MAX_PENDING_FORECASTS {
            // Mature any due forecasts at this timestamp to free bounded slots.
            let _ = self.update_analyst_forecasts(now_ms);
            if self.forecasts.pending.len() >= MAX_PENDING_FORECASTS {
                return None;
            }
        }
        self.forecasts.pending.push(forecast.clone());
        self.forecasts.total_issued = self.forecasts.total_issued.saturating_add(1);
        let stats = self
            .forecasts
            .stats
            .entry(firm_id.to_string())
            .or_insert_with(|| AnalystForecastStats {
                firm_id: firm_id.to_string(),
                ..AnalystForecastStats::default()
            });
        stats.firm_id = firm_id.to_string();
        stats.issued = stats.issued.saturating_add(1);
        stats.last_forecast_tick = Some(tick);
        Some(forecast)
    }

    /// Evaluates every pending forecast whose horizon has matured at `now_ms`.
    /// Returns the number of forecasts evaluated. Deterministic and idempotent
    /// for a repeated timestamp.
    pub fn update_analyst_forecasts(&mut self, now_ms: i64) -> usize {
        if !self.forecasts_enabled() {
            return 0;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        let due: Vec<AnalystForecast> = self
            .forecasts
            .pending
            .iter()
            .filter(|forecast| forecast.horizon_tick <= tick)
            .cloned()
            .collect();
        if due.is_empty() {
            return 0;
        }
        let error_budget = i64::try_from(self.forecast_config().forecast_error_bps)
            .unwrap_or(2_000)
            .clamp(0, 10_000)
            .max(1);
        let evaluated: Vec<(AnalystForecast, i64)> = due
            .into_iter()
            .map(|forecast| {
                // Evaluate at the forecast's maturity tick, not at the
                // potentially later call-time FVM (no lookahead/late drift).
                let horizon_ms = i64::try_from(forecast.horizon_tick)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(tick_ms);
                let current = if self.market.skus.contains_key(&forecast.sku) {
                    // Materialized/traded (touched) SKUs have an actual market
                    // FVM stored on state; use it consistently instead of the
                    // pure baseline series. The per-tick forecast hook matures
                    // at the horizon tick, and direct delayed evaluation uses
                    // the persisted touched market state deterministically.
                    self.sku_fvm_cents(&forecast.sku).max(1)
                } else {
                    match self.derived_market_state_at_world_time(&forecast.sku, horizon_ms) {
                        Ok(state) => state.fvm_cents.max(1),
                        Err(_) => self.sku_fvm_cents(&forecast.sku).max(1),
                    }
                };
                let realized = mul_div_sat(
                    current.saturating_sub(forecast.base_fvm_cents),
                    10_000,
                    forecast.base_fvm_cents.max(1),
                )
                .clamp(-100_000, 100_000);
                (forecast, realized)
            })
            .collect();
        self.forecasts
            .pending
            .retain(|forecast| forecast.horizon_tick > tick);
        let count = evaluated.len();
        for (forecast, realized) in evaluated {
            let error = forecast.predicted_change_bps.saturating_sub(realized);
            let abs_error = error.unsigned_abs().min(u64::from(u32::MAX));
            let correct = if forecast.predicted_change_bps == 0 {
                realized == 0
            } else {
                forecast.predicted_change_bps.signum() == realized.signum()
            };
            let stats = self
                .forecasts
                .stats
                .entry(forecast.firm_id.clone())
                .or_insert_with(|| AnalystForecastStats {
                    firm_id: forecast.firm_id.clone(),
                    ..AnalystForecastStats::default()
                });
            stats.firm_id.clone_from(&forecast.firm_id);
            stats.evaluated = stats.evaluated.saturating_add(1);
            if correct {
                stats.correct = stats.correct.saturating_add(1);
            }
            stats.sum_abs_error_bps = stats.sum_abs_error_bps.saturating_add(abs_error);
            stats.sum_signed_error_bps = stats
                .sum_signed_error_bps
                .saturating_add(error.clamp(-100_000, 100_000));
            let evaluated_count = i64::try_from(stats.evaluated.max(1)).unwrap_or(i64::MAX);
            let mae = i64::try_from(stats.sum_abs_error_bps)
                .unwrap_or(i64::MAX)
                .saturating_div(evaluated_count)
                .clamp(0, 100_000);
            stats.score_bps =
                (10_000 - mul_div_sat(mae, 10_000, error_budget).clamp(0, 10_000)).clamp(0, 10_000);
            stats.bias_bps = stats
                .sum_signed_error_bps
                .saturating_div(evaluated_count)
                .clamp(-100_000, 100_000);
            stats.last_evaluated_tick = Some(tick);
            self.forecasts.total_evaluated = self.forecasts.total_evaluated.saturating_add(1);
            if correct {
                self.forecasts.total_correct = self.forecasts.total_correct.saturating_add(1);
            }
        }
        self.forecasts.clamp_caps();
        count
    }

    /// Tick hook: evaluates matured forecasts when state exists and, when
    /// `forecast_tracking_enabled` is true, issues bounded automatic forecasts
    /// for active analyst firms. Idempotent per tick index.
    pub fn on_forecasts_tick(&mut self, tick_end_ms: i64) {
        if !self.forecasts_enabled() {
            return;
        }
        let tracking = self.rules.simulation.fundamentals.forecast_tracking_enabled;
        if !tracking && self.forecasts.pending.is_empty() {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(tick_end_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.forecasts.last_tick == Some(tick) {
            return;
        }
        self.forecasts.last_tick = Some(tick);
        let _ = self.update_analyst_forecasts(tick_end_ms);
        if !tracking {
            return;
        }
        let mut analysts: Vec<(String, Vec<String>)> = self
            .bots
            .bots
            .values()
            .filter(|bot| {
                bot.is_active()
                    && (bot.archetype == "analyst"
                        || bot.is_analyst
                        || bot.id.starts_with("analyst_"))
            })
            .map(|bot| (bot.id.clone(), bot.focus_skus.clone()))
            .collect();
        analysts.sort_by(|a, b| a.0.cmp(&b.0));
        analysts.truncate(16);
        for (firm_id, focus) in analysts {
            if self.forecasts.pending.len() >= MAX_PENDING_FORECASTS {
                break;
            }
            for sku in focus.into_iter().take(2) {
                if self.forecasts.pending.len() >= MAX_PENDING_FORECASTS {
                    break;
                }
                let already_pending = self
                    .forecasts
                    .pending
                    .iter()
                    .any(|entry| entry.firm_id == firm_id && entry.sku == sku);
                if !already_pending {
                    let _ = self.record_analyst_forecast(&firm_id, &sku, tick_end_ms);
                }
            }
        }
    }

    /// Latest pending forecast for a firm/SKU, when any.
    #[must_use]
    pub fn latest_analyst_forecast(&self, firm_id: &str, sku: &str) -> Option<&AnalystForecast> {
        self.forecasts
            .pending
            .iter()
            .rev()
            .find(|forecast| forecast.firm_id == firm_id.trim() && forecast.sku == sku.trim())
    }

    /// Per-firm forecast stats read helper for T56 public display.
    #[must_use]
    pub fn analyst_forecast_stats(&self, firm_id: &str) -> Option<AnalystForecastStats> {
        self.forecasts.stats.get(firm_id.trim()).cloned()
    }

    /// Aggregate forecast metrics for T50/T56/T58.
    #[must_use]
    pub fn analyst_forecast_metrics(&self) -> ForecastMetrics {
        let mut metrics = ForecastMetrics {
            pending: self.forecasts.pending.len(),
            tracked_firms: self.forecasts.stats.len(),
            total_issued: self.forecasts.total_issued,
            total_updates: self.forecasts.total_updates,
            total_evaluated: self.forecasts.total_evaluated,
            total_correct: self.forecasts.total_correct,
            ..ForecastMetrics::default()
        };
        let mut weighted_score: i128 = 0;
        let mut weighted_bias: i128 = 0;
        let mut evaluated_total: i128 = 0;
        for stats in self.forecasts.stats.values() {
            let weight = i128::from(stats.evaluated);
            if weight == 0 {
                continue;
            }
            evaluated_total += weight;
            weighted_score += i128::from(stats.score_bps) * weight;
            weighted_bias += i128::from(stats.bias_bps) * weight;
        }
        if evaluated_total > 0 {
            metrics.aggregate_score_bps =
                i64::try_from(weighted_score / evaluated_total).unwrap_or(0);
            metrics.aggregate_bias_bps =
                i64::try_from(weighted_bias / evaluated_total).unwrap_or(0);
        }
        metrics
    }

    /// Hydrates/clamps forecast state on snapshot load. Disabled configs keep
    /// existing sparse state (clamped) so historic forecasts are not destroyed;
    /// new forecast writes remain blocked by disabled gates.
    pub(crate) fn hydrate_forecasts(&mut self) {
        self.forecasts.clamp_caps();
    }
}
