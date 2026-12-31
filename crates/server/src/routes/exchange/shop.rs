//! Vault Shop trade routes: public tradable shop catalog, read-only preview
//! and idempotent atomic execute.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use engine::exchange::{
    ShopCatalogQuery, ShopCatalogSort, ShopTradePreview, ShopTradeRequest, ShopTradeResult,
    query_shop_catalog,
};
use engine::world::World;
use serde::Deserialize;

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, query_bool, query_i64,
    verified_owner,
};
use crate::routes::pagination::{MAX_FILTER_QUERY_BYTES, QueryParamSource, parse_filter_query};
use crate::state::AppState;

const SHOP_EXECUTE_SCOPE: &str = "exchange.shop_trade.execute";

#[derive(Debug, Deserialize)]
pub struct ShopItemsQuery {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub categories: Option<String>,
    #[serde(default)]
    pub collection: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub edition: Option<String>,
    #[serde(default)]
    pub in_stock: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub max_price_cents: Option<String>,
    #[serde(default)]
    pub min_discount_bps: Option<String>,
    #[serde(default)]
    pub min_price_cents: Option<String>,
    #[serde(default)]
    pub only_promo: Option<String>,
    #[serde(default)]
    pub only_sale: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub per_page: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub rarity: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub wear: Option<String>,
}

impl QueryParamSource for ShopItemsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "category" => self.category.as_deref(),
            "categories" => self.categories.as_deref(),
            "collection" => self.collection.as_deref(),
            "cursor" => self.cursor.as_deref(),
            "edition" => self.edition.as_deref(),
            "in_stock" => self.in_stock.as_deref(),
            "limit" => self.limit.as_deref(),
            "max_price_cents" => self.max_price_cents.as_deref(),
            "min_discount_bps" => self.min_discount_bps.as_deref(),
            "min_price_cents" => self.min_price_cents.as_deref(),
            "only_promo" => self.only_promo.as_deref(),
            "only_sale" => self.only_sale.as_deref(),
            "page" => self.page.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "q" => self.q.as_deref(),
            "rarity" => self.rarity.as_deref(),
            "search" => self.search.as_deref(),
            "sort" => self.sort.as_deref(),
            "wear" => self.wear.as_deref(),
            _ => None,
        }
    }
}

fn non_negative<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
) -> Result<Option<i64>, ApiError> {
    let Some(value) = query_i64(query, key)? else {
        return Ok(None);
    };
    if value < 0 {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("`{key}` must not be negative"),
        ));
    }
    Ok(Some(value))
}

fn parse_categories(state: &AppState, query: &ShopItemsQuery) -> Result<Vec<String>, ApiError> {
    let mut categories: Vec<String> = Vec::new();
    let mut push = |raw: &str| -> Result<(), ApiError> {
        let raw_value = raw.trim();
        if raw_value.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_request",
                "categories contains an empty category",
            ));
        }
        let value = raw_value.to_ascii_lowercase();
        if !state
            .catalog
            .categories
            .iter()
            .any(|category| category.id == value)
        {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("unknown category `{raw_value}`"),
            ));
        }
        if !categories.iter().any(|existing| existing == &value) {
            categories.push(value);
        }
        Ok(())
    };
    if let Some(value) = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        push(value)?;
    }
    if let Some(raw) = query.categories.as_deref().map(str::trim)
        && !raw.is_empty()
    {
        for token in raw.split(',') {
            push(token)?;
        }
    }
    Ok(categories)
}

#[allow(clippy::too_many_lines)]
fn parse_shop_query(
    state: &AppState,
    query: &ShopItemsQuery,
) -> Result<ShopCatalogQuery, ApiError> {
    let get = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let sort_raw = get(query.sort.as_deref()).unwrap_or_else(|| "name_asc".to_string());
    let sort = ShopCatalogSort::parse(&sort_raw).ok_or_else(|| {
        ApiError::bad_request("invalid_sort", format!("unknown shop sort `{sort_raw}`"))
    })?;
    let wear = get(query.wear.as_deref()).map(|value| value.to_ascii_lowercase());
    if let Some(wear) = &wear
        && !matches!(wear.as_str(), "fn" | "mw" | "ft" | "ww" | "bs")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("unknown wear `{wear}`"),
        ));
    }
    let edition = get(query.edition.as_deref()).map(|value| value.to_ascii_lowercase());
    if let Some(edition) = &edition
        && !matches!(edition.as_str(), "normal" | "stattrak" | "souvenir")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("unknown edition `{edition}`"),
        ));
    }
    let min_price_cents = non_negative(query, "min_price_cents")?;
    let max_price_cents = non_negative(query, "max_price_cents")?;
    if let (Some(min), Some(max)) = (min_price_cents, max_price_cents)
        && min > max
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`min_price_cents` must not exceed `max_price_cents`",
        ));
    }
    let min_discount_bps = non_negative(query, "min_discount_bps")?;
    let search_key = parse_filter_query(query, "search", MAX_FILTER_QUERY_BYTES)?;
    let query_alias = parse_filter_query(query, "q", MAX_FILTER_QUERY_BYTES)?;
    let search = search_key.or(query_alias);
    let page_request = crate::routes::pagination::parse_page_request(query, 24, 60)?;
    let page = page_request.page;
    let per_page = page_request.limit;
    Ok(ShopCatalogQuery {
        search,
        categories: parse_categories(state, query)?,
        rarity: parse_filter_query(query, "rarity", MAX_FILTER_QUERY_BYTES)?
            .map(|value| value.to_ascii_lowercase()),
        collection: parse_filter_query(query, "collection", MAX_FILTER_QUERY_BYTES)?,
        wear,
        edition,
        only_promo: query_bool(query, "only_promo")? || query_bool(query, "only_sale")?,
        in_stock: query_bool(query, "in_stock")?,
        min_price_cents,
        max_price_cents,
        min_discount_bps,
        sort,
        page,
        per_page,
        offset: Some(page_request.offset),
    })
}

