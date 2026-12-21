//! Profile-scoped trade journal annotation routes: tags, notes and thesis
//! persisted per profile. Purely cosmetic annotations — no economic rules.

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, put};
use engine::trade_journal::TradeJournalNoteRequest;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::{AppState, now_ms};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/trade-journal", get(list_notes))
        .route(
            "/trade-journal/{entry_id}",
            put(put_note).delete(delete_note),
        )
}

async fn list_notes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world.trade_journal_notes(&owner);
    let total = items.len();
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "profile_id": owner,
        "items": items,
        "total": total,
    })))
}

async fn put_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(entry_id): Path<String>,
    ApiJson(request): ApiJson<TradeJournalNoteRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (annotation, revision, world_time_ms, changed) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let before = world.revision;
        let annotation = world
            .upsert_trade_journal_note(&owner, &entry_id, &request, now)
            .map_err(ApiError::from)?;
        (
            annotation,
            world.revision,
            world.world_time_ms,
            world.revision != before,
        )
    };
    if changed {
        state.persist_world().await?;
        broadcast_change(&state, "trade_journal_updated").await;
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "note": annotation,
    })))
}

async fn delete_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(entry_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (removed, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let removed = world
            .remove_trade_journal_note(&owner, &entry_id)
            .map_err(ApiError::from)?;
        (removed, world.revision, world.world_time_ms)
    };
    if removed {
        state.persist_world().await?;
        broadcast_change(&state, "trade_journal_removed").await;
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "entry_id": entry_id,
        "removed": removed,
    })))
}

async fn broadcast_change(state: &AppState, reason: &str) {
    let world = state.world.lock().await;
    broadcast_market_revision(state, &world, reason);
}
