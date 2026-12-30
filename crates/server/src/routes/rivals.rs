//! Rivals, Rivalry Ledger, challenges and rival inbox routes (Task 9).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
};
use crate::routes::pagination::{
    MAX_CURSOR_BYTES, MAX_FILTER_QUERY_BYTES, PaginationQuery, QueryParamSource, parse_cursor,
    parse_filter_query, parse_limit,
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

#[derive(Debug, Deserialize)]
struct RivalsListQuery {
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for RivalsListQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            "query" => self.query.as_deref(),
            "status" => self.status.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

async fn list_rivals(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<RivalsListQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = parse_limit(&query, "limit", 50, 200)?;
    let search = parse_filter_query(&query, "query", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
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
    let cursor = parse_cursor(&query, "cursor", MAX_CURSOR_BYTES)?;
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let mut view = world.rivals_view(viewer.as_deref(), world.world_time_ms);
    view.rivals.sort_by(|a, b| a.firm_id.cmp(&b.firm_id));
    if let Some(needle) = search.as_deref() {
        view.rivals.retain(|rival| {
            rival.firm_id.to_ascii_lowercase().contains(needle)
                || rival.name.to_ascii_lowercase().contains(needle)
                || rival.tagline.to_ascii_lowercase().contains(needle)
                || rival.archetype.to_ascii_lowercase().contains(needle)
        });
    }
    if let Some(status) = status.as_deref() {
        view.rivals.retain(|rival| {
            let rival_status = if rival.status.is_empty() {
                "active"
            } else {
                rival.status.as_str()
            };
            status == "all" || rival_status == status
        });
    }
    let total = view.rivals.len();
    let remaining: Vec<_> = view
        .rivals
        .into_iter()
        .filter(|rival| {
            cursor
                .as_deref()
                .is_none_or(|cursor| rival.firm_id.as_str() > cursor)
        })
        .collect();
    let has_more = remaining.len() > limit;
    let mut items: Vec<_> = remaining.into_iter().take(limit).collect();
    let next_cursor = if has_more {
        items.last().map(|rival| rival.firm_id.clone())
    } else {
        None
    };
    items.shrink_to_fit();
    view.rivals = items;
    let mut value = serde_json::to_value(view).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.insert("revision".to_string(), json!(world.revision));
        object.insert("world_time_ms".to_string(), json!(world.world_time_ms));
        object.insert("total".to_string(), json!(total));
        object.insert("limit".to_string(), json!(limit));
        object.insert("next_cursor".to_string(), json!(next_cursor));
    }
    Ok(Json(value))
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

async fn list_challenges(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<PaginationQuery>,
) -> Result<Json<Value>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let view = world.rivals_view(viewer.as_deref(), world.world_time_ms);
    let page = crate::routes::pagination::paginate_query(view.challenges, &query, 50, 200)?;
    let inbox_limit = parse_limit(&query, "limit", 50, 200)?;
    let inbox_total = view.inbox.len();
    let inbox: Vec<_> = view.inbox.into_iter().take(inbox_limit).collect();
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "templates": view.templates,
        "inbox": inbox,
        "inbox_total": inbox_total,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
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
