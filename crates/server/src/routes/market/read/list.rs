//! Market item list helpers: catalog indexing, summary cards, filtering,
//! sorting and the `GET /api/market/items` handler.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use domain::catalog::Sku;
use engine::items::stickers::sticker_previews_for_legal_instance;
use engine::market::{Order, OrderSide};
use engine::valuation::{TopOfBookSnapshot, mul_div_sat};
use engine::vault::{sku_bulk_purchasable, sku_is_floatless_unique};
use engine::world::World;
use serde::Deserialize;

use crate::catalog_index::CatalogIndex;
use crate::dto::market::{MarketItemSummary, MarketItemsResponse};
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::float_view::FloatViewFields;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::{optional_viewer, query_bool, query_i64};
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, QueryParamSource, encode_offset_cursor, parse_filter_query,
    parse_page_request,
};
use crate::state::{AppState, MarketListCoreRow};

#[derive(Debug, Deserialize)]
pub struct MarketListQuery {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub collection: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub edition: Option<String>,
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub float_max_micro: Option<String>,
    #[serde(default)]
    pub float_min_micro: Option<String>,
    #[serde(default)]
    pub has_ask: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub only_discounted: Option<String>,
    #[serde(default)]
    pub only_listed: Option<String>,
    #[serde(default)]
    pub only_with_orders: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub per_page: Option<String>,
    #[serde(default)]
    pub price_max_cents: Option<String>,
    #[serde(default)]
    pub price_min_cents: Option<String>,
    #[serde(default)]
    pub rarity: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub sticker_effect: Option<String>,
    #[serde(default)]
    pub sticker_type: Option<String>,
    #[serde(default)]
    pub team: Option<String>,
    #[serde(default)]
    pub tournament: Option<String>,
    #[serde(default)]
    pub wear: Option<String>,
}

impl QueryParamSource for MarketListQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "category" => self.category.as_deref(),
            "collection" => self.collection.as_deref(),
            "cursor" => self.cursor.as_deref(),
            "edition" => self.edition.as_deref(),
            "effect" => self.effect.as_deref(),
            "float_max_micro" => self.float_max_micro.as_deref(),
            "float_min_micro" => self.float_min_micro.as_deref(),
            "has_ask" => self.has_ask.as_deref(),
            "limit" => self.limit.as_deref(),
            "only_discounted" => self.only_discounted.as_deref(),
            "only_listed" => self.only_listed.as_deref(),
            "only_with_orders" => self.only_with_orders.as_deref(),
            "page" => self.page.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "price_max_cents" => self.price_max_cents.as_deref(),
            "price_min_cents" => self.price_min_cents.as_deref(),
            "rarity" => self.rarity.as_deref(),
            "search" => self.search.as_deref(),
            "sort" => self.sort.as_deref(),
            "sticker_effect" => self.sticker_effect.as_deref(),
            "sticker_type" => self.sticker_type.as_deref(),
            "team" => self.team.as_deref(),
            "tournament" => self.tournament.as_deref(),
            "wear" => self.wear.as_deref(),
            _ => None,
        }
    }
}

/// Precomputes the cheapest open ask order per SKU in one pass over the book.
/// `summary_for` then derives card previews from this map instead of rescanning
/// all orders for every catalog row.
pub(crate) fn cheapest_asks_by_sku(world: &World) -> BTreeMap<&str, &Order> {
    let mut cheapest: BTreeMap<&str, &Order> = BTreeMap::new();
    for order in world.market.orders.values() {
        if order.side != OrderSide::Sell
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.price_cents.is_none()
        {
            continue;
        }
        cheapest
            .entry(order.sku.as_str())
            .and_modify(|current| {
                let better = order
                    .price_cents
                    .cmp(&current.price_cents)
                    .then_with(|| order.seq.cmp(&current.seq))
                    .is_lt();
                if better {
                    *current = order;
                }
            })
            .or_insert(order);
    }
    cheapest
}

