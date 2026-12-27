//! `GET /api/exchange/trade/items` — CS.MONEY-style rich trade inventory
//! query with server-side filters, sorting, facets and pagination.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use domain::catalog::Sku;
use engine::exchange::{
    TradeQuery, TradeSelectBudgetRequest, TradeSort, TradeSuggestRequest, query_trade_inventory,
    select_trade_within_budget, suggest_trade_offers,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, query_bool, query_i64, query_u64,
    verified_owner, verified_read_owner,
};
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, encode_offset_cursor, parse_filter_query, parse_page_request,
};
use crate::state::AppState;

fn parse_trade_int(query: &BTreeMap<String, String>, key: &str) -> Result<Option<i64>, ApiError> {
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

fn parse_selection(
    query: &BTreeMap<String, String>,
    single_key: &str,
    list_key: &str,
    allowed: &[&str],
) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |raw: &str| -> Result<(), ApiError> {
        let raw_value = raw.trim();
        if raw_value.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("{single_key} contains an empty value"),
            ));
        }
        let value = raw_value.to_ascii_lowercase();
        if !allowed.contains(&value.as_str()) {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("unknown {single_key} `{raw_value}`"),
            ));
        }
        if !out.iter().any(|existing| existing == &value) {
            out.push(value);
        }
        Ok(())
    };
    let mut keys = vec![single_key];
    if list_key != single_key {
        keys.push(list_key);
    }
    for key in keys {
        if let Some(raw) = query.get(key).map(|value| value.trim())
            && !raw.is_empty()
        {
            for token in raw.split(',') {
                push(token)?;
            }
        }
    }
    Ok(out)
}

fn parse_categories(
    query: &BTreeMap<String, String>,
    catalog_skus: &[Sku],
) -> Result<Vec<String>, ApiError> {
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
        if !catalog_skus.iter().any(|sku| sku.category == value) {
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
        .get("category")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        push(value)?;
    }
    if let Some(raw) = query.get("categories").map(|value| value.trim())
        && !raw.is_empty()
    {
        for token in raw.split(',') {
            push(token)?;
        }
    }
    Ok(categories)
}

#[allow(clippy::too_many_lines)]
fn parse_trade_query(
    query: &BTreeMap<String, String>,
    catalog_skus: &[Sku],
) -> Result<TradeQuery, ApiError> {
    let get = |key: &str| {
        query
            .get(key)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let sort_raw = get("sort").unwrap_or_else(|| "default".to_string());
    let sort = TradeSort::parse(&sort_raw).ok_or_else(|| {
        ApiError::bad_request("invalid_request", format!("unknown sort `{sort_raw}`"))
    })?;
    let lock_raw =
        get("lock").map_or_else(|| "any".to_string(), |value| value.to_ascii_lowercase());
    let mut lock_instant_only = false;
    let mut lock_locked_only = false;
    let parsed_ending = parse_trade_int(query, "ending_within_ms")?;
    if let Some(window) = parsed_ending
        && !(1..=30 * 86_400_000).contains(&window)
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`ending_within_ms` must be within 1..=2592000000",
        ));
    }
    // The ending window only belongs to `lock=ending_soon`; ignore it for
    // other lock modes so a stale URL parameter cannot hide results.
    let ending_within_ms = match lock_raw.as_str() {
        "any" => None,
        "instant" => {
            lock_instant_only = true;
            None
        }
        "locked" => {
            lock_locked_only = true;
            None
        }
        "ending_soon" | "ending-soon" => Some(parsed_ending.unwrap_or(86_400_000)),
        other => {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("unknown lock filter `{other}`"),
            ));
        }
    };
    let categories = parse_categories(query, catalog_skus)?;
    let wears = parse_selection(query, "wear", "wear", &["fn", "mw", "ft", "ww", "bs"])?;
    let editions = parse_selection(
        query,
        "edition",
        "edition",
        &["normal", "stattrak", "souvenir"],
    )?;
    let only_below_steam =
        query_bool(query, "only_below_steam")? || query_bool(query, "below_steam")?;
    let has_stickers = query_bool(query, "has_stickers")?;
    let min_stickers = query_u64(query, "min_stickers")?;
    let float_min_micro = parse_trade_int(query, "float_min_micro")?;
    let float_max_micro = parse_trade_int(query, "float_max_micro")?;
    for (key, value) in [
        ("float_min_micro", float_min_micro),
        ("float_max_micro", float_max_micro),
    ] {
        if let Some(value) = value
            && value > 1_000_000
        {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("`{key}` must be within 0..=1000000"),
            ));
        }
    }
    if let (Some(min), Some(max)) = (float_min_micro, float_max_micro)
        && min > max
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`float_min_micro` must not exceed `float_max_micro`",
        ));
    }
    let min_price_cents = parse_trade_int(query, "min_price_cents")?;
    let max_price_cents = parse_trade_int(query, "max_price_cents")?;
    if let (Some(min), Some(max)) = (min_price_cents, max_price_cents)
        && min > max
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`min_price_cents` must not exceed `max_price_cents`",
        ));
    }
    let min_discount_bps = parse_trade_int(query, "min_discount_bps")?;
    let page_request = parse_page_request(query, 24, 60)?;
    let page = page_request.page;
    let per_page = page_request.limit;
    Ok(TradeQuery {
        search: parse_filter_query(query, "search", MAX_FILTER_QUERY_BYTES)?,
        categories,
        wears,
        editions,
        rarity: parse_filter_query(query, "rarity", MAX_FILTER_QUERY_BYTES)?,
        collection: parse_filter_query(query, "collection", MAX_FILTER_QUERY_BYTES)?,
        pattern_tier: parse_filter_query(query, "pattern_tier", MAX_FILTER_QUERY_BYTES)?,
        min_price_cents,
        max_price_cents,
        min_discount_bps,
        only_below_steam,
        float_min_micro,
        float_max_micro,
        has_stickers,
        min_stickers: min_stickers.map(|value| usize::try_from(value).unwrap_or(usize::MAX)),
        lock_instant_only,
        lock_locked_only,
        ending_within_ms,
        favorite_skus: None,
        sort,
        page,
        per_page,
        offset: Some(page_request.offset),
    })
}

