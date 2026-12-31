//! Public generated-agent directory and profile routes (Task T29).
//!
//! `GET /api/agents` serves a stable-cursor paginated, filtered directory of
//! active and archived agents; `GET /api/agents/{id}` serves a bounded public
//! agent profile. Neither route requires authentication and neither exposes
//! private account/order data or raw internal actor ids.

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use domain::content::agent::AGENT_ARCHETYPES;
use engine::WorldError;
use engine::sim::bots::{AgentDirectoryQuery, AgentPublicProfileView};
use serde::{Deserialize, Serialize};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::pagination::{
    MAX_CURSOR_BYTES, MAX_FILTER_QUERY_BYTES, QueryParamSource, parse_cursor, parse_filter_query,
    parse_limit,
};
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

#[derive(Debug, Deserialize)]
struct AgentsQuery {
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    archetype: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for AgentsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            "status" => self.status.as_deref(),
            "archetype" => self.archetype.as_deref(),
            "query" => self.query.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

fn query_string<Q: QueryParamSource + ?Sized>(query: &Q, key: &str) -> Option<String> {
    query
        .query_param(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

async fn list_agents(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<AgentsQuery>,
) -> Result<Response, ApiError> {
    let limit = parse_limit(
        &query,
        "limit",
        AGENT_DIRECTORY_DEFAULT_LIMIT,
        AGENT_DIRECTORY_MAX_LIMIT,
    )?;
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
    let search = parse_filter_query(&query, "query", MAX_FILTER_QUERY_BYTES)?;
    let cursor = parse_cursor(&query, "cursor", MAX_CURSOR_BYTES)?;
    let key = format!(
        "agents:limit={limit}:status={}:archetype={}:query={}:cursor={}",
        status.as_deref().unwrap_or(""),
        archetype.as_deref().unwrap_or(""),
        search.as_deref().unwrap_or(""),
        cursor.as_deref().unwrap_or("")
    );
    let (revision, world_time_ms, fingerprint) = {
        let world = state.world.lock().await;
        (
            world.revision,
            world.world_time_ms,
            world.projection_fingerprint(),
        )
    };
    let encoded = if let Some(cached) = state.projection_get(&key, fingerprint, world_time_ms) {
        cached
    } else {
        let world = state.world.lock().await;
        let page = world.agent_directory(&AgentDirectoryQuery {
            query: search,
            archetype,
            status,
            limit,
            cursor,
        });
        let body = AgentDirectoryResponse {
            items: page.items,
            total: page.total,
            limit: page.limit,
            next_cursor: page.next_cursor,
            revision,
            world_time_ms,
        };
        drop(world);
        state.record_read_model_build();
        state.projection_put(&key, fingerprint, world_time_ms, &body)?
    };
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(encoded.to_vec()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    Ok(response)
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
