//! Public Market movers read handler.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use domain::catalog::Sku;
use engine::market::MarketQuote;
use engine::valuation::TopOfBookSnapshot;
use serde::Deserialize;

use crate::dto::market::{MarketMover, MarketMoversResponse};
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::query_u64;
use crate::routes::pagination::QueryParamSource;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct MoversQuery {
    #[serde(default)]
    pub limit: Option<String>,
}

impl QueryParamSource for MoversQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            _ => None,
        }
    }
}

/// `GET /api/market/movers` — public top 24h gainers and losers for the ticker.
///
/// # Errors
///
/// Returns `400 invalid_request` for a non-integer `limit`.
pub async fn movers(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<MoversQuery>,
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
    let mut gainers: Vec<MoverCandidate<'_>> = Vec::new();
    let mut losers: Vec<MoverCandidate<'_>> = Vec::new();
    for sku in &state.catalog.skus {
        if !world.is_sku_tradable(&sku.id) {
            continue;
        }
        let Some(change) = world
            .change_24h_bps_for_sku(&sku.id)
            .map_err(ApiError::from)?
        else {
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
    let books = TopOfBookSnapshot::new(&world.market, None);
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
