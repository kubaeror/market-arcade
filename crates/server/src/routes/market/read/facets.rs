//! Public Market facets and order-profile read handlers.

use std::collections::BTreeMap;

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::dto::market::{
    FacetCategory, FacetOptionCount, FacetRarity, MarketFacetsResponse, MarketOrderProfileResponse,
    MarketRfqConfigView, MarketStreamConfigView,
};
use crate::http_cache::{CacheMeta, body_etag, not_modified, with_cache_headers};
use crate::state::AppState;

fn humanize_tag_value(value: &str) -> String {
    value
        .split('_')
        .filter(|token| !token.is_empty())
        .map(|token| {
            if token.chars().all(|ch| ch.is_ascii_digit()) {
                token.to_string()
            } else {
                let mut chars = token.chars();
                chars.next().map_or_else(String::new, |first| {
                    let mut word = first.to_ascii_uppercase().to_string();
                    word.push_str(&chars.as_str().to_ascii_lowercase());
                    word
                })
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn sorted_facet_options(counts: BTreeMap<&str, usize>) -> Vec<FacetOptionCount> {
    let mut options: Vec<FacetOptionCount> = counts
        .into_iter()
        .map(|(id, count)| FacetOptionCount {
            id: id.to_string(),
            name: humanize_tag_value(id),
            count,
        })
        .collect();
    options.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));
    options
}

pub(crate) fn order_profile_response(world: &engine::world::World) -> MarketOrderProfileResponse {
    let sim = &world.rules.simulation;
    let profile = &sim.order_profile;
    let rfq = &sim.rfq;
    let stream = &sim.stream;
    MarketOrderProfileResponse {
        advanced_orders_enabled: profile.advanced_orders_enabled,
        pegged_orders_enabled: profile.pegged_orders_enabled,
        stop_orders_enabled: profile.stop_orders_enabled,
        trailing_stop_enabled: profile.trailing_stop_enabled,
        maker_fee_bps: profile.maker_fee_bps,
        taker_fee_bps: profile.taker_fee_bps,
        maker_rebate_bps: profile.maker_rebate_bps,
        latency_ticks: profile.latency_ticks,
        max_latency_ticks: profile.max_latency_ticks,
        max_working_orders_per_agent: profile.max_working_orders_per_agent,
        max_queue_depth_per_level: profile.max_queue_depth_per_level,
        queue_ttl_ticks: profile.queue_ttl_ticks,
        trade_hold_profile: profile.trade_hold_profile.clone(),
        trade_hold_ms: u64::try_from(world.purchase_lock_ms().max(1)).unwrap_or(1_800_000),
        max_pegged_offset_bps: profile.max_pegged_offset_bps,
        max_stop_slippage_bps: profile.max_stop_slippage_bps,
        trigger_check_interval_ticks: profile.trigger_check_interval_ticks,
        rfq_enabled: rfq.enabled,
        stream_enabled: stream.enabled,
        rfq: MarketRfqConfigView {
            max_open_requests_per_agent: rfq.max_open_requests_per_agent,
            request_ttl_ticks: rfq.request_ttl_ticks,
            min_quote_size_units: rfq.min_quote_size_units,
            max_quote_size_units: rfq.max_quote_size_units,
            max_quotes_per_request: rfq.max_quotes_per_request,
            price_improvement_cap_bps: rfq.price_improvement_cap_bps,
            exposure_cap_cents: rfq.exposure_cap_cents,
        },
        stream: MarketStreamConfigView {
            max_queue_events: stream.max_queue_events,
            event_ttl_ticks: stream.event_ttl_ticks,
            max_events_per_tick: stream.max_events_per_tick,
            heartbeat_ticks: stream.heartbeat_ticks,
        },
    }
}

/// `GET /api/market/order-profile` — public T38/T39 feature flags, fee and
/// trade-hold profile configuration.
pub async fn order_profile(State(state): State<AppState>) -> Json<MarketOrderProfileResponse> {
    let world = state.world.lock().await;
    Json(order_profile_response(&world))
}

/// `GET /api/market/facets` — public filter vocabulary derived from catalog.
/// Returns a strong `ETag` and `304 Not Modified` for matching
/// `If-None-Match` requests.
#[allow(clippy::too_many_lines)]
pub async fn facets(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let catalog = &state.catalog;
    let mut category_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut rarity_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut wear_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut edition_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut collection_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut sticker_type_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut sticker_effect_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut tournament_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut team_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let world = state.world.lock().await;
    let mut total_skus = 0usize;
    let base_collection: BTreeMap<&str, Option<&str>> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base.collection.as_deref()))
        .collect();
    for sku in &catalog.skus {
        if !world.is_sku_tradable(&sku.id) {
            continue;
        }
        total_skus += 1;
        *category_counts.entry(sku.category.as_str()).or_insert(0) += 1;
        *rarity_counts.entry(sku.rarity.as_str()).or_insert(0) += 1;
        if let Some(wear) = sku.wear.as_deref() {
            *wear_counts.entry(wear).or_insert(0) += 1;
        }
        if let Some(edition) = sku.edition.as_deref() {
            *edition_counts.entry(edition).or_insert(0) += 1;
        }
        if let Some(Some(collection)) = base_collection.get(sku.base_id.as_str()) {
            *collection_counts.entry(collection).or_insert(0) += 1;
        }
        for tag in &sku.tags {
            if let Some(value) = tag.strip_prefix("sticker_type:") {
                *sticker_type_counts.entry(value).or_insert(0) += 1;
            } else if let Some(value) = tag.strip_prefix("effect:") {
                *sticker_effect_counts.entry(value).or_insert(0) += 1;
            } else if let Some(value) = tag.strip_prefix("tournament:") {
                *tournament_counts.entry(value).or_insert(0) += 1;
            } else if let Some(value) = tag.strip_prefix("team:") {
                *team_counts.entry(value).or_insert(0) += 1;
            }
        }
    }
    let categories = catalog
        .categories
        .iter()
        .map(|category| FacetCategory {
            id: category.id.clone(),
            name: category.name.clone(),
            slug: category.slug.clone(),
            order: category.order,
            count: category_counts
                .get(category.id.as_str())
                .copied()
                .unwrap_or(0),
        })
        .collect();
    let rarities = catalog
        .rarities
        .iter()
        .map(|rarity| FacetRarity {
            id: rarity.id.clone(),
            name: rarity.name.clone(),
            color: rarity.color.clone(),
            tier: rarity.tier,
            count: rarity_counts.get(rarity.id.as_str()).copied().unwrap_or(0),
        })
        .collect();
    let collections = catalog
        .collections
        .iter()
        .map(|collection| FacetOptionCount {
            id: collection.id.clone(),
            name: collection.name.clone(),
            count: collection_counts
                .get(collection.id.as_str())
                .copied()
                .unwrap_or(0),
        })
        .collect();
    let wear_labels = [
        ("fn", "Factory New"),
        ("mw", "Minimal Wear"),
        ("ft", "Field-Tested"),
        ("ww", "Well-Worn"),
        ("bs", "Battle-Scarred"),
    ];
    let wears = wear_labels
        .into_iter()
        .map(|(id, name)| FacetOptionCount {
            id: id.to_string(),
            name: name.to_string(),
            count: wear_counts.get(id).copied().unwrap_or(0),
        })
        .collect();
    let edition_labels = [
        ("normal", "Normal"),
        ("stattrak", "StatTrak™"),
        ("souvenir", "Souvenir"),
    ];
    let editions = edition_labels
        .into_iter()
        .map(|(id, name)| FacetOptionCount {
            id: id.to_string(),
            name: name.to_string(),
            count: edition_counts.get(id).copied().unwrap_or(0),
        })
        .collect();
    let response = MarketFacetsResponse {
        categories,
        rarities,
        collections,
        wears,
        editions,
        sticker_types: sorted_facet_options(sticker_type_counts),
        sticker_effects: sorted_facet_options(sticker_effect_counts),
        tournaments: sorted_facet_options(tournament_counts),
        teams: sorted_facet_options(team_counts),
        total_skus,
        catalog_version: catalog.catalog_version.clone(),
    };
    let body = match serde_json::to_vec(&response) {
        Ok(body) => body,
        Err(err) => {
            tracing::error!(?err, "failed to encode market facets");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let cache = CacheMeta::public(body_etag(&body));
    if let Some(response) = not_modified(&headers, &cache) {
        return response;
    }
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    with_cache_headers(response, &cache)
}
