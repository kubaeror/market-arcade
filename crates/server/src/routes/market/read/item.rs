//! Public Market item detail, book, trades and candle read handlers.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use domain::catalog::Sku;
use engine::market::{CandleInterval, MARKET_DEPTH_MAX_LEVELS};
use engine::tape::TapeFilter;
use engine::valuation::TopOfBookSnapshot;
use serde::Deserialize;

use crate::dto::market::{
    CandlesResponse, MarketItemDetail, MarketVariantSummary, OrderBookResponse, TapeResponse,
};
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::{DepthQuery, optional_viewer, query_u64, sku_not_found};
use crate::routes::pagination::QueryParamSource;
use crate::state::AppState;

use super::super::tape::TapeQuery;
use super::list::{cheapest_asks_by_sku, summary_for};
use super::order_profile_response;

#[derive(Debug, Deserialize)]
pub struct CandlesQuery {
    #[serde(default)]
    pub bucket_ticks: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub interval: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub rollup_ticks: Option<String>,
}

impl QueryParamSource for CandlesQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "bucket_ticks" => self.bucket_ticks.as_deref(),
            "cursor" => self.cursor.as_deref(),
            "interval" => self.interval.as_deref(),
            "limit" => self.limit.as_deref(),
            "rollup_ticks" => self.rollup_ticks.as_deref(),
            _ => None,
        }
    }
}

