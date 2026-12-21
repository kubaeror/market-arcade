//! Task 7 Exchange and OTC routes: partners, offer builder/preview/inbox,
//! OTC desk quote/execute/history.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use domain::catalog::Sku;
use engine::exchange::{
    ExchangeOfferRequest, OtcQuoteRequest, TradeQuery, TradeSort, query_trade_inventory,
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
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct DeclineBody {
    #[serde(default)]
    pub reason: Option<String>,
}

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/exchange/partners", get(list_partners))
        .route("/exchange/partners/{id}", get(partner_detail))
        .route("/exchange/trade/items", get(trade_items))
        .route("/exchange/preview", post(preview_offer))
        .route("/exchange/offers", get(list_offers).post(create_offer))
        .route("/exchange/offers/{id}", get(offer_detail))
        .route("/exchange/offers/{id}/accept", post(accept_offer))
        .route("/exchange/offers/{id}/decline", post(decline_offer))
        .route("/exchange/offers/{id}/counter", post(counter_offer))
        .route("/exchange/offers/{id}/cancel", post(cancel_offer))
        .route("/otc/desks", get(list_desks))
        .route("/otc/quote", post(quote_otc))
        .route("/otc/execute", post(execute_otc))
        .route("/otc/history", get(otc_history))
}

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
        let value = raw.trim();
        if value.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("{single_key} contains an empty value"),
            ));
        }
        if !allowed.contains(&value) {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("unknown {single_key} `{value}`"),
            ));
        }
        if !out.iter().any(|existing| existing == value) {
            out.push(value.to_string());
        }
        Ok(())
    };
    let mut keys = vec![single_key];
    if list_key != single_key {
        keys.push(list_key);
    }
    for key in keys {
        if let Some(raw) = query.get(key).map(|value| value.trim()) {
            if !raw.is_empty() {
                for token in raw.split(',') {
                    push(token)?;
                }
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
        let value = raw.trim();
        if value.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_request",
                "categories contains an empty category",
            ));
        }
        if !catalog_skus.iter().any(|sku| sku.category == value) {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("unknown category `{value}`"),
            ));
        }
        if !categories.iter().any(|existing| existing == value) {
            categories.push(value.to_string());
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
    if let Some(raw) = query.get("categories").map(|value| value.trim()) {
        if !raw.is_empty() {
            for token in raw.split(',') {
                push(token)?;
            }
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
    let lock_raw = get("lock")
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "any".to_string());
    let lock_instant_only = match lock_raw.as_str() {
        "any" => false,
        "instant" => true,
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
    let page = usize::try_from(query_u64(query, "page")?.unwrap_or(1).max(1)).unwrap_or(1);
    let per_page =
        usize::try_from(query_u64(query, "per_page")?.unwrap_or(24).clamp(1, 60)).unwrap_or(24);
    Ok(TradeQuery {
        search: get("search").map(|value| value.to_lowercase()),
        categories,
        wears,
        editions,
        rarity: get("rarity"),
        collection: get("collection"),
        pattern_tier: get("pattern_tier"),
        min_price_cents,
        max_price_cents,
        min_discount_bps,
        only_below_steam,
        float_min_micro,
        float_max_micro,
        has_stickers,
        min_stickers: min_stickers.map(|value| usize::try_from(value).unwrap_or(usize::MAX)),
        lock_instant_only,
        sort,
        page,
        per_page,
    })
}

async fn trade_items(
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
    let partner = engine::exchange::resolve_partner(&world, &partner_id, viewer.as_deref())
        .map_err(ApiError::from)?;
    let page = query_trade_inventory(&world, &partner, viewer.as_deref(), &parsed);
    let info = engine::exchange::partners::partner_info(&world, partner, viewer.as_deref());
    Ok(Json(json!({
        "partner": info,
        "items": page.items,
        "total": page.total,
        "page": page.page,
        "per_page": page.per_page,
        "total_pages": page.total_pages,
        "facets": page.facets,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn list_partners(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let items = engine::exchange::list_partners(&world, viewer.as_deref());
    Json(json!({
        "items": items,
        "total": items.len(),
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}

async fn partner_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let partner = engine::exchange::resolve_partner(&world, &id, viewer.as_deref())
        .map_err(ApiError::from)?;
    let inventory = engine::exchange::partner_inventory(&world, &partner);
    let info = engine::exchange::partners::partner_info(&world, partner, viewer.as_deref());
    Ok(Json(json!({
        "partner": info,
        "inventory": inventory,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn preview_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ExchangeOfferRequest>,
) -> Result<Json<RevisionEnvelope<engine::exchange::ExchangePreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_owner(&mut world, &claims)?;
    let preview = world
        .preview_exchange_offer(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

async fn create_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ExchangeOfferRequest>,
) -> Result<Json<RevisionEnvelope<engine::exchange::ExchangeOffer>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .create_exchange_offer(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "exchange_offer");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn list_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let filter = query
        .get("filter")
        .or_else(|| query.get("box"))
        .map(|value| value.trim().to_ascii_lowercase());
    if let Some(filter) = filter.as_deref()
        && !matches!(filter, "all" | "incoming" | "outgoing" | "open")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "filter must be all, incoming, outgoing or open",
        ));
    }
    let items = world.exchange_offers(&owner, filter.as_deref());
    Ok(Json(json!({
        "items": items,
        "total": items.len(),
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn offer_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let offer = world.exchange_offer(&owner, &id).map_err(ApiError::from)?;
    Ok(Json(json!({
        "offer": offer,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn accept_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::exchange::ExchangeOffer>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, mutated, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let before = world.revision;
        let result = world.accept_exchange_offer(&owner, &id, now);
        (
            result,
            world.revision != before,
            world.revision,
            world.world_time_ms,
        )
    };
    let result = match result {
        Ok(result) => result,
        Err(err) => {
            if mutated && let Err(persist_err) = state.persist_world().await {
                tracing::warn!(?persist_err, "failed to persist expired offer transition");
            }
            return Err(err.into());
        }
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "exchange_accept");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn decline_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<DeclineBody>,
) -> Result<Json<RevisionEnvelope<engine::exchange::ExchangeOffer>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let reason = body.reason;
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .decline_exchange_offer(&owner, &id, reason.as_deref())
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "exchange_decline");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn counter_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<ExchangeOfferRequest>,
) -> Result<Json<RevisionEnvelope<engine::exchange::ExchangeOffer>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .counter_exchange_offer(&owner, &id, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "exchange_counter");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn cancel_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::exchange::ExchangeOffer>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .cancel_exchange_offer(&owner, &id)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "exchange_cancel");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn list_desks(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let items = world.otc_desks(viewer.as_deref());
    Json(json!({
        "items": items,
        "total": items.len(),
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}

async fn quote_otc(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<OtcQuoteRequest>,
) -> Result<Json<RevisionEnvelope<engine::exchange::OtcQuote>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let mut world = state.world.lock().await;
    let owner = verified_owner(&mut world, &claims)?;
    let quote = world.quote_otc(&owner, &request).map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: quote,
    }))
}

async fn execute_otc(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<OtcQuoteRequest>,
) -> Result<Json<RevisionEnvelope<engine::exchange::OtcExecution>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let result = world
            .execute_otc(&owner, &request, now)
            .map_err(ApiError::from)?;
        (result, world.revision, world.world_time_ms)
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "otc_execute");
    }
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn otc_history(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let items = world.otc_history(&owner);
    Ok(Json(json!({
        "items": items,
        "total": items.len(),
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}
