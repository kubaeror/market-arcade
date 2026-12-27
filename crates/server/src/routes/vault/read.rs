//! Public VAULT730 reads: item list/detail, intake and promos.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use domain::catalog::Sku;
use domain::enums::TradePlatform;
use engine::inventory::ItemInstance;
use engine::items::stickers::sticker_previews_for_legal_instance;
use engine::tape::TapeFilter;
use engine::valuation::{TopOfBookSnapshot, mul_div_sat};
use engine::vault::{
    IntakeState, MAX_VAULT_OFFERS, VaultListKey, sku_bulk_purchasable, sku_is_floatless_unique,
    sku_quote, vault_list_key, vault_offer_id_for_instance,
};
use engine::world::World;

use crate::catalog_index::CatalogIndex;
use crate::dto::vault::{
    VaultCategorySummary, VaultInstanceSummary, VaultIntakeResponse, VaultIntakeSkuSummary,
    VaultItemDetail, VaultItemSummary, VaultItemsResponse, VaultVariantSummary,
};
use crate::error::ApiError;
use crate::float_view::FloatViewFields;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::{optional_viewer, sku_not_found};
use crate::state::AppState;

mod filters;
use filters::parse_filters;

fn list_etag(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
    filters: &filters::ListFilters,
) -> String {
    let categories = filters.categories.as_ref().map(|list| {
        let mut sorted = list.clone();
        sorted.sort();
        sorted.join(",")
    });
    EtagBuilder::new("vault.items")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field("viewer", viewer)
        .opt_field("category", filters.category.clone())
        .opt_field("categories", categories)
        .opt_field("rarity", filters.rarity.clone())
        .opt_field("collection", filters.collection.clone())
        .opt_field("wear", filters.wear.clone())
        .opt_field("edition", filters.edition.clone())
        .opt_field("search", filters.search.clone())
        .opt_field("min_price", filters.min_price.map(|v| v.to_string()))
        .opt_field("max_price", filters.max_price.map(|v| v.to_string()))
        .opt_field(
            "min_discount_bps",
            filters.min_discount_bps.map(|v| v.to_string()),
        )
        .bool_field("only_sale", filters.only_sale)
        .bool_field("below_steam", filters.below_steam)
        .bool_field("in_stock", filters.in_stock)
        .opt_field("intake_state", filters.intake_state.clone())
        .field("sort", filters.sort.as_str())
        .field("page", filters.page.to_string())
        .field("per_page", filters.per_page.to_string())
        .field("offset", filters.offset.to_string())
        .opt_field("cursor", filters.cursor.clone())
        .finish()
}

struct VaultListRow<'a> {
    sku: &'a Sku,
    key: VaultListKey,
    discount_bps: i64,
}

fn preview_instances_by_sku(world: &World) -> BTreeMap<&str, &ItemInstance> {
    let mut previews: BTreeMap<&str, &ItemInstance> = BTreeMap::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id != engine::vault::HOUSE_RETAIL_ACTOR
            || instance.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
            || instance.is_escrowed()
        {
            continue;
        }
        previews
            .entry(instance.sku.as_str())
            .and_modify(|current| {
                if instance.id < current.id {
                    *current = instance;
                }
            })
            .or_insert(instance);
    }
    previews
}

