//! Task 7 Wanted Board routes: public board/filters/For you, ad creation,
//! matches, fulfillment and cancellation.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use engine::wanted::{WantedAdRequest, WantedFilter, WantedFulfillRequest};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, query_bool, verified_owner,
    verified_read_owner,
};
use crate::routes::pagination::{QueryParamSource, paginate_query};
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/wanted", get(list_ads).post(create_ad))
        .route("/wanted/my", get(my_ads))
        .route("/wanted/{id}", get(ad_detail))
        .route("/wanted/{id}/matches", get(ad_matches))
        .route("/wanted/{id}/fulfill", post(fulfill_ad))
        .route("/wanted/{id}/cancel", post(cancel_ad))
}

#[derive(Debug, Deserialize)]
struct WantedQuery {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    sku: Option<String>,
    #[serde(default)]
    base_id: Option<String>,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    poster: Option<String>,
    #[serde(default)]
    for_you: Option<String>,
    #[serde(default)]
    mine: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for WantedQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "status" => self.status.as_deref(),
            "sku" => self.sku.as_deref(),
            "base_id" => self.base_id.as_deref(),
            "base" => self.base.as_deref(),
            "poster" => self.poster.as_deref(),
            "for_you" => self.for_you.as_deref(),
            "mine" => self.mine.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

fn parse_filter<Q: QueryParamSource + ?Sized>(
    query: &Q,
    mine_override: bool,
) -> Result<WantedFilter, ApiError> {
    let get = |key: &str| {
        query
            .query_param(key)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    Ok(WantedFilter {
        status: get("status").map(|value| value.to_ascii_lowercase()),
        sku: get("sku"),
        base_id: get("base_id").or_else(|| get("base")),
        poster: get("poster").map(|value| value.to_ascii_lowercase()),
        for_you: query_bool(query, "for_you")?,
        mine: mine_override || query_bool(query, "mine")?,
    })
}

async fn list_ads(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<WantedQuery>,
) -> Result<Json<Value>, ApiError> {
    let filter = parse_filter(&query, false)?;
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    if filter.mine && viewer.is_none() {
        return Err(ApiError::unauthorized(
            "A valid session cookie is required for mine=true",
        ));
    }
    if filter.for_you && viewer.is_none() {
        return Err(ApiError::unauthorized(
            "A valid session cookie is required for for_you=true",
        ));
    }
    let items = world
        .wanted_ads(viewer.as_deref(), &filter)
        .map_err(ApiError::from)?;
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn my_ads(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<WantedQuery>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let filter = parse_filter(&query, true)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world
        .wanted_ads(Some(&owner), &filter)
        .map_err(ApiError::from)?;
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn ad_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let ad = world
        .wanted_ad(viewer.as_deref(), &id)
        .map_err(ApiError::from)?;
    Ok(Json(json!({
        "ad": ad,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn ad_matches(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world.wanted_matches(&owner, &id).map_err(ApiError::from)?;
    let total_qty: u64 = items.iter().map(|item| item.qty).sum();
    Ok(Json(json!({
        "ad_id": id,
        "matches": items,
        "total_matches": items.len(),
        "total_units": total_qty,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn create_ad(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<WantedAdRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let now = crate::state::now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "wanted.ad.create",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .create_wanted_ad(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result, revision, world_time_ms| {
                response_value(&RevisionEnvelope {
                    revision,
                    world_time_ms,
                    data: result,
                })
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "wanted_create");
    }
    Ok(into_http_response(commit))
}

async fn fulfill_ad(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<WantedFulfillRequest>,
) -> Result<Json<RevisionEnvelope<engine::wanted::WantedFulfillResult>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .fulfill_wanted_ad(&owner, &id, &request, now)
                .map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "wanted_fulfill");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn cancel_ad(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::wanted::WantedAd>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .cancel_wanted_ad(&owner, &id, now)
                .map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "wanted_cancel");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}
