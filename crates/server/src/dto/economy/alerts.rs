//! Operator economy alert DTOs.

use serde::Serialize;

/// Static/config alert thresholds embedded in the metrics response.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAlertThresholds {
    /// Conservation residual must be zero.
    pub conservation_residual_cents: i64,
    /// Wealth Gini warning threshold in bps.
    pub gini_bps_warn: i64,
    /// Snapshot stored size warning threshold in bytes.
    pub snapshot_stored_bytes_warn: u64,
    /// Scheduler starvation ratio warning threshold in bps.
    pub scheduler_starvation_bps_warn: i64,
    /// Minimum scheduler actions before ratio alerts evaluate.
    pub scheduler_min_actions: u64,
    /// Regime average spread warning threshold in bps.
    pub avg_spread_bps_warn: i64,
    /// Deadline skip count warning threshold.
    pub deadline_skips_warn: u64,
    /// Cumulative save failure count warning threshold.
    pub save_failure_total_warn: u64,
}

/// One deterministic operator alert.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAlert {
    /// Stable alert code.
    pub code: &'static str,
    /// `critical` or `warning`.
    pub severity: &'static str,
    /// Metric identifier.
    pub metric: &'static str,
    /// Observed integer value.
    pub observed: i64,
    /// Threshold integer value.
    pub threshold: i64,
    /// Human-readable description (no PII).
    pub message: &'static str,
}

/// Alert thresholds and active alerts.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAlertsMetrics {
    /// Configured constant thresholds.
    pub thresholds: EconomyAlertThresholds,
    /// Active alerts sorted by code.
    pub items: Vec<EconomyAlert>,
}