#[allow(clippy::too_many_lines)]
pub(crate) fn summary_for(
    index: &CatalogIndex,
    world: &World,
    sku: &Sku,
    viewer: Option<&str>,
    books: &TopOfBookSnapshot,
    cheapest_ask: Option<&Order>,
) -> Result<MarketItemSummary, ApiError> {
    let quote = world
        .quote_with_book(&sku.id, viewer, books)
        .map_err(ApiError::from)?;
    let depth = world
        .market_depth_summary(&sku.id, viewer)
        .map_err(ApiError::from)?;
    let base = index.base(sku.base_id.as_str());
    let rarity = index.rarity(sku.rarity.as_str());
    let category = index.category(sku.category.as_str());
    let collection_id = base.and_then(|item| item.collection.clone());
    let collection_name = collection_id
        .as_deref()
        .and_then(|id| index.collection_name(id))
        .map(str::to_string);
    let discount_vs_reference_bps = quote.best_ask_cents.and_then(|ask| {
        if quote.reference_price_cents > 0 {
            Some(mul_div_sat(
                quote.reference_price_cents.saturating_sub(ask),
                10_000,
                quote.reference_price_cents,
            ))
        } else {
            None
        }
    });
    let preview_instance = cheapest_ask
        .and_then(|order| order.escrow.instance_ids.first())
        .and_then(|instance_id| world.inventory.instances.get(instance_id));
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
    let preview_wear = preview_instance
        .and_then(|instance| instance.wear.clone())
        .or_else(|| sku.wear.clone());
    let preview_edition = preview_instance
        .and_then(|instance| instance.edition.clone())
        .or_else(|| sku.edition.clone());
    let preview_stickers = preview_instance
        .map(|instance| sticker_previews_for_legal_instance(world, instance))
        .unwrap_or_default();
    let sticker_slots = engine::items::stickers::sticker_slots_for_sku(&world.catalog, &sku.id);
    let sticker_slots_used = preview_instance.map_or(0, |instance| {
        engine::items::stickers::sticker_slots_used(world, instance)
    });
    Ok(MarketItemSummary {
        sku: sku.id.clone(),
        base_id: sku.base_id.clone(),
        name: sku.display_name.clone(),
        base_name: base.map_or_else(|| sku.base_id.clone(), |item| item.name.clone()),
        category: sku.category.clone(),
        category_name: category.map_or_else(|| sku.category.clone(), |c| c.name.clone()),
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
        image: sku.image.clone(),
        liquidity_tier: quote.liquidity_tier.clone(),
        tags: sku.tags.clone(),
        provenance_class: sku.provenance_class.clone(),
        provenance_eligible: sku.provenance_eligible,
        min_float_micro: sku.min_float_micro,
        max_float_micro: sku.max_float_micro,
        seed_price_cents: quote.seed_price_cents,
        reference_price_cents: quote.reference_price_cents,
        fvm_cents: quote.fvm_cents,
        confidence_bps: quote.confidence_bps,
        last_price_cents: quote.last_price_cents,
        best_bid_cents: depth.best_bid_cents.or(quote.best_bid_cents),
        best_bid_qty: depth.best_bid_qty,
        best_ask_cents: depth.best_ask_cents.or(quote.best_ask_cents),
        best_ask_qty: depth.best_ask_qty,
        mid_cents: quote.mid_cents,
        spread_bps: quote.spread_bps,
        change_24h_bps: quote.change_24h_bps,
        change_7d_bps: quote.change_7d_bps,
        volume_24h_qty: quote.volume_24h_qty,
        volume_24h_gross_cents: quote.volume_24h_gross_cents,
        sparkline: quote.sparkline,
        discount_vs_reference_bps,
        demand: {
            let demand_bps = world
                .vault
                .skus
                .get(&sku.id)
                .map_or(10_000, |state| state.demand_bps);
            serde_json::json!({
                "score_bps": demand_bps,
                "label": World::demand_label(demand_bps),
            })
        },
        preview_float_micro,
        preview_float_percentile_bps: preview_float.percentile_bps,
        preview_float_tier: preview_float.tier,
        preview_float_badges: preview_float.badges,
        preview_wear,
        preview_edition,
        preview_stickers,
        sticker_slots,
        sticker_slots_free: sticker_slots.saturating_sub(sticker_slots_used),
        delivery_lock_ms: world.purchase_lock_ms(),
        promo_purchase: false,
        bulk_purchasable,
        best_bid_source: depth.best_bid_source,
        best_ask_source: depth.best_ask_source,
        bid_depth_units: depth.bid_depth_units,
        ask_depth_units: depth.ask_depth_units,
        bid_level_count: depth.bid_level_count,
        ask_level_count: depth.ask_level_count,
        offer_count: depth.offer_count,
    })
}

