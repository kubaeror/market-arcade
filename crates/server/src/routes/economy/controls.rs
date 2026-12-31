//! Operator economy control routes: pause/resume, bounded step and population.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::json;
use tracing::info;

use crate::dto::{
    PauseEconomyRequest, PauseEconomyResponse, PopulationControlRequest, PopulationControlResponse,
    StepEconomyRequest, StepEconomyResponse,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::state::{AppState, now_ms};

use super::MAX_OPERATOR_STEP_TICKS;

const POPULATION_WARNING: &str = "Seed initializes configured T28a population bands only once; to wipe and reseed an existing world use POST /api/operator/world/reset with confirm RESET (destructive full reset).";

/// `POST /api/operator/economy/pause` — operator pause/resume with typed
/// confirmation and idempotency. Paused worlds stop wall-clock tick advance,
/// offline catch-up and idle timeout while reads remain safe.
///
/// # Errors
///
/// Returns confirmation, conflict, persistence or validation API errors.
#[allow(clippy::too_many_lines)]
pub async fn pause(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PauseEconomyRequest>,
) -> Result<Response, ApiError> {
    let expected = if request.paused { "PAUSE" } else { "RESUME" };
    if request.confirm != expected {
        return Err(ApiError::bad_request(
            "confirmation_required",
            format!("Body must include {{\"confirm\":\"{expected}\"}}"),
        ));
    }
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let paused = request.paused;
    let commit = state
        .commit_idempotent_mutation(
            "operator",
            "operator.economy.pause",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                if world.catchup_in_progress() {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "catching_up",
                        "Cannot change economy pause while catch-up is in progress",
                    ));
                }
                let changed = world.operator_paused != paused;
                let now = now_ms();
                world.operator_paused = paused;
                world.last_clock_real_ms = world.last_clock_real_ms.max(now);
                if let Some(session) = world.active_session.as_mut() {
                    session.last_heartbeat_ms = now;
                }
                world.revision = world.revision.saturating_add(1);
                Ok((paused, changed))
            },
            |(paused, changed), revision, world_time_ms| {
                response_value(&PauseEconomyResponse {
                    revision,
                    world_time_ms,
                    paused,
                    changed,
                })
            },
        )
        .await?;
    let replayed = commit.replayed;
    let revision = commit.revision;
    let world_time_ms = commit.world_time_ms;
    let changed = commit.body["changed"].as_bool().unwrap_or(false);
    if !replayed {
        info!(
            paused,
            changed, revision, "operator economy pause control applied"
        );
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "world_time_ms": world_time_ms,
            "reason": "operator_economy_pause",
            "paused": paused,
            "changed": changed,
        }));
    }
    Ok(into_http_response(commit))
}

/// `POST /api/operator/economy/step` — bounded manual tick step while paused.
///
/// # Errors
///
/// Returns confirmation, validation, paused-required, catch-up, persistence
/// or validation API errors.
pub async fn step(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<StepEconomyRequest>,
) -> Result<Response, ApiError> {
    if request.confirm != "STEP" {
        return Err(ApiError::bad_request(
            "confirmation_required",
            "Body must include {\"confirm\":\"STEP\"}",
        ));
    }
    if request.ticks == 0 || request.ticks > MAX_OPERATOR_STEP_TICKS {
        return Err(ApiError::bad_request(
            "invalid_ticks",
            format!("ticks must be between 1 and {MAX_OPERATOR_STEP_TICKS}"),
        ));
    }
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let ticks = request.ticks;
    let tick_stats: Arc<std::sync::Mutex<Option<(std::time::Duration, u64)>>> =
        Arc::new(std::sync::Mutex::new(None));
    let tick_stats_apply = Arc::clone(&tick_stats);
    let commit = state
        .commit_idempotent_mutation(
            "operator",
            "operator.economy.step",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                if world.catchup_in_progress() {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "catching_up",
                        "Cannot step ticks while catch-up is in progress",
                    ));
                }
                if !world.operator_paused {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "paused_required",
                        "Pause the world before stepping ticks",
                    ));
                }
                let now = now_ms();
                let tick_start = Instant::now();
                let summary = world.advance_ticks(ticks);
                let tick_elapsed = tick_start.elapsed();
                *tick_stats_apply
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    Some((tick_elapsed, summary.ticks));
                world.last_clock_real_ms = world.last_clock_real_ms.max(now);
                if let Some(session) = world.active_session.as_mut() {
                    session.last_heartbeat_ms = now;
                }
                Ok((summary.ticks, world.ticks_processed, world.operator_paused))
            },
            |(advanced, ticks_processed, paused), revision, world_time_ms| {
                response_value(&StepEconomyResponse {
                    revision,
                    world_time_ms,
                    ticks: advanced,
                    ticks_processed,
                    paused,
                })
            },
        )
        .await?;
    if !commit.replayed {
        if let Some((elapsed, advanced)) = tick_stats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            state
                .observability
                .metrics()
                .record_tick_latency(elapsed, advanced);
        }
        let advanced = commit.body["ticks"].as_u64().unwrap_or(0);
        info!(
            ticks = advanced,
            revision = commit.revision,
            "operator economy step control applied"
        );
        state.broadcast(json!({
            "type": "tick",
            "revision": commit.revision,
            "world_time_ms": commit.world_time_ms,
            "ticks": advanced,
            "reason": "operator_economy_step",
            "paused": true,
        }));
    }
    Ok(into_http_response(commit))
}

