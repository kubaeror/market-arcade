//! Profile-scoped trade journal annotation routes: tags, notes and thesis
//! persisted per profile. Purely cosmetic annotations — no economic rules.

use std::collections::BTreeMap;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, put};
use engine::trade_journal::TradeJournalNoteRequest;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::routes::pagination::paginate_query;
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
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world.trade_journal_notes(&owner);
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "profile_id": owner,
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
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
    let noop = {
        let world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        world
            .preview_trade_journal_upsert(&owner, &entry_id, &request, now)
            .map_err(ApiError::from)?
            .map(|annotation| (annotation, world.revision, world.world_time_ms))
    };
    if let Some((annotation, revision, world_time_ms)) = noop {
        return Ok(Json(json!({
            "revision": revision,
            "world_time_ms": world_time_ms,
            "note": annotation,
        })));
    }
    let ((annotation, changed), revision, world_time_ms) = state
        .commit_mutation_if(|world| {
            let owner = verified_owner(world, &claims)?;
            let before = world.revision;
            let annotation = world
                .upsert_trade_journal_note(&owner, &entry_id, &request, now)
                .map_err(ApiError::from)?;
            let changed = world.revision != before;
            Ok(((annotation, changed), changed))
        })
        .await?;
    if changed {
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
    let noop = {
        let world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        if world
            .preview_trade_journal_remove(&owner, &entry_id)
            .map_err(ApiError::from)?
        {
            None
        } else {
            Some((world.revision, world.world_time_ms))
        }
    };
    if let Some((revision, world_time_ms)) = noop {
        return Ok(Json(json!({
            "revision": revision,
            "world_time_ms": world_time_ms,
            "entry_id": entry_id,
            "removed": false,
        })));
    }
    let ((removed, _changed), revision, world_time_ms) = state
        .commit_mutation_if(|world| {
            let owner = verified_owner(world, &claims)?;
            let before = world.revision;
            let removed = world
                .remove_trade_journal_note(&owner, &entry_id)
                .map_err(ApiError::from)?;
            let changed = world.revision != before;
            Ok(((removed, changed), changed))
        })
        .await?;
    if removed {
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
