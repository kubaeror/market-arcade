use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use engine::valuation::{TopOfBookSnapshot, mul_div_sat};
use engine::vault::vault_list_key;

use crate::dto::vault::VaultItemsResponse;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::http_cache::{CacheMeta, not_modified, with_cache_headers};
use crate::routes::market::optional_viewer;
use crate::state::AppState;

use super::filters::{VaultListQuery, parse_filters};
use super::shared::{VaultListRow, list_etag, preview_instances_by_sku, summary_for};

/// `GET /api/vault/items` — public storefront list with filters, sorting and
/// pagination. An optional session cookie selects viewer difficulty prices.
///
/// # Errors
///
/// Returns `400 invalid_sort`/`invalid_request` for malformed query params.
#[allow(clippy::too_many_lines)]
pub async fn list_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<VaultListQuery>,
) -> Result<Response, ApiError> {
    let filters = parse_filters(&query)?;
    if let Some(categories) = &filters.categories {
        for category in categories {
            if !state
                .catalog
                .categories
                .iter()
                .any(|entry| &entry.id == category)
            {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("unknown category `{category}`"),
                ));
            }
        }
    }
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let cache = CacheMeta::optional_viewer(
        list_etag(&state, &world, viewer.as_deref(), &filters),
        viewer.is_some(),
    );
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let index = state.catalog_lookup();
    let books = TopOfBookSnapshot::new(&world.market, viewer.as_deref());
    let previews = preview_instances_by_sku(&world);
    let needs_quote = filters.only_sale
        || filters.min_price.is_some()
        || filters.max_price.is_some()
        || filters.min_discount_bps.is_some()
        || filters.below_steam
        || filters.sort != "name";
    let mut candidates = Vec::new();
    for sku in &state.catalog.skus {
        if !world.is_sku_retail_sellable(&sku.id) {
            continue;
        }
        if let Some(category) = &filters.category
            && &sku.category != category
        {
            continue;
        }
        if let Some(categories) = &filters.categories
            && !categories.iter().any(|category| category == &sku.category)
        {
            continue;
        }
        if let Some(rarity) = &filters.rarity
            && &sku.rarity != rarity
        {
            continue;
        }
        if let Some(wear) = &filters.wear
            && sku.wear.as_deref() != Some(wear.as_str())
        {
            continue;
        }
        if let Some(edition) = &filters.edition
            && sku.edition.as_deref() != Some(edition.as_str())
        {
            continue;
        }
        let base = index.base(sku.base_id.as_str());
        if let Some(collection) = &filters.collection
            && base.and_then(|b| b.collection.as_deref()) != Some(collection.as_str())
        {
            continue;
        }
        if let Some(search) = &filters.search {
            let name = sku.display_name.to_lowercase();
            let base_name = base
                .map_or_else(|| sku.base_id.clone(), |b| b.name.clone())
                .to_lowercase();
            if !name.contains(search)
                && !base_name.contains(search)
                && !sku.id.to_lowercase().contains(search)
            {
                continue;
            }
        }
        if filters.in_stock && world.vault_stock_units(&sku.id) == 0 {
            continue;
        }
        if let Some(intake_state) = &filters.intake_state {
            let current = world.vault_effective_sku_state(&sku.id).intake_state;
            if current.as_str() != intake_state {
                continue;
            }
        }
        candidates.push(sku);
    }
    let start = filters.offset;
    let (page_items, total, total_pages) = if needs_quote {
        let mut rows: Vec<VaultListRow<'_>> = Vec::with_capacity(candidates.len());
        let positive_discount_only =
            filters.below_steam || matches!(filters.sort.as_str(), "discount" | "below_steam");
        for sku in candidates {
            let key = vault_list_key(&world, &sku.id, viewer.as_deref()).map_err(ApiError::from)?;
            if filters.only_sale && !key.has_promo {
                continue;
            }
            let reference = key.reference_price_cents.max(1);
            let discount_bps =
                mul_div_sat(reference.saturating_sub(key.sale_cents), 10_000, reference);
            if positive_discount_only && discount_bps <= 0 {
                continue;
            }
            if let Some(min_price) = filters.min_price
                && key.sale_cents < min_price
            {
                continue;
            }
            if let Some(max_price) = filters.max_price
                && key.sale_cents > max_price
            {
                continue;
            }
            if let Some(min_discount) = filters.min_discount_bps
                && discount_bps < min_discount
            {
                continue;
            }
            rows.push(VaultListRow {
                sku,
                key,
                discount_bps,
            });
        }
        rows.sort_by(|a, b| {
            let ordering = match filters.sort.as_str() {
                "price_asc" => a.key.sale_cents.cmp(&b.key.sale_cents),
                "price_desc" => b.key.sale_cents.cmp(&a.key.sale_cents),
                "discount" | "below_steam" => b.discount_bps.cmp(&a.discount_bps),
                "demand" => b.key.demand_score_bps.cmp(&a.key.demand_score_bps),
                "stock" => b.key.stock_units.cmp(&a.key.stock_units),
                "buyback" => b.key.buyback_cents.cmp(&a.key.buyback_cents),
                "promo" => b
                    .key
                    .has_promo
                    .cmp(&a.key.has_promo)
                    .then_with(|| b.discount_bps.cmp(&a.discount_bps)),
                "price_to_steam_asc" => {
                    let lhs = i128::from(a.key.sale_cents)
                        * i128::from(b.key.reference_price_cents.max(1));
                    let rhs = i128::from(b.key.sale_cents)
                        * i128::from(a.key.reference_price_cents.max(1));
                    lhs.cmp(&rhs)
                }
                _ => a.sku.display_name.cmp(&b.sku.display_name),
            };
            ordering.then_with(|| a.sku.id.cmp(&b.sku.id))
        });
        let total = rows.len();
        let start = start.min(total);
        let end = start.saturating_add(filters.per_page).min(total);
        let total_pages = total.div_ceil(filters.per_page).max(1);
        let mut page_items = Vec::with_capacity(end.saturating_sub(start));
        for row in rows.iter().take(end).skip(start) {
            let virtual_preview;
            let preview = if let Some(preview) = previews.get(row.sku.id.as_str()) {
                Some(*preview)
            } else if world.vault_virtual_stock_enabled() {
                virtual_preview = world
                    .vault_available_offer_instances(&row.sku.id)
                    .into_iter()
                    .next();
                virtual_preview.as_ref()
            } else {
                None
            };
            page_items.push(summary_for(
                index,
                &world,
                row.sku,
                viewer.as_deref(),
                &books,
                preview,
            )?);
        }
        (page_items, total, total_pages)
    } else {
        let total = candidates.len();
        let start = start.min(total);
        let end = start.saturating_add(filters.per_page).min(total);
        let total_pages = total.div_ceil(filters.per_page).max(1);
        candidates.sort_by(|a, b| {
            a.display_name
                .cmp(&b.display_name)
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut page_items = Vec::with_capacity(end.saturating_sub(start));
        for sku in candidates.into_iter().skip(start).take(end - start) {
            let virtual_preview;
            let preview = if let Some(preview) = previews.get(sku.id.as_str()) {
                Some(*preview)
            } else if world.vault_virtual_stock_enabled() {
                virtual_preview = world
                    .vault_available_offer_instances(&sku.id)
                    .into_iter()
                    .next();
                virtual_preview.as_ref()
            } else {
                None
            };
            page_items.push(summary_for(
                index,
                &world,
                sku,
                viewer.as_deref(),
                &books,
                preview,
            )?);
        }
        (page_items, total, total_pages)
    };
    let effective_start = start.min(total);
    let next_cursor = (effective_start.saturating_add(filters.per_page) < total).then(|| {
        crate::routes::pagination::encode_offset_cursor(effective_start + filters.per_page)
    });
    Ok(with_cache_headers(
        Json(VaultItemsResponse {
            items: page_items,
            total,
            page: filters.page,
            per_page: filters.per_page,
            total_pages,
            next_cursor,
            revision: world.revision,
            world_time_ms: world.world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}