fn summary_for(
    index: &CatalogIndex,
    world: &World,
    sku: &Sku,
    viewer: Option<&str>,
    books: &TopOfBookSnapshot,
    preview_instance: Option<&ItemInstance>,
) -> Result<VaultItemSummary, ApiError> {
    let quote = world
        .quote_with_book(&sku.id, viewer, books)
        .map_err(ApiError::from)?;
    let vault_quote = sku_quote(world, &sku.id, viewer).map_err(ApiError::from)?;
    let offer_book = world
        .vault_offer_book(&sku.id, viewer)
        .map_err(ApiError::from)?;
    let base = index.base(sku.base_id.as_str());
    let category_name = index
        .category(sku.category.as_str())
        .map_or_else(|| sku.category.clone(), |category| category.name.clone());
    let rarity = index.rarity(sku.rarity.as_str());
    let collection_id = base.and_then(|base| base.collection.clone());
    let collection_name = collection_id
        .as_deref()
        .and_then(|id| index.collection_name(id))
        .map(str::to_string);
    let reference = quote.reference_price_cents.max(1);
    let discount_vs_reference_bps = mul_div_sat(
        reference.saturating_sub(vault_quote.sale_cents),
        10_000,
        reference,
    );
    let meta = world.catalog.sku(&sku.id);
    let floatless = meta.is_some_and(sku_is_floatless_unique);
    let bulk_purchasable = meta.is_some_and(sku_bulk_purchasable);
    let raw_preview_float = preview_instance.map(|instance| instance.float_micro);
    let preview_float = FloatViewFields::for_sku(
        raw_preview_float,
        meta,
        sku.min_float_micro,
        sku.max_float_micro,
    );
    let preview_float_micro = preview_float.display_float_micro(raw_preview_float);
    Ok(VaultItemSummary {
        sku: sku.id.clone(),
        base_id: sku.base_id.clone(),
        name: sku.display_name.clone(),
        base_name: base.map_or_else(|| sku.base_id.clone(), |item| item.name.clone()),
        category: sku.category.clone(),
        category_name,
        rarity: sku.rarity.clone(),
        rarity_name: rarity.map_or_else(|| sku.rarity.clone(), |r| r.name.clone()),
        rarity_color: rarity.map_or_else(|| "#8b8b8b".to_string(), |r| r.color.clone()),
        collection: collection_id,
        collection_name,
        wear: sku.wear.clone(),
        wear_name: sku.wear_name.clone(),
        edition: sku.edition.clone(),
        kind: sku.kind.clone(),
        stackable: sku.stackable,
        floatless,
        bulk_purchasable,
        image: sku.image.clone(),
        liquidity_tier: sku.liquidity_tier.clone(),
        tags: sku.tags.clone(),
        provenance_class: sku.provenance_class.clone(),
        provenance_eligible: sku.provenance_eligible,
        reference_price_cents: quote.reference_price_cents,
        fvm_cents: quote.fvm_cents,
        sale_cents: vault_quote.sale_cents,
        buyback_cents: vault_quote.buyback_cents,
        buyback_available: vault_quote.buyback_cents.is_some(),
        stock_units: vault_quote.stock_units,
        soft_cap_units: vault_quote.soft_cap_units,
        hard_cap_units: vault_quote.hard_cap_units,
        target_units_micro: vault_quote.target_units_micro,
        stock_health_bps: vault_quote.stock_health_bps,
        days_of_supply: vault_quote.days_of_supply,
        intake_state: vault_quote.intake_state.as_str().to_string(),
        category_state: vault_quote.category_state.as_str().to_string(),
        demand_score_bps: vault_quote.demand_score_bps,
        demand_label: World::demand_label(vault_quote.demand_score_bps).to_string(),
        promo_purchase: vault_quote.promo.is_some(),
        promo_available_units: vault_quote.promo_available_units,
        promo: vault_quote.promo.clone(),
        discount_vs_reference_bps,
        preview_float_micro,
        preview_float_percentile_bps: preview_float.percentile_bps,
        preview_float_tier: preview_float.tier,
        preview_float_badges: preview_float.badges,
        preview_wear: preview_instance
            .and_then(|instance| instance.wear.clone())
            .or_else(|| sku.wear.clone()),
        preview_edition: preview_instance
            .and_then(|instance| instance.edition.clone())
            .or_else(|| sku.edition.clone()),
        preview_stickers: preview_instance
            .map(|instance| sticker_previews_for_legal_instance(world, instance))
            .unwrap_or_default(),
        delivery_lock_ms: world.purchase_lock_ms(),
        tradable: world.is_sku_tradable(&sku.id),
        offer_count: offer_book.offer_count,
        ask_min_cents: offer_book.ask_min_cents,
        ask_max_cents: offer_book.ask_max_cents,
        offer_depth_units: offer_book.offer_depth_units,
    })
}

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
    Query(query): Query<BTreeMap<String, String>>,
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