/// `GET /api/market/items/{sku}` — full item detail with variants, stats and
/// recent public prints.
///
/// # Errors
///
/// Returns `404 sku_not_found` for unknown or non-tradable SKUs.
#[allow(clippy::too_many_lines)]
pub async fn item_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sku_id): Path<String>,
) -> Result<Response, ApiError> {
    let index = state.catalog_lookup();
    let Some(sku) = index.sku(&sku_id) else {
        return Err(sku_not_found(&sku_id));
    };
    let world = state.world.lock().await;
    if !world.is_sku_tradable(&sku.id) {
        return Err(sku_not_found(&sku_id));
    }
    let viewer = optional_viewer(&state, &headers, &world);
    let etag = EtagBuilder::new("market.item_detail")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .field("sku", sku.id.as_str())
        .opt_field("viewer", viewer.clone())
        .finish();
    let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let books = TopOfBookSnapshot::new(&world.market, viewer.as_deref());
    let cheapest_asks = cheapest_asks_by_sku(&world);
    let cheapest_ask = cheapest_asks.get(sku.id.as_str()).copied();
    let item = summary_for(index, &world, sku, viewer.as_deref(), &books, cheapest_ask)?;
    let quote = world
        .quote_with_book(&sku.id, viewer.as_deref(), &books)
        .map_err(ApiError::from)?;
    let description = index
        .base(sku.base_id.as_str())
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
            .quote_with_book(&variant.id, viewer.as_deref(), &books)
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
    let indicative_book = world.indicative_book(&sku.id).map_err(ApiError::from)?;
    let executable_book = world
        .market_depth_book(&sku.id, viewer.as_deref(), MARKET_DEPTH_MAX_LEVELS)
        .map_err(ApiError::from)?;
    Ok(with_cache_headers(
        Json(MarketItemDetail {
            item,
            description,
            variants,
            recent_trades,
            stats: quote,
            consensus,
            indicative_book,
            executable_book,
            order_profile: order_profile_response(&world),
            revision: world.revision,
            world_time_ms: world.world_time_ms,
        })
        .into_response(),
        &cache,
    ))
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
    ApiQuery(query): ApiQuery<DepthQuery>,
) -> Result<Json<OrderBookResponse>, ApiError> {
    if state.catalog_lookup().sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let world = state.world.lock().await;
    if !world.is_sku_tradable(&sku_id) {
        return Err(sku_not_found(&sku_id));
    }
    let max_depth = u64::try_from(MARKET_DEPTH_MAX_LEVELS).unwrap_or(20);
    let depth = usize::try_from(
        query_u64(&query, "depth")?
            .unwrap_or(max_depth)
            .clamp(1, max_depth),
    )
    .unwrap_or(usize::try_from(max_depth).unwrap_or(20));
    let viewer = optional_viewer(&state, &headers, &world);
    let book = world
        .order_book(&sku_id, viewer.as_deref(), depth)
        .map_err(ApiError::from)?;
    let indicative_book = world.indicative_book(&sku_id).map_err(ApiError::from)?;
    let executable_book = world
        .market_depth_book(&sku_id, viewer.as_deref(), depth)
        .map_err(ApiError::from)?;
    Ok(Json(OrderBookResponse {
        book,
        indicative_book,
        executable_book,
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
    ApiQuery(query): ApiQuery<TapeQuery>,
) -> Result<Json<TapeResponse>, ApiError> {
    if state.catalog_lookup().sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let world = state.world.lock().await;
    if !world.is_sku_tradable(&sku_id) {
        return Err(sku_not_found(&sku_id));
    }
    let (filter, rollup_bucket_ms) = super::super::tape::parse_tape_query(&query, Some(sku_id))?;
    let page = world.tape_query(&filter);
    let mut response = TapeResponse::from(page);
    response.limit = filter.limit;
    response.revision = world.revision;
    response.world_time_ms = world.world_time_ms;
    if let Some(bucket_ms) = rollup_bucket_ms {
        response.rollups = world.tape_rollups_for_filter(&filter, bucket_ms, filter.limit);
        response.rollup_bucket_ms = Some(bucket_ms);
    }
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
    ApiQuery(query): ApiQuery<CandlesQuery>,
) -> Result<Json<CandlesResponse>, ApiError> {
    if state.catalog_lookup().sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let world = state.world.lock().await;
    if !world.is_sku_tradable(&sku_id) {
        return Err(sku_not_found(&sku_id));
    }
    let interval_raw = query
        .interval
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("5m");
    let interval = CandleInterval::parse(interval_raw)
        .map_err(|_| ApiError::bad_request("invalid_interval", "interval must be 5m, 1h or 1d"))?;
    let limit = crate::routes::pagination::parse_limit(&query, "limit", 200, 500)?;
    let cursor = parse_candle_cursor(&query)?;
    let rollup_ticks = parse_rollup_ticks(&query)?;
    let tick_ms = world.rules.tick_ms.max(1);
    let day_ms = tick_ms.saturating_mul((86_400_000_i64 / tick_ms).max(1));
    let source = world
        .candles(&sku_id, interval, 500)
        .map_err(ApiError::from)?;
    let base_interval_ticks = match interval {
        CandleInterval::OneHour => u64::try_from((3_600_000_i64 / tick_ms).max(1)).unwrap_or(12),
        CandleInterval::FiveMinutes | CandleInterval::OneDay => 1_u64,
    };
    let bucket_width = base_interval_ticks.saturating_mul(rollup_ticks);
    let rollup_unit_ms = if matches!(interval, CandleInterval::OneDay) {
        day_ms
    } else {
        tick_ms
    };
    let mut aggregated = if bucket_width <= 1 {
        source.clone()
    } else {
        engine::market::candles::aggregate_candles(&source, bucket_width, rollup_unit_ms)
    };
    if let Some(before_tick) = cursor {
        aggregated.retain(|candle| candle.tick < before_tick);
    }
    let total_aggregated = aggregated.len();
    let skip = total_aggregated.saturating_sub(limit);
    let has_older = skip > 0;
    let candles: Vec<_> = aggregated.into_iter().skip(skip).collect();
    let next_cursor = has_older
        .then(|| candles.first().map(|candle| format!("t:{}", candle.tick)))
        .flatten();
    let source_count = if bucket_width <= 1 {
        candles.len()
    } else {
        let returned_ticks: std::collections::BTreeSet<u64> =
            candles.iter().map(|candle| candle.tick).collect();
        source
            .iter()
            .filter(|candle| {
                let bucket = (candle.tick / bucket_width).saturating_mul(bucket_width);
                returned_ticks.contains(&bucket)
            })
            .count()
    };
    let volume_qty = candles
        .iter()
        .fold(0_u64, |sum, candle| sum.saturating_add(candle.volume_qty));
    let volume_gross_cents = candles.iter().fold(0_i64, |sum, candle| {
        sum.saturating_add(candle.volume_gross_cents)
    });
    let trades = candles.iter().fold(0_u64, |sum, candle| {
        sum.saturating_add(u64::from(candle.trades))
    });
    let quote = world.quote(&sku_id, None).map_err(ApiError::from)?;
    Ok(Json(CandlesResponse {
        sku: sku_id,
        interval: interval.as_str().to_string(),
        tick_ms,
        items: candles,
        reference_price_cents: quote.reference_price_cents,
        fvm_cents: quote.fvm_cents,
        limit,
        next_cursor,
        rollup_bucket_ticks: rollup_ticks.saturating_mul(base_interval_ticks),
        source_count,
        volume_qty,
        volume_gross_cents,
        trades,
        world_time_ms: world.world_time_ms,
    }))
}

fn parse_candle_cursor(query: &CandlesQuery) -> Result<Option<u64>, ApiError> {
    let Some(raw) = crate::routes::pagination::parse_cursor(
        query,
        "cursor",
        crate::routes::pagination::MAX_CURSOR_BYTES,
    )?
    else {
        return Ok(None);
    };
    let digits = raw.strip_prefix("t:").unwrap_or(&raw);
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ApiError::bad_request("invalid_request", "invalid cursor"));
    }
    digits
        .parse::<u64>()
        .map(Some)
        .map_err(|_| ApiError::bad_request("invalid_request", "invalid cursor"))
}

fn parse_rollup_param(raw: Option<&str>, key: &str) -> Result<Option<u64>, ApiError> {
    let Some(raw) = raw.map(str::trim) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    let value = raw
        .parse::<u64>()
        .map_err(|_| ApiError::bad_request("invalid_request", format!("invalid `{key}`")))?;
    if !(1..=10_000).contains(&value) {
        return Err(ApiError::bad_request(
            "invalid_request",
            "bucket_ticks must be within 1..=10000",
        ));
    }
    Ok(Some(value))
}

fn parse_rollup_ticks(query: &CandlesQuery) -> Result<u64, ApiError> {
    let bucket = parse_rollup_param(query.bucket_ticks.as_deref(), "bucket_ticks")?;
    let rollup = parse_rollup_param(query.rollup_ticks.as_deref(), "rollup_ticks")?;
    if let (Some(bucket), Some(rollup)) = (bucket, rollup)
        && bucket != rollup
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`bucket_ticks` and `rollup_ticks` must agree",
        ));
    }
    Ok(bucket.or(rollup).unwrap_or(1))
}
