use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};

use crate::dto::screener::{ScreenerResponse, ScreenerRow, ScreenerScreenResult};
use crate::error::ApiError;
use crate::http_cache::{CacheMeta, not_modified, with_cache_headers};
use crate::routes::market::optional_viewer;
use crate::state::AppState;

use super::evaluate::{compare_rows, conditions_match, row_matches_search};
use super::query::parse_query;
use super::snapshot::{cached_snapshot, screener_etag};
use super::{MAX_RETURNED_SCREEN_SKUS, TOP_VOLUME};

/// `GET /api/screener` — public compact full-catalog Screener query.
///
/// Optional session cookie applies own-quote-excluded FVM like the market
/// summary routes. The compact row snapshot is cached per world
/// revision/time/viewer (`ScreenerCache`), while conditions, search, sorting,
/// pagination and saved-screen summaries evaluate against the cache outside
/// the world lock.
///
/// # Errors
///
/// Returns structured `400 invalid_request` / `invalid_sort` for bad query
/// parameters and `500 internal_error` on read-model failures.
#[allow(clippy::too_many_lines)]
pub async fn query(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(raw_query): Query<BTreeMap<String, String>>,
) -> Result<Response, ApiError> {
    let parsed = parse_query(&raw_query)?;
    let (rows, consensus_count, revision, world_time_ms, cache) = {
        let world = state.world.lock().await;
        let viewer = optional_viewer(&state, &headers, &world);
        let revision = world.revision;
        let world_time_ms = world.world_time_ms;
        let etag = screener_etag(&state, &world, viewer.as_deref(), &parsed);
        let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
        if let Some(response) = not_modified(&headers, &cache) {
            return Ok(response);
        }
        let (rows, consensus_count) =
            cached_snapshot(&state, &world, revision, world_time_ms, viewer.as_deref())?;
        (rows, consensus_count, revision, world_time_ms, cache)
    };

    let mut matching: Vec<&ScreenerRow> = rows
        .iter()
        .filter(|row| conditions_match(row, &parsed.conditions, parsed.logic))
        .filter(|row| {
            parsed
                .search
                .as_deref()
                .is_none_or(|needle| row_matches_search(row, needle))
        })
        .collect();
    if matches!(parsed.sort.as_str(), "biggest_discount" | "below_steam") {
        matching.retain(|row| {
            row.discount_vs_reference_bps
                .is_some_and(|discount| discount > 0)
        });
    }
    if parsed.sort != TOP_VOLUME {
        matching.sort_by(|a, b| compare_rows(a, b, &parsed.sort));
    }
    let total = matching.len();
    let total_pages = total.div_ceil(parsed.per_page).max(1);
    let start = parsed
        .page
        .saturating_sub(1)
        .saturating_mul(parsed.per_page);
    let items = matching
        .into_iter()
        .skip(start)
        .take(parsed.per_page)
        .cloned()
        .collect();

    let mut sku_budget = MAX_RETURNED_SCREEN_SKUS;
    let mut screens = Vec::with_capacity(parsed.screens.len());
    for screen in &parsed.screens {
        let mut matching_count = 0usize;
        let mut skus = screen.include_skus.then(Vec::new);
        for row in rows.iter() {
            if conditions_match(row, &screen.conditions, screen.logic) {
                matching_count += 1;
                if let Some(skus) = &mut skus
                    && sku_budget > 0
                {
                    skus.push(row.sku.clone());
                    sku_budget -= 1;
                }
            }
        }
        let skus_truncated = skus
            .as_ref()
            .is_some_and(|skus| skus.len() < matching_count);
        screens.push(ScreenerScreenResult {
            id: screen.id.clone(),
            total: matching_count,
            skus,
            skus_truncated,
        });
    }

    Ok(with_cache_headers(
        Json(ScreenerResponse {
            items,
            total,
            page: parsed.page,
            per_page: parsed.per_page,
            total_pages,
            market_count: rows.len(),
            consensus_count,
            screens,
            revision,
            world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}
