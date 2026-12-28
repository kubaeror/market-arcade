//! Config-gated operator scenario runner and telemetry export routes (T52).
//!
//! Routes are only mounted when `simulation.scenario.enabled` is true (and
//! telemetry export additionally when `simulation.telemetry.enabled` is true),
//! so default API/state is unchanged. Both handlers are pure: they build
//! isolated in-memory worlds and never lock/mutate/persist the live world.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use engine::scenario::{
    ScenarioBatch, ScenarioError, TELEMETRY_FORMAT_VERSION, TELEMETRY_REDACTION, run_scenarios,
};
use serde_json::Value;

use crate::dto::{ScenarioRunResponse, TelemetryExportResponse};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::AppState;

/// Operator scenario-run sub-router (paths relative to `/api`).
pub fn scenario_router() -> Router<AppState> {
    Router::new().route("/operator/economy/scenarios/run", post(run))
}

/// Operator telemetry-export sub-router (paths relative to `/api`).
pub fn telemetry_router() -> Router<AppState> {
    Router::new().route("/operator/economy/telemetry/export", post(export_telemetry))
}

fn scenario_error(err: ScenarioError) -> ApiError {
    match err {
        ScenarioError::Disabled => ApiError::new(
            StatusCode::CONFLICT,
            "scenario_disabled",
            "simulation.scenario.enabled is false for this server",
        ),
        ScenarioError::TelemetryDisabled => ApiError::new(
            StatusCode::CONFLICT,
            "telemetry_disabled",
            "simulation.telemetry.enabled is false for this server",
        ),
        ScenarioError::InvalidScenario(message) => {
            ApiError::bad_request("invalid_scenario", message)
        }
        ScenarioError::LimitExceeded(message) => {
            ApiError::new(StatusCode::BAD_REQUEST, "scenario_limit_exceeded", message)
        }
        ScenarioError::TelemetryExportTooLarge => ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "telemetry_export_too_large",
            "Telemetry export exceeds the bounded byte cap",
        ),
        ScenarioError::World(_) | ScenarioError::Serialization(_) => ApiError::internal(err),
    }
}

/// `POST /api/operator/economy/scenarios/run` — validate and execute one or
/// more deterministic isolated scenario worlds. Never mutates live state or
/// persistence; disabled unless `simulation.scenario.enabled` is true.
///
/// # Errors
///
/// Returns structured disabled, validation, limit or internal API errors.
pub async fn run(
    State(state): State<AppState>,
    ApiJson(payload): ApiJson<Value>,
) -> Result<Json<ScenarioRunResponse>, ApiError> {
    if !state.config.simulation.scenario.enabled {
        return Err(scenario_error(ScenarioError::Disabled));
    }
    let batch: ScenarioBatch = serde_json::from_value(payload).map_err(|err| {
        scenario_error(ScenarioError::InvalidScenario(format!(
            "malformed scenario payload: {err}"
        )))
    })?;
    let mut results =
        run_scenarios(&state.catalog, &state.content, &batch.scenarios).map_err(scenario_error)?;
    // Scenario run responses expose deterministic metrics only; telemetry is
    // available through the dedicated capped/redacted export route.
    for result in &mut results {
        result.telemetry = None;
    }
    Ok(Json(ScenarioRunResponse {
        count: results.len(),
        redaction: TELEMETRY_REDACTION,
        live_world_untouched: true,
        results,
    }))
}

/// `POST /api/operator/economy/telemetry/export` — run isolated scenarios and
/// return capped, redacted, deterministically ordered JSON telemetry exports.
/// Disabled unless both `simulation.scenario.enabled` and
/// `simulation.telemetry.enabled` are true.
///
/// # Errors
///
/// Returns structured disabled, validation, limit or internal API errors.
pub async fn export_telemetry(
    State(state): State<AppState>,
    ApiJson(payload): ApiJson<Value>,
) -> Result<Json<TelemetryExportResponse>, ApiError> {
    if !state.config.simulation.telemetry.enabled {
        return Err(scenario_error(ScenarioError::TelemetryDisabled));
    }
    let batch: ScenarioBatch = serde_json::from_value(payload).map_err(|err| {
        scenario_error(ScenarioError::InvalidScenario(format!(
            "malformed scenario payload: {err}"
        )))
    })?;
    let mut results =
        run_scenarios(&state.catalog, &state.content, &batch.scenarios).map_err(scenario_error)?;
    let mut exports = Vec::with_capacity(results.len());
    for result in &mut results {
        let telemetry = result
            .telemetry
            .take()
            .ok_or_else(|| scenario_error(ScenarioError::TelemetryDisabled))?;
        let bounded = telemetry.to_json_string_bounded().map_err(scenario_error)?;
        let value: Value = serde_json::from_str(&bounded).map_err(ApiError::internal)?;
        exports.push(value);
    }
    Ok(Json(TelemetryExportResponse {
        count: exports.len(),
        format_version: TELEMETRY_FORMAT_VERSION,
        redaction: TELEMETRY_REDACTION,
        exports,
    }))
}