struct MarketListFilters {
    search: Option<String>,
    category: Option<String>,
    rarity: Option<String>,
    collection: Option<String>,
    wear: Option<String>,
    edition: Option<String>,
    sticker_type: Option<String>,
    sticker_effect: Option<String>,
    tournament: Option<String>,
    team: Option<String>,
    min_price: Option<i64>,
    max_price: Option<i64>,
    float_min: Option<i64>,
    float_max: Option<i64>,
    only_discounted: bool,
    only_with_orders: bool,
    only_listed: bool,
    sort: String,
    page: usize,
    per_page: usize,
    offset: usize,
    cursor: Option<String>,
}

/// Normalizes sticker taxonomy filter values to catalog tag vocabulary
/// (`lowercase_ascii_snake`). Case, spaces, hyphens and other separators are
/// folded so `IEM-Rio-2022`, `iem rio 2022` and `iem_rio_2022` match.
fn normalize_taxonomy_value(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut pending_separator = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_separator && !out.is_empty() {
                out.push('_');
            }
            pending_separator = false;
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() {
            pending_separator = true;
        }
    }
    (!out.is_empty()).then_some(out)
}

fn taxonomy_filter(query: &MarketListQuery, key: &str) -> Result<Option<String>, ApiError> {
    if query.query_param(key).is_none() {
        return Ok(None);
    }
    let bounded = parse_filter_query(query, key, MAX_FILTER_QUERY_BYTES)?;
    Ok(Some(
        bounded
            .as_deref()
            .and_then(normalize_taxonomy_value)
            .unwrap_or_default(),
    ))
}

fn parse_list_filters(query: &MarketListQuery) -> Result<MarketListFilters, ApiError> {
    let sort = query
        .sort
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "best_price".to_string());
    let allowed_sort = matches!(
        sort.as_str(),
        "best_price"
            | "price_asc"
            | "price_desc"
            | "biggest_discount"
            | "biggest_spread"
            | "newly_listed"
            | "top_volume"
            | "below_steam"
            | "price_to_steam_asc"
    );
    if !allowed_sort {
        return Err(ApiError::bad_request(
            "invalid_sort",
            format!("unknown sort `{sort}`"),
        ));
    }
    let page_request = parse_page_request(query, 24, 100)?;
    Ok(MarketListFilters {
        search: parse_filter_query(query, "search", MAX_FILTER_QUERY_BYTES)?
            .map(|value| value.to_lowercase()),
        category: parse_filter_query(query, "category", MAX_FILTER_QUERY_BYTES)?,
        rarity: parse_filter_query(query, "rarity", MAX_FILTER_QUERY_BYTES)?,
        collection: parse_filter_query(query, "collection", MAX_FILTER_QUERY_BYTES)?,
        wear: parse_filter_query(query, "wear", MAX_FILTER_QUERY_BYTES)?,
        edition: parse_filter_query(query, "edition", MAX_FILTER_QUERY_BYTES)?,
        sticker_type: taxonomy_filter(query, "sticker_type")?,
        // Presence of the primary key wins even when blank (matches no tag);
        // the `effect` alias is only consulted when `sticker_effect` is absent.
        sticker_effect: taxonomy_filter(query, "sticker_effect")?
            .or(taxonomy_filter(query, "effect")?),
        tournament: taxonomy_filter(query, "tournament")?,
        team: taxonomy_filter(query, "team")?,
        min_price: query_i64(query, "price_min_cents")?,
        max_price: query_i64(query, "price_max_cents")?,
        float_min: query_i64(query, "float_min_micro")?,
        float_max: query_i64(query, "float_max_micro")?,
        only_discounted: query_bool(query, "only_discounted")?,
        only_with_orders: query_bool(query, "only_with_orders")?,
        only_listed: query_bool(query, "only_listed")? || query_bool(query, "has_ask")?,
        sort,
        page: page_request.page,
        per_page: page_request.limit,
        offset: page_request.offset,
        cursor: page_request.cursor,
    })
}