pub(super) async fn trade_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let parsed = parse_trade_query(&query, &state.catalog.skus)?;
    let partner_id = query
        .get("partner")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("trade_desk")
        .to_string();
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let mut parsed = parsed;
    let favorites_only = query_bool(&query, "favorites_only")? || query_bool(&query, "favorites")?;
    if favorites_only {
        let favorites = match viewer.as_deref() {
            Some(profile_id) => world
                .profile_trade_favorites(profile_id)
                .map_err(ApiError::from)?,
            None => Vec::new(),
        };
        parsed.favorite_skus = Some(favorites);
    }
    let partner = engine::exchange::resolve_partner(&world, &partner_id, viewer.as_deref())
        .map_err(ApiError::from)?;
    let start = parsed.offset.unwrap_or_else(|| {
        parsed
            .page
            .saturating_sub(1)
            .saturating_mul(parsed.per_page)
    });
    let page = query_trade_inventory(&world, &partner, viewer.as_deref(), &parsed);
    let info = engine::exchange::partners::partner_info(&world, partner, viewer.as_deref());
    let end = start.saturating_add(page.items.len());
    let next_cursor = (end < page.total).then(|| encode_offset_cursor(end));
    Ok(Json(json!({
        "partner": info,
        "items": page.items,
        "total": page.total,
        "limit": page.per_page,
        "page": page.page,
        "per_page": page.per_page,
        "total_pages": page.total_pages,
        "next_cursor": next_cursor,
        "facets": page.facets,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

/// `POST /api/exchange/trade/suggest` — server-authoritative Trade upgrade
/// suggestions for a give basket + Vault top-up budget. Public; an optional
/// session cookie supplies viewer ownership and Vault balance.
///
/// # Errors
///
/// Returns structured partner/item/validation errors.
pub(super) async fn trade_suggest(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<TradeSuggestRequest>,
) -> Result<Json<RevisionEnvelope<engine::exchange::TradeSuggestResponse>>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let data = suggest_trade_offers(&world, viewer.as_deref(), &request).map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data,
    }))
}

/// `POST /api/exchange/trade/select-budget` — deterministic budget/category
/// capped selection for the partner book (`receive`) or your inventory (`give`).
///
/// # Errors
///
/// Returns structured partner/item/validation errors.
pub(super) async fn trade_select_budget(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<TradeSelectBudgetRequest>,
) -> Result<Json<RevisionEnvelope<engine::exchange::TradeSelectBudgetResponse>>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let data =
        select_trade_within_budget(&world, viewer.as_deref(), &request).map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data,
    }))
}

/// Request body for favoriting a Trade SKU.
#[derive(Debug, Deserialize)]
pub(super) struct TradeFavoriteRequest {
    /// SKU id.
    pub sku: String,
    /// Explicit desired state; omitted toggles.
    #[serde(default)]
    pub favorite: Option<bool>,
}

fn favorites_response(
    world: &engine::world::World,
    items: &[String],
    sku: Option<&str>,
    favorite: Option<bool>,
) -> Value {
    json!({
        "items": items,
        "total": items.len(),
        "sku": sku,
        "favorite": favorite,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })
}

/// `GET /api/exchange/trade/favorites` — requires active session cookie.
///
/// # Errors
///
/// Returns structured auth errors.
pub(super) async fn trade_favorites(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world
        .profile_trade_favorites(&owner)
        .map_err(ApiError::from)?;
    Ok(Json(favorites_response(&world, &items, None, None)))
}

/// `POST /api/exchange/trade/favorites` — toggle/set a Trade favorite SKU.
///
/// # Errors
///
/// Returns structured auth/SKU/persistence errors.
pub(super) async fn toggle_trade_favorite(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<TradeFavoriteRequest>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .set_trade_favorite(&owner, &request.sku, request.favorite)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    let response = {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "trade_favorites");
        let mut body = favorites_response(
            &world,
            &result.items,
            Some(&result.sku),
            Some(result.favorite),
        );
        body["revision"] = json!(revision);
        body["world_time_ms"] = json!(world_time_ms);
        body
    };
    Ok(Json(response))
}
