//! Task 7 Exchange and OTC routes: partners, offer builder/preview/inbox,
//! OTC desk quote/execute/history.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use engine::exchange::{ExchangeOfferRequest, OtcQuoteRequest};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::exchange::{ExchangeOfferView, OfferInstanceSummary};
use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
    verified_read_owner,
};
use crate::state::AppState;

mod shop;
mod trade;

#[derive(Debug, Deserialize)]
pub struct DeclineBody {
    #[serde(default)]
    pub reason: Option<String>,
}

fn offer_view(
    world: &engine::world::World,
    offer: engine::exchange::ExchangeOffer,
) -> ExchangeOfferView {
    let mut seen: Vec<&str> = Vec::new();
    for id in offer
        .profile_gives_instances
        .iter()
        .chain(offer.profile_receives_instances.iter())
    {
        if !seen.contains(&id.as_str()) {
            seen.push(id.as_str());
        }
    }
    let mut instance_details = Vec::with_capacity(seen.len());
    for id in seen {
        let Some(instance) = world.inventory.instances.get(id) else {
            continue;
        };
        let sku = instance.sku.clone();
        let meta = world.catalog.sku(&sku);
        let display_name = world.catalog.display_name_for_sku(&sku);
        let image = meta
            .map(|meta| meta.image.clone())
            .filter(|value| !value.trim().is_empty());
        let rarity = meta
            .map(|meta| meta.rarity.clone())
            .filter(|value| !value.trim().is_empty());
        let rarity_name = rarity
            .as_deref()
            .and_then(|rarity| world.catalog.rarity_name(rarity))
            .map(str::to_string);
        let rarity_color = rarity
            .as_deref()
            .and_then(|rarity| world.catalog.rarity_color(rarity))
            .map(str::to_string);
        instance_details.push(OfferInstanceSummary {
            instance_id: instance.id.clone(),
            sku,
            display_name,
            image,
            rarity,
            rarity_name,
            rarity_color,
            float_micro: Some(instance.float_micro),
            wear: instance.wear.clone(),
            edition: instance.edition.clone(),
            pattern_tier: instance.pattern_tier.clone(),
            pattern_label: instance.pattern_label.clone(),
        });
    }
    ExchangeOfferView {
        offer,
        instance_details,
    }
}

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/exchange/partners", get(list_partners))
        .route("/exchange/partners/{id}", get(partner_detail))
        .route("/exchange/trade/items", get(trade::trade_items))
        .route("/exchange/trade/suggest", post(trade::trade_suggest))
        .route(
            "/exchange/trade/select-budget",
            post(trade::trade_select_budget),
        )
        .route(
            "/exchange/trade/favorites",
            get(trade::trade_favorites).post(trade::toggle_trade_favorite),
        )
        .route("/exchange/shop/items", get(shop::shop_items))
        .route("/exchange/shop/preview", post(shop::shop_preview))
        .route("/exchange/shop/execute", post(shop::shop_execute))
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

async fn list_partners(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let limit = match crate::routes::market::query_u64(&query, "limit")? {
        Some(0) => {
            return Err(ApiError::bad_request(
                "invalid_request",
                "limit must be at least 1",
            ));
        }
        Some(value) => usize::try_from(value)
            .unwrap_or(engine::exchange::PARTNER_PAGE_MAX_LIMIT)
            .min(engine::exchange::PARTNER_PAGE_MAX_LIMIT),
        None => engine::exchange::PARTNER_PAGE_DEFAULT_LIMIT,
    };
    let search = query
        .get("query")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if search.as_deref().is_some_and(|value| value.len() > 100) {
        return Err(ApiError::bad_request(
            "invalid_request",
            "query must be at most 100 characters",
        ));
    }
    let cursor = query
        .get("cursor")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if cursor.as_deref().is_some_and(|value| value.len() > 160) {
        return Err(ApiError::bad_request(
            "invalid_request",
            "cursor must be at most 160 characters",
        ));
    }
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let page = engine::exchange::list_partners_page(
        &world,
        viewer.as_deref(),
        search.as_deref(),
        Some(limit),
        cursor.as_deref(),
    );
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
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
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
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
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let now = crate::state::now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "exchange.offer.create",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                let offer = world
                    .create_exchange_offer(&owner, &request, now)
                    .map_err(ApiError::from)?;
                Ok(offer_view(world, offer))
            },
            |result, revision, world_time_ms| {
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
        broadcast_market_revision(&state, &world, "exchange_offer");
    }
    Ok(into_http_response(commit))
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
    let items: Vec<_> = world
        .exchange_offers(&owner, filter.as_deref())
        .into_iter()
        .map(|offer| offer_view(&world, offer))
        .collect();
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
        "offer": offer_view(&world, offer),
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn accept_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<ExchangeOfferView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (outcome, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let before = world.revision;
            let result = match world.accept_exchange_offer(&owner, &id, now) {
                Ok(result) => Ok(result),
                Err(err) if world.revision != before => Err(err),
                Err(err) => return Err(err.into()),
            };
            match result {
                Ok(offer) => Ok(Ok(offer_view(world, offer))),
                Err(err) => Ok(Err(err)),
            }
        })
        .await?;
    let result = match outcome {
        Ok(result) => result,
        Err(err) => return Err(err.into()),
    };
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
) -> Result<Json<RevisionEnvelope<ExchangeOfferView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let reason = body.reason;
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let offer = world
                .decline_exchange_offer(&owner, &id, reason.as_deref())
                .map_err(ApiError::from)?;
            Ok(offer_view(world, offer))
        })
        .await?;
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
) -> Result<Json<RevisionEnvelope<ExchangeOfferView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let offer = world
                .counter_exchange_offer(&owner, &id, &request, now)
                .map_err(ApiError::from)?;
            Ok(offer_view(world, offer))
        })
        .await?;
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
) -> Result<Json<RevisionEnvelope<ExchangeOfferView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let offer = world
                .cancel_exchange_offer(&owner, &id)
                .map_err(ApiError::from)?;
            Ok(offer_view(world, offer))
        })
        .await?;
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
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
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
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            world
                .execute_otc(&owner, &request, now)
                .map_err(ApiError::from)
        })
        .await?;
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
