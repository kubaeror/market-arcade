//! Rivals, Rivalry Ledger, challenges and rival inbox routes (Task 9).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
};
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/rivals", get(list_rivals))
        .route("/rivals/{firm_id}", get(rival_profile))
        .route(
            "/rivals/{firm_id}/challenges",
            post(offer_challenge_by_rival),
        )
        .route("/challenges", get(list_challenges))
        .route("/challenges/offer", post(offer_challenge))
        .route("/challenges/{id}/accept", post(accept_challenge))
        .route("/challenges/{id}/decline", post(decline_challenge))
        .route("/challenges/{id}/claim", post(claim_challenge))
}

#[derive(Debug, Deserialize)]
pub struct OfferChallengeBody {
    pub rival_id: String,
    pub template_id: String,
}

#[derive(Debug, Deserialize)]
pub struct RivalOfferBody {
    pub template_id: String,
}

async fn list_rivals(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let view = world.rivals_view(viewer.as_deref(), world.world_time_ms);
    let mut value = serde_json::to_value(view).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.insert("revision".to_string(), json!(world.revision));
        object.insert("world_time_ms".to_string(), json!(world.world_time_ms));
    }
    Json(value)
}

async fn rival_profile(
    State(state): State<AppState>,
    Path(firm_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let world = state.world.lock().await;
    let view = world
        .rival_profile_view(&firm_id, world.world_time_ms)
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::NOT_FOUND,
                "rival_not_found",
                format!("Unknown rival `{firm_id}`"),
            )
        })?;
    let mut value = serde_json::to_value(view).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.insert("revision".to_string(), json!(world.revision));
        object.insert("world_time_ms".to_string(), json!(world.world_time_ms));
    }
    Ok(Json(value))
}

async fn list_challenges(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let view = world.rivals_view(viewer.as_deref(), world.world_time_ms);
    Json(json!({
        "items": view.challenges,
        "templates": view.templates,
        "inbox": view.inbox,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}

async fn offer_challenge(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<OfferChallengeBody>,
) -> Result<Json<Value>, ApiError> {
    create_offer(state, headers, body.rival_id, body.template_id).await
}

async fn offer_challenge_by_rival(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(firm_id): Path<String>,
    ApiJson(body): ApiJson<RivalOfferBody>,
) -> Result<Json<Value>, ApiError> {
    create_offer(state, headers, firm_id, body.template_id).await
}

async fn create_offer(
    state: AppState,
    headers: HeaderMap,
    rival_id: String,
    template_id: String,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let progress = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let wt = world.world_time_ms;
        world.ensure_rivals_for_profile(&owner, wt);
        let challenge = world
            .offer_rival_challenge(&owner, &rival_id, &template_id, now)
            .map_err(ApiError::from)?;
        world.challenge_progress_view(&challenge, now)
    };
    let (revision, world_time_ms) =
        persist_and_broadcast(&state, "rival_challenge_offered").await?;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "challenge": progress,
    })))
}

async fn accept_challenge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let outcome = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let before = world.revision;
        let result = world.accept_rival_challenge(&owner, &id, now);
        let progress = result
            .as_ref()
            .ok()
            .map(|challenge| world.challenge_progress_view(challenge, now));
        let mutated = world.revision != before;
        (result, progress, mutated)
    };
    let progress = match outcome.0 {
        Ok(_) => outcome.1.ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "challenge progress unavailable",
            )
        })?,
        Err(err) => {
            if outcome.2 {
                let _ = persist_and_broadcast(&state, "rival_challenge_expired").await?;
            }
            return Err(ApiError::from(err));
        }
    };
    let (revision, world_time_ms) =
        persist_and_broadcast(&state, "rival_challenge_accepted").await?;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "challenge": progress,
    })))
}

async fn decline_challenge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let progress = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let challenge = world
            .decline_rival_challenge(&owner, &id, now)
            .map_err(ApiError::from)?;
        world.challenge_progress_view(&challenge, now)
    };
    let (revision, world_time_ms) =
        persist_and_broadcast(&state, "rival_challenge_declined").await?;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "challenge": progress,
    })))
}

async fn claim_challenge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let outcome = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let before = world.revision;
        let result = world.claim_rival_challenge(&owner, &id, now);
        let progress = result
            .as_ref()
            .ok()
            .map(|challenge| world.challenge_progress_view(challenge, now));
        let titles = world
            .profile(&owner)
            .map(|profile| profile.titles.clone())
            .unwrap_or_default();
        let mutated = world.revision != before;
        (result, progress, titles, mutated)
    };
    let progress = match outcome.0 {
        Ok(_) => outcome.1.ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "challenge progress unavailable",
            )
        })?,
        Err(err) => {
            if outcome.3 {
                let _ = persist_and_broadcast(&state, "rival_challenge_expired").await?;
            }
            return Err(ApiError::from(err));
        }
    };
    let titles = outcome.2;
    let (revision, world_time_ms) =
        persist_and_broadcast(&state, "rival_challenge_claimed").await?;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "challenge": progress,
        "titles": titles,
    })))
}

async fn persist_and_broadcast(state: &AppState, reason: &str) -> Result<(u64, i64), ApiError> {
    state.persist_world().await?;
    let world = state.world.lock().await;
    broadcast_market_revision(state, &world, reason);
    Ok((world.revision, world.world_time_ms))
}