fn etag_for(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
    filters: &MarketListFilters,
) -> String {
    EtagBuilder::new("market.items")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field("viewer", viewer)
        .opt_field("search", filters.search.clone())
        .opt_field("category", filters.category.clone())
        .opt_field("rarity", filters.rarity.clone())
        .opt_field("collection", filters.collection.clone())
        .opt_field("wear", filters.wear.clone())
        .opt_field("edition", filters.edition.clone())
        .opt_field("sticker_type", filters.sticker_type.clone())
        .opt_field("sticker_effect", filters.sticker_effect.clone())
        .opt_field("tournament", filters.tournament.clone())
        .opt_field("team", filters.team.clone())
        .opt_field("min_price", filters.min_price.map(|v| v.to_string()))
        .opt_field("max_price", filters.max_price.map(|v| v.to_string()))
        .opt_field("float_min", filters.float_min.map(|v| v.to_string()))
        .opt_field("float_max", filters.float_max.map(|v| v.to_string()))
        .bool_field("only_discounted", filters.only_discounted)
        .bool_field("only_with_orders", filters.only_with_orders)
        .bool_field("only_listed", filters.only_listed)
        .field("sort", filters.sort.as_str())
        .field("page", filters.page.to_string())
        .field("per_page", filters.per_page.to_string())
        .field("offset", filters.offset.to_string())
        .opt_field("cursor", filters.cursor.clone())
        .finish()
}

fn has_tag(sku: &Sku, prefix: &str, value: &str) -> bool {
    let mut wanted = String::with_capacity(prefix.len() + 1 + value.len());
    wanted.push_str(prefix);
    wanted.push(':');
    wanted.push_str(value);
    sku.tags.iter().any(|tag| tag == &wanted)
}

fn static_filters_match(index: &CatalogIndex, sku: &Sku, filters: &MarketListFilters) -> bool {
    if filters
        .category
        .as_ref()
        .is_some_and(|value| sku.category != *value)
    {
        return false;
    }
    if filters
        .rarity
        .as_ref()
        .is_some_and(|value| sku.rarity != *value)
    {
        return false;
    }
    if filters
        .wear
        .as_ref()
        .is_some_and(|value| sku.wear.as_deref() != Some(value.as_str()))
    {
        return false;
    }
    if filters
        .edition
        .as_ref()
        .is_some_and(|value| sku.edition.as_deref() != Some(value.as_str()))
    {
        return false;
    }
    if let Some(collection) = &filters.collection {
        let sku_collection = index
            .base(sku.base_id.as_str())
            .and_then(|base| base.collection.as_deref());
        if sku_collection != Some(collection.as_str()) {
            return false;
        }
    }
    if filters
        .sticker_type
        .as_deref()
        .is_some_and(|value| !has_tag(sku, "sticker_type", value))
    {
        return false;
    }
    if filters
        .sticker_effect
        .as_deref()
        .is_some_and(|value| !has_tag(sku, "effect", value))
    {
        return false;
    }
    if filters
        .tournament
        .as_deref()
        .is_some_and(|value| !has_tag(sku, "tournament", value))
    {
        return false;
    }
    if filters
        .team
        .as_deref()
        .is_some_and(|value| !has_tag(sku, "team", value))
    {
        return false;
    }
    if let Some(search_term) = &filters.search {
        let base_name = index
            .base(sku.base_id.as_str())
            .map(|base| base.name.to_lowercase())
            .unwrap_or_default();
        let haystack = format!(
            "{} {} {} {}",
            sku.id.to_lowercase(),
            sku.display_name.to_lowercase(),
            sku.base_id.to_lowercase(),
            base_name
        );
        if !haystack.contains(search_term.as_str()) {
            return false;
        }
    }
    if filters.float_min.is_some() || filters.float_max.is_some() {
        let Some(sku_min) = sku.min_float_micro else {
            return false;
        };
        let sku_max = sku.max_float_micro.unwrap_or(sku_min);
        if filters.float_min.is_some_and(|min| sku_max < min) {
            return false;
        }
        if filters.float_max.is_some_and(|max| sku_min > max) {
            return false;
        }
    }
    true
}

