//! Task 8 quest, path and journal routes.

use std::collections::BTreeMap;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use engine::progression::paths::{self, CampaignProgress, PathView};
use engine::progression::quests::{ChooseOutcome, ClaimOutcome, JournalView, QuestView};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, query_bool, query_i64,
    verified_owner,
};
use crate::routes::pagination::QueryParamSource;
use crate::state::AppState;

/// Quest/path/journal sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/quests", get(list_quests))
        .route("/quests/{id}", get(quest_detail))
        .route("/quests/{id}/accept", post(accept_quest))
        .route("/contracts/{id}/accept", post(accept_quest))
        .route("/jobs/{id}/accept", post(accept_quest))
        .route("/quests/{id}/claim", post(claim_quest))
        .route("/quests/{id}/choose", post(choose_quest))
        .route("/quests/{id}/choice", post(choose_quest))
        .route("/quests/{id}/decline", post(decline_quest))
        .route("/quests/{id}/track", post(track_quest))
        .route("/paths", get(list_paths))
        .route("/paths/declare", post(declare_path))
        .route("/journal", get(journal))
}

#[derive(Debug, Deserialize)]
pub struct ChoiceRequest {
    /// Choice id to apply.
    pub choice: Option<String>,
    /// Alias for `choice`.
    pub choice_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PathDeclareRequest {
    /// Target path id.
    pub path: Option<String>,
    /// Alias for `path`.
    pub path_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TrackRequest {
    /// `true` pins the quest, `false` unpins (defaults to `true`).
    #[serde(default)]
    pub tracked: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrackResult {
    pub quest_id: String,
    pub tracked: Vec<String>,
}

fn require_viewer(
    state: &AppState,
    headers: &HeaderMap,
    world: &engine::World,
) -> Result<String, ApiError> {
    optional_viewer(state, headers, world)
        .ok_or_else(|| ApiError::unauthorized("A valid session cookie is required"))
}

#[derive(Debug, Deserialize)]
struct QuestsQuery {
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    giver: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    chapter: Option<String>,
    #[serde(default)]
    tracked: Option<String>,
}

impl QueryParamSource for QuestsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "group" => self.group.as_deref(),
            "category" => self.category.as_deref(),
            "status" => self.status.as_deref(),
            "giver" => self.giver.as_deref(),
            "path" => self.path.as_deref(),
            "chapter" => self.chapter.as_deref(),
            "tracked" => self.tracked.as_deref(),
            _ => None,
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn list_quests(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<QuestsQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let world = state.world.lock().await;
    let owner = require_viewer(&state, &headers, &world)?;
    let group_filter = query
        .group
        .as_deref()
        .or(query.category.as_deref())
        .map(|value| value.trim().to_lowercase());
    let status_filter: Option<Vec<String>> = query.status.as_deref().map(|value| {
        value
            .split(',')
            .map(|part| part.trim().to_lowercase())
            .filter(|part| !part.is_empty())
            .collect()
    });
    let giver_filter = query.giver.as_deref().map(|value| value.trim().to_string());
    let path_filter = query.path.as_deref().map(|value| value.trim().to_string());
    let chapter_filter = query_i64(&query, "chapter")?;
    let only_tracked = query_bool(&query, "tracked")?;
    let items: Vec<QuestView> = world
        .quest_views(&owner)
        .into_iter()
        .filter(|quest| {
            if let Some(group) = group_filter.as_deref()
                && group != "all"
                && quest.category != group
            {
                return false;
            }
            if let Some(statuses) = status_filter.as_ref()
                && !statuses.is_empty()
                && !statuses.contains(&quest.status)
            {
                return false;
            }
            if let Some(giver) = giver_filter.as_deref()
                && quest.giver != giver
            {
                return false;
            }
            if let Some(path) = path_filter.as_deref()
                && quest.path.as_deref() != Some(path)
            {
                return false;
            }
            if let Some(chapter) = chapter_filter
                && quest.chapter.map(i64::from) != Some(chapter)
            {
                return false;
            }
            if only_tracked && !quest.tracked {
                return false;
            }
            true
        })
        .collect();
    let mut groups: BTreeMap<String, Vec<QuestView>> = BTreeMap::new();
    for quest in &items {
        groups
            .entry(quest.category.clone())
            .or_default()
            .push(quest.clone());
    }
    let progression = world.player_progression(&owner);
    let tracked = progression
        .as_ref()
        .map(|state| state.tracked.clone())
        .unwrap_or_default();
    let active_daily = progression.as_ref().map_or(0, |state| {
        state
            .quests
            .iter()
            .filter(|(id, record)| {
                record.status.is_open()
                    && world
                        .progression
                        .content
                        .quests
                        .get(*id)
                        .is_some_and(|quest| quest.category == "daily")
            })
            .count()
    });
    let active_jobs = progression.as_ref().map_or(0, |state| {
        state
            .quests
            .iter()
            .filter(|(id, record)| {
                record.status.is_open()
                    && world
                        .progression
                        .content
                        .quests
                        .get(*id)
                        .is_some_and(|quest| quest.category == "job")
            })
            .count()
    });
    let campaign = paths::campaign_progress(&world, &owner);
    let profile_xp = progression.as_ref().map_or(0, |state| state.xp);
    Ok(Json(json!({
        "items": items,
        "total": items.len(),
        "profile_xp": profile_xp,
        "groups": groups,
        "tracked": tracked,
        "active_limits": {
            "daily_active": active_daily,
            "daily_max": engine::progression::quests::MAX_ACTIVE_DAILY,
            "jobs_active": active_jobs,
            "jobs_max": engine::progression::quests::MAX_ACTIVE_JOBS,
        },
        "campaign": campaign,
        "active_path": world.active_path(&owner),
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn quest_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<QuestView>>, ApiError> {
    let world = state.world.lock().await;
    let owner = require_viewer(&state, &headers, &world)?;
    let view = world.quest_view(&owner, &id).ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "quest_not_found",
            format!("Unknown quest `{id}`"),
        )
    })?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    }))
}

async fn accept_quest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<QuestView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .accept_quest(&owner, &id, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "quest_accepted");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn claim_quest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<ClaimOutcome>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .claim_quest(&owner, &id, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "quest_claimed");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn choose_quest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<ChoiceRequest>,
) -> Result<Json<RevisionEnvelope<ChooseOutcome>>, ApiError> {
    let choice = request
        .choice
        .or(request.choice_id)
        .ok_or_else(|| ApiError::bad_request("invalid_choice", "choice id is required"))?;
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .choose_quest(&owner, &id, &choice, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "quest_choice");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn decline_quest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<QuestView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .decline_quest(&owner, &id, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "quest_declined");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn track_quest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<TrackRequest>,
) -> Result<Json<RevisionEnvelope<TrackResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let tracked_flag = request.tracked.unwrap_or(true);
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let tracked = world
                .track_quest(&owner, &id, tracked_flag)
                .map_err(ApiError::from)?;
            Ok(TrackResult {
                quest_id: id.clone(),
                tracked,
            })
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "quest_tracked");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn list_paths(State(state): State<AppState>, headers: HeaderMap) -> Json<serde_json::Value> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let profile_id = viewer.as_deref().unwrap_or("");
    let paths: Vec<PathView> = paths::path_views(&world, profile_id);
    let campaign: CampaignProgress = paths::campaign_progress(&world, profile_id);
    let active_path = if viewer.is_some() {
        world.active_path(profile_id)
    } else {
        None
    };
    Json(json!({
        "items": paths,
        "total": paths.len(),
        "active_path": active_path,
        "campaign": campaign,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}

async fn declare_path(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PathDeclareRequest>,
) -> Result<Json<RevisionEnvelope<PathView>>, ApiError> {
    let path_id = request
        .path
        .or(request.path_id)
        .ok_or_else(|| ApiError::bad_request("invalid_path", "path id is required"))?;
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .declare_path(&owner, &path_id, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "path_declared");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn journal(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<RevisionEnvelope<JournalView>>, ApiError> {
    let world = state.world.lock().await;
    let owner = require_viewer(&state, &headers, &world)?;
    let view = world.journal_view(&owner);
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    }))
}
