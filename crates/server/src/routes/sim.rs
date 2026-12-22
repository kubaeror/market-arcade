//! Simulation read routes: Offline Report read/ack, regime/float read hooks.

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/offline-report", get(get_offline_report))
        .route("/offline-report/ack", post(ack_offline_report))
        .route("/regime", get(get_regime))
        .route("/float/{sku}", get(get_float))
}

async fn get_offline_report(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let report = world.latest_offline_report(&owner);
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "report": report,
    })))
}

async fn ack_offline_report(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let noop = {
        let world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        if world.latest_offline_report(&owner).is_none() {
            Some((world.revision, world.world_time_ms))
        } else {
            None
        }
    };
    if let Some((revision, world_time_ms)) = noop {
        {
            let world = state.world.lock().await;
            broadcast_market_revision(&state, &world, "offline_report_acked");
        }
        return Ok(Json(json!({
            "revision": revision,
            "world_time_ms": world_time_ms,
            "report": null,
        })));
    }
    let ((report, _changed), revision, world_time_ms) = state
        .commit_mutation_if(|world| {
            let owner = verified_owner(world, &claims)?;
            let report = world.ack_offline_report(&owner);
            let changed = report.is_some();
            Ok(((report, changed), changed))
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "offline_report_acked");
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "report": report,
    })))
}

async fn get_regime(State(state): State<AppState>) -> Json<Value> {
    let world = state.world.lock().await;
    Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "regime": world.bots.regime,
        "index_history": world.bots.index_history,
        "whale_alerts": world.bots.whale_alerts,
        "bots": {
            "initialized": world.bots.initialized,
            "difficulty": world.bots.difficulty,
            "active_count": world.bots.active_count(),
            "total_actions": world.bots.total_actions,
            "total_bankruptcies": world.bots.total_bankruptcies,
        },
    }))
}

async fn get_float(
    State(state): State<AppState>,
    Path(sku): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let world = state.world.lock().await;
    if world.catalog.sku(&sku).is_none() {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "sku_not_found",
            "Unknown SKU",
        ));
    }
    let estimate = world.sim_float_estimate(&sku);
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "float": estimate,
    })))
}
