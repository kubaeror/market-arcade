//! Market buy/sell action helpers.

use domain::enums::TradePlatform;
use engine::market::requests::OrderRequest;
use engine::world::World;

pub(in crate::harness::agent) fn market_trade(world: &mut World, profile: &str, now_ms: i64) {
    let mut candidates: Vec<String> = world.bots.hot_skus.clone();
    if candidates.is_empty() {
        candidates = world
            .catalog
            .skus
            .keys()
            .filter(|sku| !world.catalog.sku(sku).is_some_and(|m| m.stackable))
            .take(24)
            .cloned()
            .collect();
    }
    for sku in candidates {
        let Ok(book) = world.order_book(&sku, Some(profile), 5) else {
            continue;
        };
        if book.asks.is_empty() {
            continue;
        }
        let preview_request = OrderRequest {
            kind: "market".to_string(),
            side: "buy".to_string(),
            sku: sku.clone(),
            qty: 1,
            ..OrderRequest::default()
        };
        let Ok(preview) = world.preview_order(profile, &preview_request) else {
            continue;
        };
        let Some(confirm) = preview.confirm_price_cents else {
            continue;
        };
        if preview.escrow_required_cents > world.owner_available_cash(profile) {
            continue;
        }
        let request = OrderRequest {
            max_price_per_unit_cents: Some(confirm),
            ..preview_request
        };
        let _ = world.place_order(profile, &request, now_ms);
        return;
    }
}

pub(in crate::harness::agent) fn market_sell_if_unlocked(
    world: &mut World,
    profile: &str,
    now_ms: i64,
) {
    let mut candidates: Vec<String> = world.bots.hot_skus.clone();
    candidates.extend(world.catalog.skus.keys().cloned());
    for sku in candidates {
        let stackable = world.catalog.sku(&sku).is_some_and(|meta| meta.stackable);
        if world.available_units_for(TradePlatform::Market, profile, &sku, stackable) == 0 {
            continue;
        }
        let preview_request = OrderRequest {
            kind: "market".to_string(),
            side: "sell".to_string(),
            sku: sku.clone(),
            qty: 1,
            ..OrderRequest::default()
        };
        let Ok(preview) = world.preview_order(profile, &preview_request) else {
            continue;
        };
        let Some(confirm) = preview.confirm_price_cents else {
            continue;
        };
        if preview.immediate_fill_qty == 0 {
            continue;
        }
        let request = OrderRequest {
            min_price_per_unit_cents: Some(confirm),
            ..preview_request
        };
        if world.place_order(profile, &request, now_ms).is_ok() {
            return;
        }
    }
}
