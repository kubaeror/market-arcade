//! Trader league, leaderboard and season routes (Task 9).

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain::content::agent::AGENT_ARCHETYPES;
use engine::world_events::leagues::LeaderboardItem;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
};
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, MAX_LONG_CURSOR_BYTES, QueryParamSource, parse_cursor,
    parse_filter_query, parse_limit,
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

const LEADERBOARD_MAX_CURSOR_LEN: usize = 200;

#[derive(Debug, Serialize)]
struct LeaderboardPageResponse {
    items: Vec<LeaderboardItem>,
    total: usize,
    profiles_count: usize,
    bots_count: usize,
    limit: usize,
    next_cursor: Option<String>,
    revision: u64,
    world_time_ms: i64,
}

fn encode_leaderboard_cursor(item: &LeaderboardItem) -> String {
    format!(
        "{}:{}:{}",
        item.net_worth_cents, item.participant_type, item.participant_id
    )
}

fn parse_leaderboard_cursor(raw: &str) -> Result<(i64, String, String), ApiError> {
    if raw.len() > LEADERBOARD_MAX_CURSOR_LEN {
        return Err(ApiError::bad_request(
            "invalid_request",
            "cursor must be at most 200 characters",
        ));
    }
    let mut parts = raw.splitn(3, ':');
    let net = parts
        .next()
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| ApiError::bad_request("invalid_request", "invalid cursor"))?;
    let participant_type = parts
        .next()
        .filter(|value| matches!(*value, "profile" | "bot"))
        .ok_or_else(|| ApiError::bad_request("invalid_request", "invalid cursor"))?
        .to_string();
    let participant_id = parts
        .next()
        .filter(|value| !value.is_empty() && value.len() <= 120 && !value.contains(':'))
        .ok_or_else(|| ApiError::bad_request("invalid_request", "invalid cursor"))?
        .to_string();
    Ok((net, participant_type, participant_id))
}

fn item_after_cursor(item: &LeaderboardItem, cursor: &(i64, String, String)) -> bool {
    match item.net_worth_cents.cmp(&cursor.0) {
        // Net worth is sorted descending: lower net worth comes after cursor.
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => match item.participant_type.cmp(&cursor.1) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => item.participant_id > cursor.2,
        },
    }
}

#[derive(Debug, Deserialize)]
struct LeaderboardQuery {
    #[serde(default, rename = "type")]
    type_filter: Option<String>,
    #[serde(default)]
    division: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    archetype: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for LeaderboardQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "type" => self.type_filter.as_deref(),
            "division" => self.division.as_deref(),
            "limit" => self.limit.as_deref(),
            "query" => self.query.as_deref(),
            "archetype" => self.archetype.as_deref(),
            "status" => self.status.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn leaderboard(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<LeaderboardQuery>,
) -> Result<Response, ApiError> {
    let filter = query
        .type_filter
        .as_deref()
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
        .division
        .as_deref()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if division.as_deref().is_some_and(|value| value.len() > 100) {
        return Err(ApiError::bad_request(
            "invalid_request",
            "division must be at most 100 characters",
        ));
    }
    let limit = parse_limit(&query, "limit", 100, 200)?;
    let search = parse_filter_query(&query, "query", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
    let archetype = query
        .archetype
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    if let Some(archetype) = &archetype
        && !AGENT_ARCHETYPES.contains(&archetype.as_str())
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "archetype must be a canonical agent archetype",
        ));
    }
    let status = query
        .status
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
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
    let cursor_raw = parse_cursor(&query, "cursor", MAX_LONG_CURSOR_BYTES)?;
    let cursor = cursor_raw
        .as_deref()
        .map(parse_leaderboard_cursor)
        .transpose()?;
    let key = format!(
        "leaderboard:type={}:division={}:query={}:archetype={}:status={}:limit={limit}:cursor={}",
        participant_type.unwrap_or("all"),
        division.as_deref().unwrap_or(""),
        search.as_deref().unwrap_or(""),
        archetype.as_deref().unwrap_or(""),
        status.as_deref().unwrap_or(""),
        cursor_raw.as_deref().unwrap_or("")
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
        let mut response = world.leaderboard(participant_type, division.as_deref());
        if let Some(needle) = search.as_deref() {
            response.items.retain(|item| {
                item.participant_id.to_ascii_lowercase().contains(needle)
                    || item.name.to_ascii_lowercase().contains(needle)
            });
        }
        if let Some(archetype) = archetype.as_deref() {
            response.items.retain(|item| {
                item.archetype
                    .as_deref()
                    .is_some_and(|value| value.eq_ignore_ascii_case(archetype))
            });
        }
        if let Some(status) = status.as_deref() {
            response.items.retain(|item| {
                let item_status = if item.status.is_empty() {
                    "active"
                } else {
                    item.status.as_str()
                };
                match status {
                    "all" => true,
                    other => item_status == other,
                }
            });
        }
        response.profiles_count = response
            .items
            .iter()
            .filter(|item| item.participant_type == "profile")
            .count();
        response.bots_count = response
            .items
            .iter()
            .filter(|item| item.participant_type != "profile")
            .count();
        let total = response.items.len();
        if let Some(cursor) = cursor.as_ref() {
            response
                .items
                .retain(|item| item_after_cursor(item, cursor));
        }
        let has_more = response.items.len() > limit;
        response.items.truncate(limit);
        let next_cursor = if has_more {
            response.items.last().map(encode_leaderboard_cursor)
        } else {
            None
        };
        let body = LeaderboardPageResponse {
            items: response.items,
            total,
            profiles_count: response.profiles_count,
            bots_count: response.bots_count,
            limit,
            next_cursor,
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
