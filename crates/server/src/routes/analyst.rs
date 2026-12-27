//! Analyst Desk routes: per-SKU consensus and daily sentiment poll (Task 9).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use serde::Serialize;

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::routes::market::{query_u64, sku_not_found};
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .route("/analyst/consensus", get(consensus))
        .route("/analyst/sentiment", get(sentiment))
}

fn query_string(query: &BTreeMap<String, String>, key: &str) -> Option<String> {
    query
        .get(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

async fn consensus(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let sku = query_string(&query, "sku");
    let category = query_string(&query, "category").map(|value| value.to_ascii_lowercase());
    let page = usize::try_from(query_u64(&query, "page")?.unwrap_or(1).max(1)).unwrap_or(1);
    let per_page = usize::try_from(
        query_u64(&query, "per_page")?
            .or(query_u64(&query, "limit")?)
            .unwrap_or(100)
            .clamp(1, 500),
    )
    .unwrap_or(100);
    let world = state.world.lock().await;
    if let Some(sku) = &sku
        && (state.catalog.sku(sku).is_none() || !world.is_sku_tradable(sku))
    {
        return Err(sku_not_found(sku));
    }
    let analysts = world.active_analyst_personas();
    let now = world.world_time_ms;
    let mut items: Vec<_> = world
        .analyst_consensus_list(now)
        .into_iter()
        .filter(|item| sku.as_deref().is_none_or(|value| item.sku == value))
        .filter(|item| {
            category.as_deref().is_none_or(|value| {
                world
                    .catalog
                    .sku(&item.sku)
                    .is_some_and(|meta| meta.category == value)
            })
        })
        .collect();
    items.sort_by(|a, b| a.sku.cmp(&b.sku));
    let total = items.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let page_items: Vec<_> = items
        .into_iter()
        .skip(page.saturating_sub(1).saturating_mul(per_page))
        .take(per_page)
        .collect();
    Ok(Json(serde_json::json!({
        "items": page_items,
        "total": total,
        "page": page,
        "per_page": per_page,
        "total_pages": total_pages,
        "day": engine::progression::time::day_index(now),
        "analysts": analysts,
        "signal_board": world.signal_board_overview(),
        "revision": world.revision,
        "world_time_ms": now,
    })))
}

#[derive(Serialize)]
struct SentimentResponse {
    day: u64,
    bullish_bps: i64,
    bearish_bps: i64,
    neutral_bps: i64,
    sample_size: u32,
    updated_at_ms: i64,
    analysts: Vec<engine::world_events::content::AnalystPersona>,
    signal_board: engine::world_events::SignalBoardOverview,
}

async fn sentiment(State(state): State<AppState>) -> Json<RevisionEnvelope<SentimentResponse>> {
    let world = state.world.lock().await;
    let poll = world.analyst_sentiment_poll(world.world_time_ms);
    let analysts = world.active_analyst_personas();
    Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: SentimentResponse {
            day: poll.day,
            bullish_bps: poll.bullish_bps,
            bearish_bps: poll.bearish_bps,
            neutral_bps: poll.neutral_bps,
            sample_size: poll.sample_size,
            updated_at_ms: poll.updated_at_ms,
            analysts,
            signal_board: world.signal_board_overview(),
        },
    })
}
