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
    let (progress, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let wt = world.world_time_ms;
            world.ensure_rivals_for_profile(&owner, wt);
            let challenge = world
                .offer_rival_challenge(&owner, &rival_id, &template_id, now)
                .map_err(ApiError::from)?;
            Ok(world.challenge_progress_view(&challenge, now))
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "rival_challenge_offered");
    }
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
    let (outcome, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let before = world.revision;
            match world.accept_rival_challenge(&owner, &id, now) {
                Ok(challenge) => Ok(Ok(world.challenge_progress_view(&challenge, now))),
                Err(err) if world.revision != before => Ok(Err(err)),
                Err(err) => Err(err.into()),
            }
        })
        .await?;
    let progress = match outcome {
        Ok(progress) => {
            let world = state.world.lock().await;
            broadcast_market_revision(&state, &world, "rival_challenge_accepted");
            progress
        }
        Err(err) => {
            let world = state.world.lock().await;
            broadcast_market_revision(&state, &world, "rival_challenge_expired");
            return Err(ApiError::from(err));
        }
    };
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
    let (progress, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let challenge = world
                .decline_rival_challenge(&owner, &id, now)
                .map_err(ApiError::from)?;
            Ok(world.challenge_progress_view(&challenge, now))
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "rival_challenge_declined");
    }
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
    let (outcome, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let before = world.revision;
            match world.claim_rival_challenge(&owner, &id, now) {
                Ok(challenge) => {
                    let progress = world.challenge_progress_view(&challenge, now);
                    let titles = world
                        .profile(&owner)
                        .map(|profile| profile.titles.clone())
                        .unwrap_or_default();
                    Ok(Ok((progress, titles)))
                }
                Err(err) if world.revision != before => Ok(Err(err)),
                Err(err) => Err(err.into()),
            }
        })
        .await?;
    let (progress, titles) = match outcome {
        Ok(values) => {
            let world = state.world.lock().await;
            broadcast_market_revision(&state, &world, "rival_challenge_claimed");
            values
        }
        Err(err) => {
            let world = state.world.lock().await;
            broadcast_market_revision(&state, &world, "rival_challenge_expired");
            return Err(ApiError::from(err));
        }
    };
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "challenge": progress,
        "titles": titles,
    })))
}
