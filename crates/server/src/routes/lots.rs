//! Task 7 Lot House routes: unified lots, bundle lots, consignment auctions,
//! liquidation reads/bids/buy-now, watchers, My lots/bids and operator cancel.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotFilter, LotView};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, query_bool, verified_owner,
    verified_read_owner,
};
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, QueryParamSource, paginate_query, parse_filter_query,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct BidBody {
    #[serde(default)]
    pub amount_cents: i64,
}

#[derive(Debug, Deserialize)]
pub struct WatchBody {
    #[serde(default = "default_true")]
    pub watching: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct OperatorCancelBody {
    #[serde(default)]
    pub reason: String,
}

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/lots", get(list_lots))
        .route("/lots/preview", post(preview_bundle))
        .route("/lots/bundles", post(create_bundle))
        .route("/lots/auctions", post(create_auction))
        .route("/lots/my", get(my_lots))
        .route("/lots/{id}", get(lot_detail))
        .route("/lots/{id}/bids", post(place_bid))
        .route("/lots/{id}/buy-now", post(buy_now))
        .route("/lots/{id}/cancel", post(cancel_lot))
        .route("/lots/{id}/watch", post(watch_lot))
}

#[derive(Debug, Deserialize)]
struct LotsQuery {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    watching: Option<String>,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for LotsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "kind" => self.kind.as_deref(),
            "status" => self.status.as_deref(),
            "owner" => self.owner.as_deref(),
            "watching" => self.watching.as_deref(),
            "search" => self.search.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

async fn list_lots(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<LotsQuery>,
) -> Result<Json<Value>, ApiError> {
    let get = |key: &str| {
        query
            .query_param(key)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let filter = LotFilter {
        kind: get("kind").map(|value| value.to_ascii_lowercase()),
        status: get("status").map(|value| value.to_ascii_lowercase()),
        owner: get("owner"),
        watching: query_bool(&query, "watching")?,
        search: parse_filter_query(&query, "search", MAX_FILTER_QUERY_BYTES)?
            .map(|value| value.to_lowercase()),
    };
    if let Some(kind) = &filter.kind
        && !matches!(
            kind.as_str(),
            "bundle" | "bundle_buy_now" | "auction" | "collector_auction" | "liquidation"
        )
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "unknown lot kind filter",
        ));
    }
    if let Some(status) = &filter.status
        && !matches!(
            status.as_str(),
            "live" | "settled" | "unsold" | "cancelled" | "all"
        )
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "unknown lot status filter",
        ));
    }
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    if filter.watching && viewer.is_none() {
        return Err(ApiError::unauthorized(
            "A valid session cookie is required for watching=true",
        ));
    }
    let items = world
        .list_lots(viewer.as_deref(), &filter)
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

async fn preview_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreateBundleRequest>,
) -> Result<Json<RevisionEnvelope<engine::lots::BundlePreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let _owner = verified_owner(&world, &claims)?;
    let preview = world.preview_bundle_lot(&request).map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

async fn create_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreateBundleRequest>,
) -> Result<Json<RevisionEnvelope<engine::lots::LotView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let lot = world
                .create_bundle_lot(&owner, &request, now)
                .map_err(ApiError::from)?;
            let view = world
                .lot_detail(Some(&owner), &lot.id)
                .map_err(ApiError::from)?;
            Ok(view)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "lot_create");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}

async fn create_auction(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreateAuctionRequest>,
) -> Result<Json<RevisionEnvelope<LotView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let lot = world
                .create_auction_lot(&owner, &request, now)
                .map_err(ApiError::from)?;
            let view = world
                .lot_detail(Some(&owner), &lot.id)
                .map_err(ApiError::from)?;
            Ok(view)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "lot_create");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}

async fn lot_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<LotView>>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let view = world
        .lot_detail(viewer.as_deref(), &id)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    }))
}

async fn place_bid(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<BidBody>,
) -> Result<Json<RevisionEnvelope<LotView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .place_lot_bid(&owner, &id, body.amount_cents, now)
                .map_err(ApiError::from)?;
            let view = world
                .lot_detail(Some(&owner), &id)
                .map_err(ApiError::from)?;
            Ok(view)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "lot_bid");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}

async fn buy_now(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<LotView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .buy_lot_now(&owner, &id, now)
                .map_err(ApiError::from)?;
            let view = world
                .lot_detail(Some(&owner), &id)
                .map_err(ApiError::from)?;
            Ok(view)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "lot_buy_now");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}

async fn cancel_lot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<LotView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world.cancel_lot(&owner, &id, now).map_err(ApiError::from)?;
            let view = world
                .lot_detail(Some(&owner), &id)
                .map_err(ApiError::from)?;
            Ok(view)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "lot_cancel");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}

async fn watch_lot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<WatchBody>,
) -> Result<Json<RevisionEnvelope<LotView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let noop = {
        let world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        if world.lot_watch_value(&owner, &id).map_err(ApiError::from)? == body.watching {
            let view = world
                .lot_detail(Some(&owner), &id)
                .map_err(ApiError::from)?;
            Some((view, world.revision, world.world_time_ms))
        } else {
            None
        }
    };
    if let Some((view, revision, world_time_ms)) = noop {
        return Ok(Json(RevisionEnvelope {
            revision,
            world_time_ms,
            data: view,
        }));
    }
    let ((view, _changed), revision, world_time_ms) = state
        .commit_mutation_if(|world| {
            let owner = verified_owner(world, &claims)?;
            let before = world.revision;
            let view = world
                .set_lot_watch(&owner, &id, body.watching)
                .map_err(ApiError::from)?;
            let changed = world.revision != before;
            Ok(((view, changed), changed))
        })
        .await?;
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}

async fn my_lots(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let lots = world.lots_owned_by(&owner);
    let bids = world.bids_by_profile(&owner);
    let watching = world.lots_watched_by(&owner);
    Ok(Json(json!({
        "lots": lots,
        "bids": bids,
        "watching": watching,
        "total_lots": lots.len(),
        "total_bids": bids.len(),
        "total_watching": watching.len(),
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

/// `POST /api/operator/lots/{id}/cancel` — service-mode cancel with audit.
///
/// # Errors
///
/// Returns structured lot errors.
pub async fn operator_cancel_lot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<OperatorCancelBody>,
) -> Result<Json<RevisionEnvelope<LotView>>, ApiError> {
    let reason = if body.reason.trim().is_empty() {
        "operator service cancel"
    } else {
        body.reason.trim()
    };
    let now = crate::state::now_ms();
    let (view, revision, world_time_ms) = state
        .commit_mutation(|world| {
            world
                .operator_cancel_lot(&id, reason, now)
                .map_err(ApiError::from)?;
            world.lot_detail(None, &id).map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "operator_lot_cancel");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: view,
    }))
}
