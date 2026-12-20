//! Task 10 office/HQ routes: owner office, layout update, guestbook refresh,
//! visits and public office view. Cosmetic only (zero economic effects).

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post, put};
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
    verified_read_owner,
};
use crate::state::{AppState, now_ms};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/office", get(get_office))
        .route("/office/layout", put(put_layout))
        .route("/office/public/{profile_id}", get(public_office))
        .route("/office/refresh-guestbook", post(refresh_guestbook))
        .route("/office/visit", post(visit_office))
}

async fn get_office(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let owner = match viewer {
        Some(id) => id,
        None => verified_read_owner(&world, &claims)?,
    };
    let view = world.office_view(&owner).map_err(ApiError::from)?;
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "office": view,
    })))
}

async fn put_layout(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<engine::office::OfficeLayoutRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (view, layout, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let layout = world
            .update_office_layout(&owner, &request, now)
            .map_err(ApiError::from)?;
        let view = world.office_view(&owner).map_err(ApiError::from)?;
        (view, layout, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "office_layout_updated");
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "layout": layout,
        "office": view,
    })))
}

async fn public_office(
    State(state): State<AppState>,
    Path(profile_id): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::office::OfficePublicView>>, ApiError> {
    let world = state.world.lock().await;
    let view = world
        .office_public_view(&profile_id)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    }))
}

async fn refresh_guestbook(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (notes, view, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let notes = world
            .refresh_office_guestbook(&owner, now)
            .map_err(ApiError::from)?;
        let view = world.office_view(&owner).map_err(ApiError::from)?;
        (notes, view, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "office_guestbook_refreshed");
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "new_notes": notes,
        "office": view,
    })))
}

async fn visit_office(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<Value>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let target = body
        .get("profile_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("invalid_request", "profile_id is required"))?
        .to_string();
    let now = now_ms();
    let (visits, view, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let visitor = verified_owner(&mut world, &claims)?;
        let visits = world
            .visit_office(&visitor, &target, now)
            .map_err(ApiError::from)?;
        let view = world.office_public_view(&target).map_err(ApiError::from)?;
        (visits, view, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "office_visited");
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "visits": visits,
        "office": view,
    })))
}
