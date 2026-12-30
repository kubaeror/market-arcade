//! Task 10 Vault Predictions routes: public market list/detail/history,
//! owner positions and session-authenticated trade preview/execute.

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use engine::predictions::{PredictionMarketStatus, PredictionTradeRequest};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
    verified_read_owner,
};
use crate::routes::pagination::{PaginationQuery, QueryParamSource, paginate_query};
use crate::state::{AppState, now_ms};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/predictions", get(list_markets))
        .route("/predictions/positions", get(my_positions))
        .route("/predictions/trade/preview", post(preview_trade))
        .route("/predictions/trade", post(execute_trade))
        .route("/predictions/{id}", get(market_detail))
        .route("/predictions/{id}/history", get(market_history))
}

fn market_json(
    world: &engine::world::World,
    market_id: &str,
    viewer: Option<&str>,
) -> Option<Value> {
    let market = world.predictions.markets.get(market_id)?;
    let my_position = viewer.and_then(|id| market.positions.get(id).cloned());
    let my_value = my_position.as_ref().map_or(0, |position| {
        engine::predictions::position_value_cents(market, position)
    });
    let mut value = serde_json::to_value(market).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.remove("positions");
    }
    Some(json!({
        "market": value,
        "market_id": market.id,
        "question": market.question,
        "status": market.status,
        "category": market.category,
        "price_yes_cents": market.price_yes_cents,
        "price_no_cents": market.no_price_cents(),
        "close_at_ms": market.close_at_ms,
        "resolve_at_ms": market.resolve_at_ms,
        "total_volume_cents": market.total_volume_cents,
        "my_position": my_position,
        "my_position_value_cents": my_value,
    }))
}

#[derive(Debug, Deserialize)]
struct PredictionMarketsQuery {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for PredictionMarketsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "status" => self.status.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

async fn list_markets(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<PredictionMarketsQuery>,
) -> Result<Json<Value>, ApiError> {
    let status_filter = query
        .status
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty() && value != "all");
    if let Some(status) = &status_filter
        && !matches!(
            status.as_str(),
            "open" | "closed" | "resolved" | "void" | "active"
        )
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "status must be open, closed, resolved, void or all",
        ));
    }
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let mut items = Vec::new();
    for market in world.predictions.markets.values() {
        let keep = match status_filter.as_deref() {
            None => true,
            Some("active") => matches!(
                market.status,
                PredictionMarketStatus::Open | PredictionMarketStatus::Closed
            ),
            Some(status) => market.status.as_str() == status,
        };
        if !keep {
            continue;
        }
        if let Some(value) = market_json(&world, &market.id, viewer.as_deref()) {
            items.push(value);
        }
    }
    items.sort_by(|a, b| a["market_id"].as_str().cmp(&b["market_id"].as_str()));
    let page = paginate_query(items, &query, 50, 200)?;
    let total = page.total;
    let tape: Vec<_> = world
        .predictions
        .tape
        .iter()
        .rev()
        .take(50)
        .cloned()
        .collect();
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "items": page.items,
        "total": total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "prediction_tape": tape,
        "config": {
            "fee_bps": world.rules.predictions.fee_bps,
            "price_min_cents": world.rules.predictions.price_min_cents,
            "price_max_cents": world.rules.predictions.price_max_cents,
            "void_payout_cents": world.rules.predictions.void_payout_cents,
            "max_market_payout_cents": world.rules.predictions.max_market_payout_cents,
            "max_profile_position_cents": world.rules.predictions.max_profile_position_cents,
            "profile_self_market_cap_bps": world.rules.predictions.profile_self_market_cap_bps,
        },
    })))
}

async fn market_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let value = market_json(&world, &id, viewer.as_deref()).ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "prediction_market_not_found",
            "Prediction market not found",
        )
    })?;
    let mut body = match value {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    body.insert("revision".to_string(), json!(world.revision));
    body.insert("world_time_ms".to_string(), json!(world.world_time_ms));
    Ok(Json(Value::Object(body)))
}

async fn market_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
    ApiQuery(query): ApiQuery<PaginationQuery>,
) -> Result<Json<Value>, ApiError> {
    let world = state.world.lock().await;
    let Some(market) = world.predictions.markets.get(&id) else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "prediction_market_not_found",
            "Prediction market not found",
        ));
    };
    let tape: Vec<_> = world
        .predictions
        .tape
        .iter()
        .filter(|entry| entry.market_id == id)
        .cloned()
        .collect();
    let page = paginate_query(tape, &query, 50, 200)?;
    let price_history_total = market.price_history.len();
    let history_cap = 500;
    let history_skip = price_history_total.saturating_sub(history_cap);
    let price_history = market.price_history[history_skip..].to_vec();
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "market_id": market.id,
        "price_history": price_history,
        "price_history_total": price_history_total,
        "price_history_truncated": history_skip > 0,
        "tape": page.items,
        "tape_total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
    })))
}

async fn my_positions(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<PaginationQuery>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world.prediction_positions(&owner);
    let value = world.prediction_position_value_cents(&owner);
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "total_value_cents": value,
    })))
}

async fn preview_trade(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PredictionTradeRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = world
        .preview_prediction_trade_at(&owner, &request, now)
        .map_err(ApiError::from)?;
    Ok(Json(json!({
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "preview": preview,
    })))
}

async fn execute_trade(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PredictionTradeRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .execute_prediction_trade(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "prediction_trade");
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "result": result,
    })))
}
