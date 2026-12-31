//! Order preview, placement, cancellation and owner order listing routes.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use engine::event_log::CommandLogMeta;
use engine::market::OrderStatusFilter;
use serde::Deserialize;

use crate::dto::market::{
    CancelOrderResponse, MarketOrderRequestDto, MyOrdersResponse, OrderPreviewResponse,
    PlaceOrderResponse,
};
use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::{AppState, now_ms};

#[derive(Debug, Deserialize)]
pub struct MyOrdersQuery {
    #[serde(default)]
    pub status: Option<String>,
}

/// `POST /api/market/orders/preview` — requires active session cookie; does
/// not mutate state or persist.
///
/// # Errors
///
/// Returns structured auth/validation/funds/items errors.
pub async fn preview_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<MarketOrderRequestDto>,
) -> Result<Json<OrderPreviewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = world
        .preview_order_with_selection(&owner, &request.order, &request.selection())
        .map_err(ApiError::from)?;
    Ok(Json(OrderPreviewResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        preview,
    }))
}

/// `POST /api/market/orders` — place a limit, market (IOC) or iceberg order.
///
/// # Errors
///
/// Returns structured auth/validation/funds/items/self-match/liquidity errors
/// or `500 internal_error`.
pub async fn place_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<MarketOrderRequestDto>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let now = now_ms();
    let mut refs = BTreeMap::new();
    if !request.order.sku.is_empty() {
        refs.insert("sku".to_string(), request.order.sku.clone());
        if let Some(sku_meta) = state
            .catalog
            .skus
            .iter()
            .find(|sku| sku.id == request.order.sku)
            && !sku_meta.base_id.is_empty()
        {
            refs.insert("base_id".to_string(), sku_meta.base_id.clone());
        }
    }
    if !request.order.kind.is_empty() {
        refs.insert("kind".to_string(), request.order.kind.clone());
    }
    if !request.order.side.is_empty() {
        refs.insert("side".to_string(), request.order.side.clone());
    }
    let amount_cents = request
        .order
        .price_cents
        .zip((request.order.qty > 0).then_some(request.order.qty))
        .and_then(|(price, qty)| (price > 0).then(|| price.saturating_mul(qty)));
    let metadata = CommandLogMeta {
        command: "market.order.create".to_string(),
        agent_id: None,
        account_id: Some(claims.profile_id.clone()),
        venue: Some("market".to_string()),
        amount_cents,
        refs,
        account_deltas: Vec::new(),
    };
    let commit = state
        .commit_idempotent_mutation_with_metadata(
            &claims.profile_id,
            "market.order.create",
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
                    .place_order_with_selection(&owner, &request.order, &request.selection(), now)
                    .map_err(ApiError::from)
            },
            |outcome, revision, world_time_ms| {
                response_value(&PlaceOrderResponse {
                    revision,
                    world_time_ms,
                    outcome,
                })
            },
            metadata,
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_order");
    }
    Ok(into_http_response(commit))
}

/// `DELETE /api/market/orders/{id}` — cancel an open order/iceberg tips.
///
/// # Errors
///
/// Returns structured auth/not-found/not-open/persistence errors.
pub async fn cancel_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(order_id): Path<String>,
) -> Result<Json<CancelOrderResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (outcome, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .cancel_order(&owner, &order_id, now)
                .map_err(ApiError::from)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "market_cancel");
    }
    Ok(Json(CancelOrderResponse {
        revision,
        world_time_ms,
        outcome,
    }))
}

/// `GET /api/market/orders` — owner's open orders, history, ladders and
/// icebergs. Requires active session cookie.
///
/// # Errors
///
/// Returns structured auth or `400 invalid_request` (bad status filter).
pub async fn my_orders(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<MyOrdersQuery>,
) -> Result<Json<MyOrdersResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let status = query
        .status
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase());
    let filter = match status.as_deref() {
        None | Some("" | "all") => OrderStatusFilter::All,
        Some("open") => OrderStatusFilter::Open,
        Some("history") => OrderStatusFilter::History,
        Some(other) => {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("unknown order status filter `{other}`"),
            ));
        }
    };
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let mut items = world.orders_for_owner(&owner, filter);
    for item in &mut items {
        item.display_name = world.catalog.display_name_for_sku(&item.sku);
    }
    let mut ladders = world.ladders_for_owner(&owner);
    for ladder in &mut ladders {
        ladder.display_name = world.catalog.display_name_for_sku(&ladder.sku);
    }
    let mut icebergs = world.icebergs_for_owner(&owner);
    for iceberg in &mut icebergs {
        iceberg.display_name = world.catalog.display_name_for_sku(&iceberg.sku);
    }
    Ok(Json(MyOrdersResponse {
        total: items.len(),
        items,
        ladders,
        icebergs,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}
