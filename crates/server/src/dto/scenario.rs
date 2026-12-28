//! Config-gated scenario runner and telemetry export DTOs (Task T52).

use engine::scenario::ScenarioRunResult;
use serde::Serialize;
use serde_json::Value;

/// Response for `POST /api/operator/economy/scenarios/run`.
#[derive(Debug, Clone, Serialize)]
pub struct ScenarioRunResponse {
    /// Number of isolated scenario worlds executed.
    pub count: usize,
    /// Aggregate-only redaction marker (no profile/session/secret data).
    pub redaction: &'static str,
    /// Always true: the live production world is never mutated by scenarios.
    pub live_world_untouched: bool,
    /// Deterministic per-scenario metrics in request order.
    pub results: Vec<ScenarioRunResult>,
}

/// Response for `POST /api/operator/economy/telemetry/export`.
#[derive(Debug, Clone, Serialize)]
pub struct TelemetryExportResponse {
    /// Number of per-scenario telemetry exports.
    pub count: usize,
    /// Telemetry export format version.
    pub format_version: u16,
    /// Fixed aggregate/no-PII redaction marker.
    pub redaction: &'static str,
    /// Bounded per-scenario telemetry documents (fixed ordering).
    pub exports: Vec<Value>,
}
