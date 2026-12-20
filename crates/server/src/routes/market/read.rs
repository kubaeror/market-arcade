//! Public Market read routes: item list/detail, book, trades and candles.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use domain::catalog::Sku;
use engine::market::CandleInterval;
use engine::tape::TapeFilter;

use crate::dto::market::{
    CandlesResponse, MarketItemDetail, MarketVariantSummary, OrderBookResponse, TapeResponse,
};
use crate::error::ApiError;
use crate::routes::market::{optional_viewer, query_u64, sku_not_found};
use crate::state::AppState;

use super::read_list::{CatalogIndex, summary_for};

/// `GET /api/market/items/{sku}` — full item detail with variants, stats and
/// recent public prints.
///
/// # Errors
///
/// Returns `404 sku_not_found` for unknown SKUs.
pub async fn item_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sku_id): Path<String>,
) -> Result<Json<MarketItemDetail>, ApiError> {
    let Some(sku) = state.catalog.sku(&sku_id) else {
        return Err(sku_not_found(&sku_id));
    };
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let index = CatalogIndex::new(&state.catalog);
    let item = summary_for(&index, &world, sku, viewer.as_deref())?;
    let quote = world
        .quote(&sku.id, viewer.as_deref())
        .map_err(ApiError::from)?;
    let description = index
        .bases
        .get(sku.base_id.as_str())
        .and_then(|base| base.description.clone());
    let mut variant_skus: Vec<&Sku> = state
        .catalog
        .skus
        .iter()
        .filter(|variant| variant.base_id == sku.base_id)
        .collect();
    variant_skus.sort_by(|a, b| {
        let wear_order = |wear: Option<&str>| {
            ["fn", "mw", "ft", "ww", "bs"]
                .iter()
                .position(|code| Some(*code) == wear)
                .unwrap_or(99)
        };
        let edition_order = |edition: Option<&str>| match edition {
            Some("normal") => 0,
            Some("stattrak") => 1,
            Some("souvenir") => 2,
            _ => 9,
        };
        wear_order(a.wear.as_deref())
            .cmp(&wear_order(b.wear.as_deref()))
            .then_with(|| {
                edition_order(a.edition.as_deref()).cmp(&edition_order(b.edition.as_deref()))
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut variants = Vec::with_capacity(variant_skus.len());
    for variant in variant_skus {
        let variant_quote = world
            .quote(&variant.id, viewer.as_deref())
            .map_err(ApiError::from)?;
        variants.push(MarketVariantSummary {
            sku: variant.id.clone(),
            name: variant.display_name.clone(),
            wear: variant.wear.clone(),
            edition: variant.edition.clone(),
            image: variant.image.clone(),
            seed_price_cents: variant_quote.seed_price_cents,
            reference_price_cents: variant_quote.reference_price_cents,
            fvm_cents: variant_quote.fvm_cents,
            last_price_cents: variant_quote.last_price_cents,
            best_bid_cents: variant_quote.best_bid_cents,
            best_ask_cents: variant_quote.best_ask_cents,
            provenance_eligible: variant.provenance_eligible,
        });
    }
    let recent_trades = world
        .tape_query(&TapeFilter {
            sku: Some(sku.id.clone()),
            limit: 10,
            ..TapeFilter::default()
        })
        .items;
    let consensus = world.analyst_consensus_for_sku(&sku.id, world.world_time_ms);
    Ok(Json(MarketItemDetail {
        item,
        description,
        variants,
        recent_trades,
        stats: quote,
        consensus,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}

/// `GET /api/market/items/{sku}/book` — aggregated top-20 book (iceberg tips
/// only, optional own-order markers when the session cookie is active).
///
/// # Errors
///
/// Returns `404 sku_not_found` for unknown SKUs or `400 invalid_request` for
/// bad query params.
pub async fn item_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sku_id): Path<String>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<OrderBookResponse>, ApiError> {
    if state.catalog.sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let depth =
        usize::try_from(query_u64(&query, "depth")?.unwrap_or(20).clamp(1, 100)).unwrap_or(20);
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let book = world
        .order_book(&sku_id, viewer.as_deref(), depth)
        .map_err(ApiError::from)?;
    Ok(Json(OrderBookResponse {
        book,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}

/// `GET /api/market/items/{sku}/trades` — recent public prints for one SKU.
///
/// # Errors
///
/// Returns `404 sku_not_found` or structured query validation errors.
pub async fn item_trades(
    State(state): State<AppState>,
    Path(sku_id): Path<String>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<TapeResponse>, ApiError> {
    if state.catalog.sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let filter = super::tape::parse_tape_filter(&query, Some(sku_id))?;
    let world = state.world.lock().await;
    let page = world.tape_query(&filter);
    let mut response = TapeResponse::from(page);
    response.revision = world.revision;
    response.world_time_ms = world.world_time_ms;
    Ok(Json(response))
}

/// `GET /api/market/items/{sku}/candles` — bounded OHLCV candles at
/// `5m`, `1h` or `1d`.
///
/// # Errors
///
/// Returns `404 sku_not_found` or structured query validation errors.
pub async fn item_candles(
    State(state): State<AppState>,
    Path(sku_id): Path<String>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<CandlesResponse>, ApiError> {
    if state.catalog.sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let interval_raw = query
        .get("interval")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("5m");
    let interval = CandleInterval::parse(interval_raw)
        .map_err(|_| ApiError::bad_request("invalid_interval", "interval must be 5m, 1h or 1d"))?;
    let limit =
        usize::try_from(query_u64(&query, "limit")?.unwrap_or(200).clamp(1, 500)).unwrap_or(200);
    let world = state.world.lock().await;
    let candles = world
        .candles(&sku_id, interval, limit)
        .map_err(ApiError::from)?;
    let quote = world.quote(&sku_id, None).map_err(ApiError::from)?;
    Ok(Json(CandlesResponse {
        sku: sku_id,
        interval: interval.as_str().to_string(),
        tick_ms: world.rules.tick_ms,
        items: candles,
        reference_price_cents: quote.reference_price_cents,
        fvm_cents: quote.fvm_cents,
        world_time_ms: world.world_time_ms,
    }))
}
