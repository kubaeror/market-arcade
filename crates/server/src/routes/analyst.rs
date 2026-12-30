//! Analyst Desk routes: per-SKU consensus and daily sentiment poll (Task 9).

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{query_u64, sku_not_found};
use crate::routes::pagination::QueryParamSource;
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .route("/analyst/consensus", get(consensus))
        .route("/analyst/sentiment", get(sentiment))
}

#[derive(Debug, Deserialize)]
struct AnalystConsensusQuery {
    #[serde(default)]
    sku: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    sort: Option<String>,
}

impl QueryParamSource for AnalystConsensusQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "sku" => self.sku.as_deref(),
            "category" => self.category.as_deref(),
            "page" => self.page.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "limit" => self.limit.as_deref(),
            "sort" => self.sort.as_deref(),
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

async fn consensus(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<AnalystConsensusQuery>,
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
    let day = engine::progression::time::day_index(now);
    let skip = page.saturating_sub(1).saturating_mul(per_page);
    let sort_abs_change = query_string(&query, "sort").as_deref() == Some("abs_change");
    let matches_filters = |item: &engine::world_events::ConsensusSnapshot| {
        sku.as_deref().is_none_or(|value| item.sku == value)
            && category.as_deref().is_none_or(|value| {
                world
                    .catalog
                    .sku(&item.sku)
                    .is_some_and(|meta| meta.category == value)
            })
    };
    let (total, page_items): (usize, Vec<_>) = if world.leagues.analyst.consensus_day == day
        && !world.leagues.analyst.consensus.is_empty()
    {
        let mut matching: Vec<&engine::world_events::ConsensusSnapshot> = world
            .leagues
            .analyst
            .consensus
            .values()
            .filter(|item| world.is_sku_tradable(&item.sku) && matches_filters(item))
            .collect();
        if sort_abs_change {
            matching.sort_by(|a, b| {
                b.expected_change_bps
                    .abs()
                    .cmp(&a.expected_change_bps.abs())
                    .then_with(|| a.sku.cmp(&b.sku))
            });
        }
        let total = matching.len();
        let page_items = matching
            .into_iter()
            .skip(skip)
            .take(per_page)
            .map(|item| {
                let mut compact = item.clone();
                compact.estimates.clear();
                compact
            })
            .collect();
        (total, page_items)
    } else {
        let mut items: Vec<_> = world
            .analyst_consensus_summaries(now)
            .into_iter()
            .filter(matches_filters)
            .collect();
        if sort_abs_change {
            items.sort_by(|a, b| {
                b.expected_change_bps
                    .abs()
                    .cmp(&a.expected_change_bps.abs())
                    .then_with(|| a.sku.cmp(&b.sku))
            });
        } else {
            items.sort_by(|a, b| a.sku.cmp(&b.sku));
        }
        let total = items.len();
        let page_items = items.into_iter().skip(skip).take(per_page).collect();
        (total, page_items)
    };
    let total_pages = total.div_ceil(per_page).max(1);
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