struct MarketListRow<'a> {
    sku: &'a Sku,
    listed: i64,
    effective_price: i64,
    reference_price_cents: i64,
    best_bid_cents: Option<i64>,
    best_ask_cents: Option<i64>,
    discount_bps: Option<i64>,
    spread_bps: Option<i64>,
    volume_24h_qty: u64,
    volume_24h_gross_cents: i64,
}

impl MarketListRow<'_> {
    fn matches_summary_filters(&self, filters: &MarketListFilters) -> bool {
        if filters
            .min_price
            .is_some_and(|min| self.effective_price < min)
            || filters
                .max_price
                .is_some_and(|max| self.effective_price > max)
        {
            return false;
        }
        if filters.only_discounted && self.discount_bps.is_none_or(|discount| discount <= 0) {
            return false;
        }
        if matches!(filters.sort.as_str(), "biggest_discount" | "below_steam")
            && self.discount_bps.is_none_or(|discount| discount <= 0)
        {
            return false;
        }
        if filters.only_with_orders
            && self.best_bid_cents.is_none()
            && self.best_ask_cents.is_none()
        {
            return false;
        }
        if filters.only_listed && self.best_ask_cents.is_none() {
            return false;
        }
        true
    }
}

fn sort_market_rows(rows: &mut [MarketListRow<'_>], sort: &str) {
    rows.sort_by(|a, b| {
        let ordering = match sort {
            "best_price" | "price_asc" => a.effective_price.cmp(&b.effective_price),
            "price_desc" => b.effective_price.cmp(&a.effective_price),
            "biggest_discount" => b
                .discount_bps
                .unwrap_or(i64::MIN)
                .cmp(&a.discount_bps.unwrap_or(i64::MIN)),
            "biggest_spread" => b
                .spread_bps
                .unwrap_or(i64::MIN)
                .cmp(&a.spread_bps.unwrap_or(i64::MIN)),
            "newly_listed" => b.listed.cmp(&a.listed),
            "top_volume" => b
                .volume_24h_gross_cents
                .cmp(&a.volume_24h_gross_cents)
                .then_with(|| b.volume_24h_qty.cmp(&a.volume_24h_qty)),
            "below_steam" => b
                .discount_bps
                .unwrap_or(i64::MIN)
                .cmp(&a.discount_bps.unwrap_or(i64::MIN))
                .then_with(|| b.best_ask_cents.is_some().cmp(&a.best_ask_cents.is_some())),
            "price_to_steam_asc" => {
                let lhs =
                    i128::from(a.effective_price) * i128::from(b.reference_price_cents.max(1));
                let rhs =
                    i128::from(b.effective_price) * i128::from(a.reference_price_cents.max(1));
                lhs.cmp(&rhs)
            }
            _ => std::cmp::Ordering::Equal,
        };
        ordering.then_with(|| a.sku.id.cmp(&b.sku.id))
    });
}

pub(crate) fn newest_listed_by_sku(world: &World) -> BTreeMap<&str, i64> {
    let mut map: BTreeMap<&str, i64> = BTreeMap::new();
    for order in world.market.orders.values() {
        if !order.status.is_open() || order.kind != engine::market::OrderKind::Limit {
            continue;
        }
        let entry = map.entry(order.sku.as_str()).or_insert(i64::MIN);
        *entry = (*entry).max(order.created_at_ms);
    }
    map
}

/// `GET /api/market/items` — public, server-side search/filter/sort/paginate.
///
/// # Errors
///
/// Returns structured `400 invalid_request` / `invalid_sort` for bad query
/// parameters.
#[allow(clippy::too_many_lines)]
pub(crate) async fn list_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<MarketListQuery>,
) -> Result<Response, ApiError> {
    let filters = parse_list_filters(&query)?;
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let cache = CacheMeta::optional_viewer(
        etag_for(&state, &world, viewer.as_deref(), &filters),
        viewer.is_some(),
    );
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let cached_core = {
        let cache = state
            .market_list_core_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        cache.get(world.revision, viewer.as_deref())
    };
    let core_rows = if let Some(rows) = cached_core {
        rows
    } else {
        let books = TopOfBookSnapshot::new(&world.market, viewer.as_deref());
        let newest_listed = newest_listed_by_sku(&world);
        let mut rows = Vec::with_capacity(state.catalog.skus.len());
        for (sku_index, sku) in state.catalog.skus.iter().enumerate() {
            if !world.is_sku_tradable(&sku.id) {
                continue;
            }
            let lite = world
                .quote_price_core_with_book(&sku.id, viewer.as_deref(), &books)
                .map_err(ApiError::from)?;
            let best_bid_cents = lite.best_bid_cents;
            let best_ask_cents = lite.best_ask_cents;
            let reference_price_cents = lite.reference_price_cents;
            let discount_bps = best_ask_cents.and_then(|ask| {
                if reference_price_cents > 0 {
                    Some(mul_div_sat(
                        reference_price_cents.saturating_sub(ask),
                        10_000,
                        reference_price_cents,
                    ))
                } else {
                    None
                }
            });
            let (_, spread_bps) = engine::market::mid_and_spread(best_bid_cents, best_ask_cents);
            rows.push(MarketListCoreRow {
                sku_index,
                listed: newest_listed
                    .get(sku.id.as_str())
                    .copied()
                    .unwrap_or(i64::MIN),
                effective_price: best_ask_cents.unwrap_or(reference_price_cents),
                reference_price_cents,
                best_bid_cents,
                best_ask_cents,
                discount_bps,
                spread_bps,
                volume_24h_qty: lite.volume_24h_qty,
                volume_24h_gross_cents: lite.volume_24h_gross_cents,
            });
        }
        let rows = std::sync::Arc::new(rows);
        state
            .market_list_core_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                world.revision,
                viewer.as_deref(),
                std::sync::Arc::clone(&rows),
            );
        rows
    };
    let index = state.catalog_lookup();
    let books = TopOfBookSnapshot::new(&world.market, viewer.as_deref());
    let mut rows: Vec<MarketListRow<'_>> = Vec::with_capacity(core_rows.len());
    for cached in core_rows.iter() {
        let sku = &state.catalog.skus[cached.sku_index];
        if !static_filters_match(index, sku, &filters) {
            continue;
        }
        let row = MarketListRow {
            sku,
            listed: cached.listed,
            effective_price: cached.effective_price,
            reference_price_cents: cached.reference_price_cents,
            best_bid_cents: cached.best_bid_cents,
            best_ask_cents: cached.best_ask_cents,
            discount_bps: cached.discount_bps,
            spread_bps: cached.spread_bps,
            volume_24h_qty: cached.volume_24h_qty,
            volume_24h_gross_cents: cached.volume_24h_gross_cents,
        };
        if !row.matches_summary_filters(&filters) {
            continue;
        }
        rows.push(row);
    }
    sort_market_rows(&mut rows, &filters.sort);
    let total = rows.len();
    let start = filters.offset.min(total);
    let end = start.saturating_add(filters.per_page).min(total);
    let next_cursor = (end < total).then(|| encode_offset_cursor(end));
    let cheapest_asks = cheapest_asks_by_sku(&world);
    let mut items = Vec::with_capacity(end.saturating_sub(start));
    for row in rows.iter().take(end).skip(start) {
        let cheapest_ask = cheapest_asks.get(row.sku.id.as_str()).copied();
        items.push(summary_for(
            index,
            &world,
            row.sku,
            viewer.as_deref(),
            &books,
            cheapest_ask,
        )?);
    }
    let total_pages = total.div_ceil(filters.per_page).max(1);
    Ok(with_cache_headers(
        Json(MarketItemsResponse {
            items,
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
