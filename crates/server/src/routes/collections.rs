//! Public collection album routes: catalog-derived collection cards, detail
//! item lists and optional active-session ownership progress.

use std::collections::BTreeMap;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use engine::world::World;

use crate::catalog_index::{
    CatalogIndex, CollectionCatalogCategory, CollectionCatalogEntry, CollectionCatalogItem,
};
use crate::dto::collections::{
    CollectionAlbumProgress, CollectionCategoryBreakdown, CollectionDetailResponse, CollectionItem,
    CollectionPreviewItem, CollectionProgress, CollectionSummary, CollectionsResponse,
};
use crate::error::ApiError;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::optional_viewer;
use crate::state::AppState;

/// Collections sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/collections", get(list))
        .route("/collections/{id}", get(detail))
}

fn unknown_collection(id: &str) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "collection_not_found",
        format!("Unknown collection `{id}`"),
    )
}

/// Aggregates viewer-owned units per collection base item id.
///
/// Ownership is matched strictly by `owner_id == viewer`; bot, house and other
/// profile holdings never contribute. Stack quantities are summed while unique
/// instances count one unit each.
fn owned_units_by_base(index: &CatalogIndex, world: &World, viewer: &str) -> BTreeMap<String, u64> {
    let mut by_base: BTreeMap<String, u64> = BTreeMap::new();
    for instance in world.owned_instances(viewer) {
        let Some(sku) = index.sku(instance.sku.as_str()) else {
            continue;
        };
        let Some(base) = index.base(sku.base_id.as_str()) else {
            continue;
        };
        if !index.has_collection_membership(base.id.as_str()) {
            continue;
        }
        let entry = by_base.entry(base.id.clone()).or_insert(0);
        *entry = entry.saturating_add(1);
    }
    for stack in world.owned_stacks(viewer) {
        if stack.qty == 0 {
            continue;
        }
        let Some(sku) = index.sku(stack.sku.as_str()) else {
            continue;
        };
        let Some(base) = index.base(sku.base_id.as_str()) else {
            continue;
        };
        if !index.has_collection_membership(base.id.as_str()) {
            continue;
        }
        let entry = by_base.entry(base.id.clone()).or_insert(0);
        *entry = entry.saturating_add(stack.qty);
    }
    by_base
}

fn completion_bps(owned: usize, total: usize) -> u32 {
    if total == 0 {
        return 0;
    }
    let owned = u64::try_from(owned).unwrap_or(u64::MAX);
    let total = u64::try_from(total).unwrap_or(u64::MAX);
    let bps = owned.saturating_mul(10_000).saturating_add(total / 2) / total;
    u32::try_from(bps.min(10_000)).unwrap_or(10_000)
}

fn collection_progress(
    entry: &CollectionCatalogEntry,
    owned_by_base: &BTreeMap<String, u64>,
) -> CollectionProgress {
    let total_distinct = entry.items.len();
    let mut owned_distinct = 0usize;
    let mut owned_units = 0u64;
    for item in &entry.items {
        let units = owned_by_base
            .get(item.base_id.as_str())
            .copied()
            .unwrap_or(0);
        if units > 0 {
            owned_distinct += 1;
            owned_units = owned_units.saturating_add(units);
        }
    }
    CollectionProgress {
        owned_distinct,
        total_distinct,
        owned_units,
        completion_bps: completion_bps(owned_distinct, total_distinct),
        completed: total_distinct > 0 && owned_distinct == total_distinct,
    }
}

fn category_breakdown(
    categories: &[CollectionCatalogCategory],
) -> Vec<CollectionCategoryBreakdown> {
    categories
        .iter()
        .map(|category| CollectionCategoryBreakdown {
            category: category.category.clone(),
            category_name: category.category_name.clone(),
            count: category.count,
        })
        .collect()
}

fn preview_item(item: &CollectionCatalogItem) -> CollectionPreviewItem {
    CollectionPreviewItem {
        base_id: item.base_id.clone(),
        name: item.name.clone(),
        image: item.image.clone(),
        category: item.category.clone(),
        rarity: item.rarity.clone(),
        rarity_name: item.rarity_name.clone(),
        rarity_color: item.rarity_color.clone(),
    }
}

