//! Public catalog batch lookup: resolves multiple SKUs in one request so list
//! and news views do not issue one detail request per SKU.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;

use crate::dto::market::CatalogLookupResponse;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::optional_viewer;
use crate::routes::market::read_list::summary_for;
use crate::routes::pagination::QueryParamSource;
use crate::state::AppState;

/// Maximum number of SKUs accepted by one `/api/catalog/lookup` request.
pub(crate) const MAX_LOOKUP_SKUS: usize = 100;
/// Maximum raw `skus` query-string length accepted (defensive bound).
const MAX_SKUS_QUERY_BYTES: usize = 8_192;

/// Public catalog sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/catalog/lookup", get(lookup))
}

#[derive(Debug, Deserialize)]
pub struct CatalogLookupQuery {
    #[serde(default)]
    skus: Option<String>,
}

impl QueryParamSource for CatalogLookupQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "skus" => self.skus.as_deref(),
            _ => None,
        }
    }
}

/// Parses a comma-separated SKU list: trims tokens, rejects empty/blank tokens
/// and enforces the bounded SKU count. Duplicates are removed preserving
/// first-seen order.
///
/// # Errors
///
/// Returns `400 invalid_request` for missing/empty/malformed/oversized lists.
pub(crate) fn parse_sku_list(raw: &str) -> Result<Vec<String>, ApiError> {
    if raw.len() > MAX_SKUS_QUERY_BYTES {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("`skus` exceeds {MAX_SKUS_QUERY_BYTES} bytes"),
        ));
    }
    if raw.trim().is_empty() {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`skus` must not be empty",
        ));
    }
    let mut out = Vec::new();
    for token in raw.split(',') {
        let value = token.trim();
        if value.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_request",
                "`skus` contains an empty SKU id",
            ));
        }
        if !out.iter().any(|existing: &String| existing == value) {
            if out.len() >= MAX_LOOKUP_SKUS {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("`skus` accepts at most {MAX_LOOKUP_SKUS} unique SKUs"),
                ));
            }
            out.push(value.to_string());
        }
    }
    Ok(out)
}

/// `GET /api/catalog/lookup?skus=a,b,c` — public bounded batch lookup
/// returning market summary cards for known tradable SKUs (max 100 unique
/// SKUs); unknown and non-tradable SKUs are reported in `missing`.
/// Optional session cookie applies own-quote-excluded FVM like the market
/// summary routes.
///
/// # Errors
///
/// Returns `400 invalid_request` for a missing, empty, malformed or oversized
/// `skus` list.
pub async fn lookup(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<CatalogLookupQuery>,
) -> Result<Response, ApiError> {
    let raw = query.skus.as_deref().ok_or_else(|| {
        ApiError::bad_request("invalid_request", "missing required `skus` query parameter")
    })?;
    let requested = parse_sku_list(raw)?;
    let index = state.catalog_lookup();
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let etag = EtagBuilder::new("catalog.lookup")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .field("skus", requested.join(","))
        .opt_field("viewer", viewer.clone())
        .finish();
    let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let books = engine::valuation::TopOfBookSnapshot::new(&world.market, viewer.as_deref());
    let mut items = Vec::new();
    let mut missing = Vec::new();
    let cheapest_asks = crate::routes::market::read_list::cheapest_asks_by_sku(&world);
    for sku_id in requested {
        if let Some(sku) = index.sku(&sku_id)
            && world.is_sku_tradable(&sku.id)
        {
            let cheapest_ask = cheapest_asks.get(sku.id.as_str()).copied();
            items.push(summary_for(
                index,
                &world,
                sku,
                viewer.as_deref(),
                &books,
                cheapest_ask,
            )?);
        } else {
            missing.push(sku_id);
        }
    }
    Ok(with_cache_headers(
        Json(CatalogLookupResponse {
            items,
            missing,
            revision: world.revision,
            world_time_ms: world.world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}
