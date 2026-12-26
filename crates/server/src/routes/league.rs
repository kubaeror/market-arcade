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
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let _membership = world.join_league(&owner, now).map_err(ApiError::from)?;
            let view = world.league_view(Some(&owner), world.world_time_ms);
            Ok(view.membership.clone())
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "league_joined");
    }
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
    let (membership, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world.leave_league(&owner, now).map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "league_left");
    }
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
) -> Result<Json<serde_json::Value>, ApiError> {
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
    let limit = match crate::routes::market::query_u64(&query, "limit")? {
        Some(0) => {
            return Err(ApiError::bad_request(
                "invalid_request",
                "limit must be within 1..=200",
            ));
        }
        Some(value) => usize::try_from(value).unwrap_or(200).min(200),
        None => 100,
    };
    let search = query
        .get("query")
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    if search.as_deref().is_some_and(|value| value.len() > 100) {
        return Err(ApiError::bad_request(
            "invalid_request",
            "query must be at most 100 characters",
        ));
    }
    let cursor = query
        .get("cursor")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let world = state.world.lock().await;
    let response = world.leaderboard(participant_type, division.as_deref());
    let mut value = serde_json::to_value(&response).unwrap_or(serde_json::Value::Null);
    let mut items: Vec<serde_json::Value> = value
        .get("items")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    items.retain(|item| {
        search.as_deref().is_none_or(|needle| {
            item.get("participant_id")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|id| id.to_ascii_lowercase().contains(needle))
                || item
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|name| name.to_ascii_lowercase().contains(needle))
        })
    });
    let total = items.len();
    if let Some(cursor) = cursor.as_deref() {
        let position = items.iter().position(|item| {
            item.get("participant_id")
                .and_then(serde_json::Value::as_str)
                == Some(cursor)
        });
        if let Some(position) = position {
            items = items.into_iter().skip(position + 1).collect();
        }
    }
    let has_more = items.len() > limit;
    items.truncate(limit);
    let next_cursor = if has_more {
        items
            .last()
            .and_then(|item| item.get("participant_id"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    } else {
        None
    };
    if let Some(object) = value.as_object_mut() {
        object.insert("items".to_string(), serde_json::Value::Array(items));
        object.insert("total".to_string(), serde_json::json!(total));
        object.insert("limit".to_string(), serde_json::json!(limit));
        object.insert("next_cursor".to_string(), serde_json::json!(next_cursor));
        object.insert("revision".to_string(), serde_json::json!(world.revision));
        object.insert(
            "world_time_ms".to_string(),
            serde_json::json!(world.world_time_ms),
        );
    }
    Ok(Json(value))
}
