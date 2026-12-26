//! Public generated-agent directory and profile routes (Task T29).
//!
//! `GET /api/agents` serves a stable-cursor paginated, filtered directory of
//! active and archived agents; `GET /api/agents/{id}` serves a bounded public
//! agent profile. Neither route requires authentication and neither exposes
//! private account/order data or raw internal actor ids.

use std::collections::BTreeMap;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use domain::content::agent::AGENT_ARCHETYPES;
use engine::WorldError;
use engine::sim::bots::{AgentDirectoryQuery, AgentPublicProfileView};
use serde::Serialize;

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::routes::market::query_u64;
use crate::state::AppState;

/// Default `/api/agents` page size.
pub const AGENT_DIRECTORY_DEFAULT_LIMIT: usize = 20;
/// Maximum `/api/agents` page size.
pub const AGENT_DIRECTORY_MAX_LIMIT: usize = 100;

/// Response for `GET /api/agents`.
#[derive(Debug, Clone, Serialize)]
pub struct AgentDirectoryResponse {
    /// Page items sorted by id ascending.
    pub items: Vec<AgentPublicProfileView>,
    /// Total filtered entries ignoring the cursor.
    pub total: usize,
    /// Effective page limit.
    pub limit: usize,
    /// Exclusive id cursor for the next page, when more remain.
    pub next_cursor: Option<String>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Agent directory sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/agents", get(list_agents))
        .route("/agents/{id}", get(agent_profile))
}

fn query_string(query: &BTreeMap<String, String>, key: &str) -> Option<String> {
    query
        .get(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

async fn list_agents(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<AgentDirectoryResponse>, ApiError> {
    let limit = match query_u64(&query, "limit")? {
        Some(0) => {
            return Err(ApiError::bad_request(
                "invalid_request",
                "limit must be within 1..=100",
            ));
        }
        Some(value) => usize::try_from(value)
            .unwrap_or(AGENT_DIRECTORY_MAX_LIMIT)
            .min(AGENT_DIRECTORY_MAX_LIMIT),
        None => AGENT_DIRECTORY_DEFAULT_LIMIT,
    };
    let status = query_string(&query, "status").map(|value| value.to_ascii_lowercase());
    if let Some(status) = &status
        && !matches!(
            status.as_str(),
            "active" | "former" | "bankrupt" | "retired" | "all"
        )
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "status must be active, former, bankrupt, retired or all",
        ));
    }
    let archetype = query_string(&query, "archetype").map(|value| value.to_ascii_lowercase());
    if let Some(archetype) = &archetype
        && !AGENT_ARCHETYPES.contains(&archetype.as_str())
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "unknown archetype filter",
        ));
    }
    let search = query_string(&query, "query");
    if search.as_deref().is_some_and(|value| value.len() > 100) {
        return Err(ApiError::bad_request(
            "invalid_request",
            "query must be at most 100 characters",
        ));
    }
    let cursor = query_string(&query, "cursor");
    if cursor.as_deref().is_some_and(|value| value.len() > 160) {
        return Err(ApiError::bad_request(
            "invalid_request",
            "cursor must be at most 160 characters",
        ));
    }
    let world = state.world.lock().await;
    let page = world.agent_directory(&AgentDirectoryQuery {
        query: search,
        archetype,
        status,
        limit,
        cursor,
    });
    Ok(Json(AgentDirectoryResponse {
        items: page.items,
        total: page.total,
        limit: page.limit,
        next_cursor: page.next_cursor,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}

async fn agent_profile(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<AgentPublicProfileView>>, ApiError> {
    let world = state.world.lock().await;
    let view = world
        .agent_public_profile(&id, world.world_time_ms)
        .ok_or_else(|| ApiError::from(WorldError::AgentNotFound(id)))?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    }))
}
