//! Public Market read routes: item list/detail, book, trades and candles.

use std::collections::BTreeMap;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain::catalog::Sku;
use engine::market::{CandleInterval, MARKET_DEPTH_MAX_LEVELS, MarketQuote};
use engine::tape::TapeFilter;
use engine::valuation::TopOfBookSnapshot;

use crate::dto::market::{
    CandlesResponse, FacetCategory, FacetOptionCount, FacetRarity, MarketFacetsResponse,
    MarketItemDetail, MarketMover, MarketMoversResponse, MarketVariantSummary, OrderBookResponse,
    TapeResponse,
};
use crate::error::ApiError;
use crate::http_cache::{CacheMeta, EtagBuilder, body_etag, not_modified, with_cache_headers};
use crate::routes::market::{optional_viewer, query_u64, sku_not_found};
use crate::state::AppState;

use super::read_list::{cheapest_asks_by_sku, summary_for};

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
    Query(query): Query<BTreeMap<String, String>>,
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
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<TapeResponse>, ApiError> {
    if state.catalog_lookup().sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let world = state.world.lock().await;
    if !world.is_sku_tradable(&sku_id) {
        return Err(sku_not_found(&sku_id));
    }
    let filter = super::tape::parse_tape_filter(&query, Some(sku_id))?;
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
    if state.catalog_lookup().sku(&sku_id).is_none() {
        return Err(sku_not_found(&sku_id));
    }
    let world = state.world.lock().await;
    if !world.is_sku_tradable(&sku_id) {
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

fn humanize_tag_value(value: &str) -> String {
    value
        .split('_')
        .filter(|token| !token.is_empty())
        .map(|token| {
            if token.chars().all(|ch| ch.is_ascii_digit()) {
                token.to_string()
            } else {
                let mut chars = token.chars();
                chars.next().map_or_else(String::new, |first| {
                    let mut word = first.to_ascii_uppercase().to_string();
                    word.push_str(&chars.as_str().to_ascii_lowercase());
                    word
                })
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn sorted_facet_options(counts: BTreeMap<&str, usize>) -> Vec<FacetOptionCount> {
    let mut options: Vec<FacetOptionCount> = counts
        .into_iter()
        .map(|(id, count)| FacetOptionCount {
            id: id.to_string(),
            name: humanize_tag_value(id),
            count,
        })
        .collect();
    options.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));
    options
}

/// `GET /api/market/facets` — public filter vocabulary derived from catalog.
/// Returns a strong `ETag` and `304 Not Modified` for matching
/// `If-None-Match` requests.
#[allow(clippy::too_many_lines)]
pub async fn facets(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let catalog = &state.catalog;
    let mut category_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut rarity_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut wear_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut edition_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut collection_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut sticker_type_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut sticker_effect_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut tournament_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut team_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let world = state.world.lock().await;
    let mut total_skus = 0usize;
    let base_collection: BTreeMap<&str, Option<&str>> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base.collection.as_deref()))
        .collect();
    for sku in &catalog.skus {
        if !world.is_sku_tradable(&sku.id) {
            continue;
        }
        total_skus += 1;
        *category_counts.entry(sku.category.as_str()).or_insert(0) += 1;
        *rarity_counts.entry(sku.rarity.as_str()).or_insert(0) += 1;
        if let Some(wear) = sku.wear.as_deref() {
            *wear_counts.entry(wear).or_insert(0) += 1;
        }
        if let Some(edition) = sku.edition.as_deref() {
            *edition_counts.entry(edition).or_insert(0) += 1;
        }
        if let Some(Some(collection)) = base_collection.get(sku.base_id.as_str()) {
            *collection_counts.entry(collection).or_insert(0) += 1;
        }
        for tag in &sku.tags {
            if let Some(value) = tag.strip_prefix("sticker_type:") {
                *sticker_type_counts.entry(value).or_insert(0) += 1;
            } else if let Some(value) = tag.strip_prefix("effect:") {
                *sticker_effect_counts.entry(value).or_insert(0) += 1;
            } else if let Some(value) = tag.strip_prefix("tournament:") {
                *tournament_counts.entry(value).or_insert(0) += 1;
            } else if let Some(value) = tag.strip_prefix("team:") {
                *team_counts.entry(value).or_insert(0) += 1;
            }
        }
    }
    let categories = catalog
        .categories
        .iter()
        .map(|category| FacetCategory {
            id: category.id.clone(),
            name: category.name.clone(),
            slug: category.slug.clone(),
            order: category.order,
            count: category_counts
                .get(category.id.as_str())
                .copied()
                .unwrap_or(0),
        })
        .collect();
    let rarities = catalog
        .rarities
        .iter()
        .map(|rarity| FacetRarity {
            id: rarity.id.clone(),
            name: rarity.name.clone(),
            color: rarity.color.clone(),
            tier: rarity.tier,
            count: rarity_counts.get(rarity.id.as_str()).copied().unwrap_or(0),
        })
        .collect();
    let collections = catalog
        .collections
        .iter()
        .map(|collection| FacetOptionCount {
            id: collection.id.clone(),
            name: collection.name.clone(),
            count: collection_counts
                .get(collection.id.as_str())
                .copied()
                .unwrap_or(0),
        })
        .collect();
    let wear_labels = [
        ("fn", "Factory New"),
        ("mw", "Minimal Wear"),
        ("ft", "Field-Tested"),
        ("ww", "Well-Worn"),
        ("bs", "Battle-Scarred"),
    ];
    let wears = wear_labels
        .into_iter()
        .map(|(id, name)| FacetOptionCount {
            id: id.to_string(),
            name: name.to_string(),
            count: wear_counts.get(id).copied().unwrap_or(0),
        })
        .collect();
    let edition_labels = [
        ("normal", "Normal"),
        ("stattrak", "StatTrak™"),
        ("souvenir", "Souvenir"),
    ];
    let editions = edition_labels
        .into_iter()
        .map(|(id, name)| FacetOptionCount {
            id: id.to_string(),
            name: name.to_string(),
            count: edition_counts.get(id).copied().unwrap_or(0),
        })
        .collect();
    let response = MarketFacetsResponse {
        categories,
        rarities,
        collections,
        wears,
        editions,
        sticker_types: sorted_facet_options(sticker_type_counts),
        sticker_effects: sorted_facet_options(sticker_effect_counts),
        tournaments: sorted_facet_options(tournament_counts),
        teams: sorted_facet_options(team_counts),
        total_skus,
        catalog_version: catalog.catalog_version.clone(),
    };
    let body = match serde_json::to_vec(&response) {
        Ok(body) => body,
        Err(err) => {
            tracing::error!(?err, "failed to encode market facets");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let cache = CacheMeta::public(body_etag(&body));
    if let Some(response) = not_modified(&headers, &cache) {
        return response;
    }
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    with_cache_headers(response, &cache)
}

/// `GET /api/market/movers` — public top 24h gainers and losers for the ticker.
///
/// # Errors
///
/// Returns `400 invalid_request` for a non-integer `limit`.
pub async fn movers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Response, ApiError> {
    let limit = usize::try_from(query_u64(&query, "limit")?.unwrap_or(6).clamp(1, 20)).unwrap_or(6);
    let world = state.world.lock().await;
    let etag = EtagBuilder::new("market.movers")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .field("limit", limit.to_string())
        .finish();
    let cache = CacheMeta::public(etag);
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let books = TopOfBookSnapshot::new(&world.market, None);
    let mut gainers: Vec<MoverCandidate<'_>> = Vec::new();
    let mut losers: Vec<MoverCandidate<'_>> = Vec::new();
    for sku in &state.catalog.skus {
        if !world.is_sku_tradable(&sku.id) {
            continue;
        }
        let lite = world
            .quote_lite_with_book(&sku.id, None, &books)
            .map_err(ApiError::from)?;
        let Some(change) = lite.change_24h_bps else {
            continue;
        };
        if change > 0 {
            gainers.push(MoverCandidate {
                sku,
                change_24h_bps: change,
            });
        } else if change < 0 {
            losers.push(MoverCandidate {
                sku,
                change_24h_bps: change,
            });
        }
    }
    gainers.sort_by(|a, b| {
        b.change_24h_bps
            .cmp(&a.change_24h_bps)
            .then_with(|| a.sku.id.cmp(&b.sku.id))
    });
    gainers.truncate(limit);
    losers.sort_by(|a, b| {
        a.change_24h_bps
            .cmp(&b.change_24h_bps)
            .then_with(|| a.sku.id.cmp(&b.sku.id))
    });
    losers.truncate(limit);
    let to_row = |candidate: &MoverCandidate<'_>| -> Result<MarketMover, ApiError> {
        let quote = world
            .quote_with_book(&candidate.sku.id, None, &books)
            .map_err(ApiError::from)?;
        let sku = candidate.sku;
        Ok(mover_from_quote(sku, quote))
    };
    let gainers = gainers.iter().map(to_row).collect::<Result<Vec<_>, _>>()?;
    let losers = losers.iter().map(to_row).collect::<Result<Vec<_>, _>>()?;
    Ok(with_cache_headers(
        Json(MarketMoversResponse {
            limit,
            gainers,
            losers,
            revision: world.revision,
            world_time_ms: world.world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}

struct MoverCandidate<'a> {
    sku: &'a Sku,
    change_24h_bps: i64,
}

fn mover_from_quote(sku: &Sku, quote: MarketQuote) -> MarketMover {
    MarketMover {
        sku: sku.id.clone(),
        name: sku.display_name.clone(),
        category: sku.category.clone(),
        rarity: sku.rarity.clone(),
        image: sku.image.clone(),
        price_cents: quote.last_price_cents.unwrap_or(quote.fvm_cents),
        last_price_cents: quote.last_price_cents,
        fvm_cents: quote.fvm_cents,
        reference_price_cents: quote.reference_price_cents,
        change_24h_bps: quote.change_24h_bps,
        change_7d_bps: quote.change_7d_bps,
        volume_24h_qty: quote.volume_24h_qty,
        sparkline: quote.sparkline,
    }
}