/// `GET /api/vault/items/{sku}` — public detail with variants, available
/// unique instances, full quote, viewer quota, price history and recent prints.
///
/// # Errors
///
/// Returns `404 sku_not_found` for unknown SKUs or hidden non-retail-sellable
/// collectibles and souvenir-only stickers (keys remain visible at normal price).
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
    if !world.is_sku_retail_sellable(&sku.id) {
        return Err(sku_not_found(&sku_id));
    }
    let viewer = optional_viewer(&state, &headers, &world);
    let etag = EtagBuilder::new("vault.item_detail")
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
    let available_instances = world.vault_available_offer_instances(&sku.id);
    let preview_instance = available_instances.first();
    let offer_book = world
        .vault_offer_book(&sku.id, viewer.as_deref())
        .map_err(ApiError::from)?;
    let books = TopOfBookSnapshot::new(&world.market, viewer.as_deref());
    let item = summary_for(
        index,
        &world,
        sku,
        viewer.as_deref(),
        &books,
        preview_instance,
    )?;
    let quote = sku_quote(&world, &sku.id, viewer.as_deref()).map_err(ApiError::from)?;
    let description = index
        .base(sku.base_id.as_str())
        .and_then(|base| base.description.clone());
    let mut variants = Vec::new();
    for variant in state
        .catalog
        .skus
        .iter()
        .filter(|v| v.base_id == sku.base_id && world.is_sku_retail_sellable(&v.id))
    {
        let vq = sku_quote(&world, &variant.id, viewer.as_deref()).map_err(ApiError::from)?;
        variants.push(VaultVariantSummary {
            sku: variant.id.clone(),
            name: variant.display_name.clone(),
            wear: variant.wear.clone(),
            edition: variant.edition.clone(),
            image: variant.image.clone(),
            sale_cents: vq.sale_cents,
            buyback_cents: vq.buyback_cents,
            stock_units: vq.stock_units,
            intake_state: vq.intake_state.as_str().to_string(),
        });
    }
    variants.sort_by(|a, b| a.sku.cmp(&b.sku));
    let mut instances = Vec::new();
    let meta = world.catalog.sku(&sku.id);
    let mut offer_by_instance: BTreeMap<&str, &engine::vault::VaultOfferSummary> = BTreeMap::new();
    for offer in &offer_book.offers {
        if let Some(instance_id) = offer.instance_id.as_deref() {
            offer_by_instance.insert(instance_id, offer);
        }
    }
    for instance in available_instances.iter().take(MAX_VAULT_OFFERS) {
        let iq = engine::vault::instance_quote(&world, instance, viewer.as_deref())
            .map_err(ApiError::from)?;
        let offer = offer_by_instance.get(instance.id.as_str()).copied();
        let offer_id = offer.map_or_else(
            || vault_offer_id_for_instance(&instance.id),
            |offer| offer.offer_id,
        );
        let slot_id = offer.map_or(offer_id, |offer| offer.slot_id);
        let level = offer.map_or(1_u32, |offer| offer.level);
        let available_qty = offer.map_or(1, |offer| offer.available_qty);
        let owner_actor_id = offer.map_or_else(
            || engine::vault::HOUSE_RETAIL_ACTOR.to_string(),
            |offer| offer.owner_actor_id.clone(),
        );
        let owner_label = offer.map_or_else(
            || engine::economy::public_actor_label(&world, engine::vault::HOUSE_RETAIL_ACTOR),
            |offer| offer.owner_label.clone(),
        );
        let source = offer.map_or_else(
            || engine::vault::VAULT_OFFER_SOURCE.to_string(),
            |offer| offer.source.clone(),
        );
        let raw_float = Some(instance.float_micro);
        let float_view =
            FloatViewFields::for_sku(raw_float, meta, sku.min_float_micro, sku.max_float_micro);
        let sticker_slots = engine::items::stickers::sticker_slots_for_instance(&world, instance);
        let sticker_slots_used = engine::items::stickers::sticker_slots_used(&world, instance);
        let legal_stickers: Vec<engine::inventory::AppliedSticker> =
            engine::items::stickers::legal_stickers(&world, instance)
                .into_iter()
                .cloned()
                .collect();
        instances.push(VaultInstanceSummary {
            id: instance.id.clone(),
            float_micro: float_view.display_float_micro(raw_float),
            floatless: float_view.floatless,
            min_float_micro: sku.min_float_micro,
            max_float_micro: sku.max_float_micro,
            float_percentile_bps: float_view.percentile_bps,
            float_tier: float_view.tier,
            float_badges: float_view.badges,
            wear: instance.wear.clone(),
            edition: instance.edition.clone(),
            pattern_seed: if float_view.floatless {
                None
            } else {
                instance.pattern_seed
            },
            pattern_label: if float_view.floatless {
                None
            } else {
                instance.pattern_label.clone()
            },
            pattern_tier: if float_view.floatless {
                None
            } else {
                instance.pattern_tier.clone()
            },
            stickers: legal_stickers,
            sticker_previews: sticker_previews_for_legal_instance(&world, instance),
            sticker_slots,
            sticker_slots_free: sticker_slots.saturating_sub(sticker_slots_used),
            provenance: instance.provenance.clone(),
            sale_cents: iq.sale_cents,
            buyback_cents: iq.buyback_cents,
            promo_id: iq.promo_id,
            offer_id,
            slot_id,
            level,
            price_cents: iq.sale_cents,
            available_qty,
            owner_actor_id,
            owner_label,
            source,
            executable: true,
            generation: offer_book.generation,
            revision: offer_book.revision,
            issued_tick: offer_book.issued_tick,
            expires_tick: offer_book.expires_tick,
            ttl_ticks: offer_book.ttl_ticks,
            expires_at_ms: offer_book.expires_at_ms,
        });
    }
    instances.sort_by(|a, b| a.id.cmp(&b.id));
    let viewer_quota = viewer.as_ref().map(|id| world.vault_quota_limits(id));
    let history = world
        .vault
        .skus
        .get(&sku.id)
        .map(|state| state.price_history.clone())
        .unwrap_or_default();
    let recent_trades = world
        .tape_query(&TapeFilter {
            sku: Some(sku.id.clone()),
            limit: 10,
            ..TapeFilter::default()
        })
        .items;
    Ok(with_cache_headers(
        Json(VaultItemDetail {
            item,
            description,
            variants,
            instances,
            quote,
            quota: viewer_quota,
            history,
            recent_trades,
            offers: offer_book.offers,
            offers_truncated: offer_book.offers_truncated,
            ask_levels: offer_book.ask_levels,
            bid_levels: offer_book.bid_levels,
            offer_generation: offer_book.generation,
            offer_revision: offer_book.revision,
            offer_issued_tick: offer_book.issued_tick,
            offer_expires_tick: offer_book.expires_tick,
            offer_expires_at_ms: offer_book.expires_at_ms,
            offer_ttl_ticks: offer_book.ttl_ticks,
            offer_source: offer_book.source,
            buyback_depth_units: offer_book.buyback_depth_units,
            revision: world.revision,
            world_time_ms: world.world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}

/// `GET /api/vault/intake` — public category/SKU intake summaries plus the
/// viewer's rolling quota reset time when authenticated. SKU rows are
/// paginated (`page`, `per_page` default 100, max 500) and can be filtered by
/// `category` or a bounded comma-separated `skus` list (max 100).
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed query parameters or an invalid
/// `skus` list.
#[allow(clippy::too_many_lines)]
pub async fn intake(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<VaultIntakeResponse>, ApiError> {
    let page_request = crate::routes::pagination::parse_page_request(&query, 100, 500)?;
    let page = page_request.page;
    let per_page = page_request.limit;
    let category = query
        .get("category")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let sku_filter = match query.get("skus") {
        Some(raw) => Some(
            crate::routes::catalog::parse_sku_list(raw)?
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>(),
        ),
        None => None,
    };
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let status_map = world.vault_all_category_statuses();
    let categories = status_map
        .values()
        .cloned()
        .map(|status| {
            let name = state
                .catalog
                .categories
                .iter()
                .find(|category| category.id == status.category)
                .map_or_else(|| status.category.clone(), |category| category.name.clone());
            VaultCategorySummary { name, status }
        })
        .collect::<Vec<_>>();
    let mut matching: Vec<&Sku> = state
        .catalog
        .skus
        .iter()
        .filter(|sku| {
            world.is_sku_tradable(&sku.id)
                && category
                    .as_ref()
                    .is_none_or(|category| &sku.category == category)
                && sku_filter
                    .as_ref()
                    .is_none_or(|filter| filter.contains(sku.id.as_str()))
        })
        .collect();
    matching.sort_by(|a, b| a.id.cmp(&b.id));
    let total = matching.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let start = page_request.offset.min(total);
    let end = start.saturating_add(per_page).min(total);
    let next_cursor = (end < total).then(|| crate::routes::pagination::encode_offset_cursor(end));
    let mut items = Vec::with_capacity(end.saturating_sub(start));
    for sku in matching.into_iter().skip(start).take(end - start) {
        let stock = world.vault_stock_units(&sku.id);
        let sku_state = world.vault_effective_sku_state(&sku.id);
        let days = world.vault_days_of_supply_ref(&sku.id, &sku_state);
        let category_state = status_map
            .get(&sku.category)
            .map_or(IntakeState::Open, |status| status.state);
        items.push(VaultIntakeSkuSummary {
            sku: sku.id.clone(),
            category: sku.category.clone(),
            stock_units: stock,
            target_units_micro: world.vault_target_units_micro(&sku.id),
            soft_cap_units: world.vault_soft_cap_units(&sku.id),
            hard_cap_units: world.vault_hard_cap_units(&sku.id),
            intake_state: sku_state.intake_state.as_str().to_string(),
            category_state: category_state.as_str().to_string(),
            demand_score_bps: sku_state.demand_bps,
            demand_label: World::demand_label(sku_state.demand_bps).to_string(),
            days_of_supply: days,
        });
    }
    let user_quota = viewer
        .as_ref()
        .map(|profile| world.vault_quota_limits(profile));
    let quota_reset_at_ms = user_quota.as_ref().and_then(|quota| quota.reset_at_ms);
    let window_ms = i64::try_from(world.rules.vault.intake.quota.window_ms)
        .unwrap_or(86_400_000)
        .max(1);
    Ok(Json(VaultIntakeResponse {
        categories,
        items,
        total,
        page,
        per_page,
        total_pages,
        next_cursor,
        user_quota,
        quota_reset_at_ms,
        window_ms,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}