fn shop_list_etag(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
    query: &ShopCatalogQuery,
) -> String {
    let categories = if query.categories.is_empty() {
        None
    } else {
        let mut sorted = query.categories.clone();
        sorted.sort();
        Some(sorted.join(","))
    };
    EtagBuilder::new("exchange.shop_items")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field("viewer", viewer)
        .opt_field("search", query.search.clone())
        .opt_field("categories", categories)
        .opt_field("rarity", query.rarity.clone())
        .opt_field("collection", query.collection.clone())
        .opt_field("wear", query.wear.clone())
        .opt_field("edition", query.edition.clone())
        .bool_field("only_promo", query.only_promo)
        .bool_field("in_stock", query.in_stock)
        .opt_field(
            "min_price_cents",
            query.min_price_cents.map(|value| value.to_string()),
        )
        .opt_field(
            "max_price_cents",
            query.max_price_cents.map(|value| value.to_string()),
        )
        .opt_field(
            "min_discount_bps",
            query.min_discount_bps.map(|value| value.to_string()),
        )
        .field("sort", query.sort.as_str())
        .field("page", query.page.to_string())
        .field("per_page", query.per_page.to_string())
        .field("offset", query.offset.unwrap_or(0).to_string())
        .finish()
}

/// `GET /api/exchange/shop/items` — public optional-session catalog of
/// tradable Vault retail SKUs with promo/stock fields, filters, sorting,
/// facets and pagination.
///
/// # Errors
///
/// Returns `400 invalid_request`/`invalid_sort` for malformed query params.
pub(super) async fn shop_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<ShopItemsQuery>,
) -> Result<Response, ApiError> {
    let parsed = parse_shop_query(&state, &query)?;
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let cache = CacheMeta::optional_viewer(
        shop_list_etag(&state, &world, viewer.as_deref(), &parsed),
        viewer.is_some(),
    );
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let page = query_shop_catalog(&world, viewer.as_deref(), &parsed).map_err(ApiError::from)?;
    let start = parsed.offset.unwrap_or_else(|| {
        parsed
            .page
            .saturating_sub(1)
            .saturating_mul(parsed.per_page)
    });
    let end = start.saturating_add(page.items.len());
    let next_cursor =
        (end < page.total).then(|| crate::routes::pagination::encode_offset_cursor(end));
    let mut value = serde_json::to_value(&page).map_err(ApiError::internal)?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| ApiError::internal("shop page did not serialize as object"))?;
    object.insert("limit".to_string(), serde_json::json!(parsed.per_page));
    object.insert("next_cursor".to_string(), serde_json::json!(next_cursor));
    object.insert("revision".to_string(), serde_json::json!(world.revision));
    object.insert(
        "world_time_ms".to_string(),
        serde_json::json!(world.world_time_ms),
    );
    let response = Json(value).into_response();
    Ok(with_cache_headers(response, &cache))
}

/// `POST /api/exchange/shop/preview` — read-only shop trade preview; never
/// stores idempotency entries or mutates state.
///
/// # Errors
///
/// Returns auth/validation/ownership/lock/tradability errors.
pub(super) async fn shop_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ShopTradeRequest>,
) -> Result<Json<RevisionEnvelope<ShopTradePreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = world
        .preview_shop_trade(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

/// `POST /api/exchange/shop/execute` — atomic shop trade execution requiring
/// `X-Idempotency-Key` (scope `exchange.shop_trade.execute`).
///
/// # Errors
///
/// Returns auth, idempotency, conflict, funds, stock, lock, tradability and
/// persistence errors.
#[allow(clippy::too_many_lines)]
pub(super) async fn shop_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ShopTradeRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?.ok_or_else(|| {
        ApiError::bad_request(
            "invalid_request",
            "X-Idempotency-Key header is required for Vault Shop trade execution",
        )
    })?;
    let request_hash = request_hash(&request)?;
    let now = crate::state::now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            SHOP_EXECUTE_SCOPE,
            Some(key.as_str()),
            request_hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .execute_shop_trade(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: ShopTradeResult, revision, world_time_ms| {
                response_value(&RevisionEnvelope {
                    revision,
                    world_time_ms,
                    data: result,
                })
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "exchange_shop_trade");
    }
    Ok(into_http_response(commit))
}
