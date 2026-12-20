//! Trader league, leaderboard and season routes (Task 9).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
};
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/league", get(get_league))
        .route("/league/join", post(join_league))
        .route("/league/leave", post(leave_league))
        .route("/leaderboard", get(leaderboard))
}

async fn get_league(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<RevisionEnvelope<engine::world_events::leagues::LeagueView>> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let view = world.league_view(viewer.as_deref(), world.world_time_ms);
    Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    })
}

async fn join_league(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let view = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let _membership = world.join_league(&owner, now).map_err(ApiError::from)?;
        let view = world.league_view(Some(&owner), world.world_time_ms);
        view.membership.clone()
    };
    state.persist_world().await?;
    let (revision, world_time_ms) = {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "league_joined");
        (world.revision, world.world_time_ms)
    };
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "joined": true,
        "membership": view,
    })))
}

async fn leave_league(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let membership = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        world.leave_league(&owner, now).map_err(ApiError::from)?
    };
    state.persist_world().await?;
    let (revision, world_time_ms) = {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "league_left");
        (world.revision, world.world_time_ms)
    };
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "left": true,
        "membership": membership,
    })))
}

async fn leaderboard(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<RevisionEnvelope<engine::world_events::leagues::LeaderboardResponse>>, ApiError> {
    let filter = query
        .get("type")
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    if let Some(filter) = &filter
        && !matches!(filter.as_str(), "all" | "profiles" | "bots")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "type must be all, profiles or bots",
        ));
    }
    let participant_type = filter.as_deref().filter(|value| *value != "all");
    let division = query
        .get("division")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let world = state.world.lock().await;
    let response = world.leaderboard(participant_type, division.as_deref());
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: response,
    }))
}