fn collection_summary(
    entry: &CollectionCatalogEntry,
    owned_by_base: Option<&BTreeMap<String, u64>>,
) -> (CollectionSummary, Option<CollectionProgress>) {
    let progress = owned_by_base.map(|owned| collection_progress(entry, owned));
    let summary = CollectionSummary {
        id: entry.id.clone(),
        name: entry.name.clone(),
        release_date: entry.release_date.clone(),
        item_count: entry.items.len(),
        categories: category_breakdown(&entry.categories),
        preview_items: entry.preview_items.iter().map(preview_item).collect(),
        progress: progress.clone(),
    };
    (summary, progress)
}

/// `GET /api/collections` — public collection album with optional active
/// session ownership progress.
///
/// # Errors
///
/// Returns structured errors only for unexpected encoding failures.
pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let etag = EtagBuilder::new("collections.list")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field("viewer", viewer.clone())
        .finish();
    let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let index = state.catalog_lookup();
    let owned = viewer
        .as_deref()
        .map(|viewer| owned_units_by_base(index, &world, viewer));
    let mut items = Vec::with_capacity(index.collection_catalog().len());
    let mut total_distinct = 0usize;
    let mut owned_distinct = 0usize;
    let mut owned_units = 0u64;
    let mut started_count = 0usize;
    let mut completed_count = 0usize;
    for entry in index.collection_catalog() {
        let (summary, progress) = collection_summary(entry, owned.as_ref());
        if let Some(progress) = progress {
            total_distinct = total_distinct.saturating_add(progress.total_distinct);
            owned_distinct = owned_distinct.saturating_add(progress.owned_distinct);
            owned_units = owned_units.saturating_add(progress.owned_units);
            if progress.owned_distinct > 0 {
                started_count += 1;
            }
            if progress.completed {
                completed_count += 1;
            }
        }
        items.push(summary);
    }
    let viewer_progress = owned.as_ref().map(|_| CollectionAlbumProgress {
        started_count,
        completed_count,
        owned_distinct,
        total_distinct,
        owned_units,
        completion_bps: completion_bps(owned_distinct, total_distinct),
    });
    Ok(with_cache_headers(
        Json(CollectionsResponse {
            total: items.len(),
            items,
            viewer_progress,
            revision: world.revision,
            world_time_ms: world.world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}

/// `GET /api/collections/{id}` — public collection detail with member items
/// and optional active-session ownership status per item.
///
/// # Errors
///
/// Returns `404 collection_not_found` for unknown collection ids.
pub async fn detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(collection_id): Path<String>,
) -> Result<Response, ApiError> {
    let index = state.catalog_lookup();
    let Some(entry) = index.collection_entry(&collection_id) else {
        return Err(unknown_collection(&collection_id));
    };
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let etag = EtagBuilder::new("collections.detail")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .field("collection", entry.id.as_str())
        .opt_field("viewer", viewer.clone())
        .finish();
    let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let owned = viewer
        .as_deref()
        .map(|viewer| owned_units_by_base(index, &world, viewer));
    let progress = owned
        .as_ref()
        .map(|owned| collection_progress(entry, owned));
    let items = entry
        .items
        .iter()
        .map(|item| {
            let units = owned
                .as_ref()
                .and_then(|owned| owned.get(item.base_id.as_str()).copied())
                .unwrap_or(0);
            CollectionItem {
                base_id: item.base_id.clone(),
                name: item.name.clone(),
                item_type: item.item_type.clone(),
                category: item.category.clone(),
                category_name: entry
                    .categories
                    .iter()
                    .find(|category| category.category == item.category)
                    .map_or_else(
                        || item.category.clone(),
                        |category| category.category_name.clone(),
                    ),
                rarity: item.rarity.clone(),
                rarity_name: item.rarity_name.clone(),
                rarity_color: item.rarity_color.clone(),
                image: item.image.clone(),
                owned: units > 0,
                owned_units: units,
            }
        })
        .collect();
    Ok(with_cache_headers(
        Json(CollectionDetailResponse {
            id: entry.id.clone(),
            name: entry.name.clone(),
            release_date: entry.release_date.clone(),
            item_count: entry.items.len(),
            categories: category_breakdown(&entry.categories),
            progress,
            items,
            revision: world.revision,
            world_time_ms: world.world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}