#[derive(Debug)]
struct PopulationOutcome {
    mode: String,
    stress: bool,
    before: usize,
    after: usize,
    by_archetype: BTreeMap<String, usize>,
}

/// `POST /api/operator/economy/population` — T28a-bounded seed/scale control.
///
/// # Errors
///
/// Returns confirmation, validation, population-state, catch-up, persistence
/// or validation API errors.
#[allow(clippy::too_many_lines)]
pub async fn population(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PopulationControlRequest>,
) -> Result<Response, ApiError> {
    let mode = request.mode.trim().to_ascii_lowercase();
    let expected = match mode.as_str() {
        "seed" => "SEED",
        "scale" => "SCALE",
        _ => {
            return Err(ApiError::bad_request(
                "invalid_request",
                "mode must be `seed` or `scale`",
            ));
        }
    };
    if request.confirm != expected {
        return Err(ApiError::bad_request(
            "confirmation_required",
            format!("Body must include {{\"confirm\":\"{expected}\"}}"),
        ));
    }
    if mode == "scale" && request.stress {
        return Err(ApiError::bad_request(
            "invalid_request",
            "stress scaling is only supported for seed mode",
        ));
    }
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let stress = request.stress;
    let commit = state
        .commit_idempotent_mutation(
            "operator",
            "operator.economy.population",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                if world.catchup_in_progress() {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "catching_up",
                        "Cannot change population while catch-up is in progress",
                    ));
                }
                let pop = &world.rules.simulation.population;
                if !pop.enabled {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "population_disabled",
                        "simulation.population.enabled is false for this world",
                    ));
                }
                if mode == "seed" && world.bots.initialized {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "population_already_initialized",
                        "Agent population is already initialized; use scale or guarded world reset",
                    ));
                }
                if mode == "scale" && !world.bots.initialized {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "population_not_initialized",
                        "Seed the agent population before scaling it",
                    ));
                }
                engine::sim::bots::try_population_targets(pop, mode == "seed" && stress).map_err(
                    |err| {
                        ApiError::bad_request(
                            "invalid_request",
                            format!("population configuration is invalid: {err}"),
                        )
                    },
                )?;
                let before = world.active_agent_count();
                let now = now_ms();
                if mode == "seed" {
                    if !world.initialize_agent_population(now, stress) {
                        return Err(ApiError::new(
                            StatusCode::CONFLICT,
                            "population_already_initialized",
                            "Agent population could not be seeded in its current state",
                        ));
                    }
                } else {
                    let _ = world.replenish_population(now);
                }
                world.revision = world.revision.saturating_add(1);
                let after = world.active_agent_count();
                Ok(PopulationOutcome {
                    mode: mode.clone(),
                    stress,
                    before,
                    after,
                    by_archetype: world.active_agent_band_counts(),
                })
            },
            |outcome, revision, world_time_ms| {
                response_value(&PopulationControlResponse {
                    revision,
                    world_time_ms,
                    mode: outcome.mode,
                    stress: outcome.stress,
                    active_agents_before: outcome.before,
                    active_agents_after: outcome.after,
                    active_delta: outcome.after.saturating_sub(outcome.before),
                    by_archetype: outcome.by_archetype,
                    warning: POPULATION_WARNING.to_string(),
                })
            },
        )
        .await?;
    if !commit.replayed {
        let delta = commit.body["active_delta"].as_u64().unwrap_or(0);
        info!(
            mode = %request.mode,
            stress,
            active_delta = delta,
            revision = commit.revision,
            "operator economy population control applied"
        );
        state.broadcast(json!({
            "type": "revision",
            "revision": commit.revision,
            "world_time_ms": commit.world_time_ms,
            "reason": "operator_economy_population",
            "mode": request.mode,
            "active_delta": delta,
        }));
    }
    Ok(into_http_response(commit))
}
