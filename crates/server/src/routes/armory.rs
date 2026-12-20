//! Task 8 Armory routes: rotation, status, offers, passes, challenges,
//! history, pass purchase and offer redemption.

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use engine::progression::armory::{
    ArmoryHistoryView, ArmoryPassesView, ArmoryRedeemResult, ArmoryRotationView, ArmoryStatusView,
};
use engine::progression::quests::QuestView;
use engine::progression::state::ArmoryPass;
use serde::Serialize;
use serde_json::json;

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
};
use crate::state::AppState;

/// Armory sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/armory", get(status))
        .route("/armory/rotation", get(rotation))
        .route("/armory/offers", get(offers))
        .route("/armory/passes", get(passes).post(buy_pass))
        .route("/armory/challenges", get(challenges))
        .route("/armory/history", get(history))
        .route("/armory/offers/{id}/redeem", post(redeem))
}

#[derive(Debug, Clone, Serialize)]
pub struct BuyPassResult {
    pub pass: ArmoryPass,
    pub passes: ArmoryPassesView,
    pub credits: i64,
}

fn viewer_or_empty(state: &AppState, headers: &HeaderMap, world: &engine::World) -> String {
    optional_viewer(state, headers, world).unwrap_or_default()
}

async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<RevisionEnvelope<ArmoryStatusView>> {
    let world = state.world.lock().await;
    let viewer = viewer_or_empty(&state, &headers, &world);
    let view = world.armory_status_view(&viewer);
    Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    })
}

async fn rotation(State(state): State<AppState>) -> Json<RevisionEnvelope<ArmoryRotationView>> {
    let world = state.world.lock().await;
    let view = world.armory_rotation_view();
    Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    })
}

async fn offers(State(state): State<AppState>, headers: HeaderMap) -> Json<serde_json::Value> {
    let world = state.world.lock().await;
    let viewer = viewer_or_empty(&state, &headers, &world);
    let items = world.armory_offer_views(&viewer);
    let rotation = world.armory_rotation_view();
    Json(json!({
        "items": items,
        "total": items.len(),
        "rotation": rotation,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}

async fn passes(State(state): State<AppState>, headers: HeaderMap) -> Json<serde_json::Value> {
    let world = state.world.lock().await;
    let viewer = viewer_or_empty(&state, &headers, &world);
    let items = world.armory_passes_view(&viewer);
    let credits = world
        .player_progression(&viewer)
        .map_or(0, |progression| progression.armory.credits);
    Json(json!({
        "passes": items,
        "credits": credits,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}

async fn challenges(State(state): State<AppState>, headers: HeaderMap) -> Json<serde_json::Value> {
    let world = state.world.lock().await;
    let viewer = viewer_or_empty(&state, &headers, &world);
    let items: Vec<QuestView> = if viewer.is_empty() {
        Vec::new()
    } else {
        world
            .quest_views(&viewer)
            .into_iter()
            .filter(|quest| quest.category == "armory")
            .collect()
    };
    let rotation = world.armory_rotation_view();
    Json(json!({
        "items": items,
        "total": items.len(),
        "rotation": rotation,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}

async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<RevisionEnvelope<ArmoryHistoryView>> {
    let world = state.world.lock().await;
    let viewer = viewer_or_empty(&state, &headers, &world);
    let view = world.armory_history_view(&viewer);
    Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    })
}

async fn buy_pass(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<RevisionEnvelope<BuyPassResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        let pass = engine::progression::armory::buy_armory_pass(&mut world, &owner, now)
            .map_err(ApiError::from)?;
        let passes = world.armory_passes_view(&owner);
        let credits = world
            .player_progression(&owner)
            .map_or(0, |progression| progression.armory.credits);
        (
            BuyPassResult {
                pass,
                passes,
                credits,
            },
            world.revision,
            world.world_time_ms,
        )
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "armory_pass_bought");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn redeem(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<ArmoryRedeemResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        let result = engine::progression::armory::redeem_armory_offer(&mut world, &owner, &id, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "armory_redeemed");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}
