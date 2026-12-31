use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use engine::items::stickers::sticker_previews_for_legal_instance;
use engine::tape::TapeFilter;
use engine::valuation::TopOfBookSnapshot;
use engine::vault::{MAX_VAULT_OFFERS, sku_quote, vault_offer_id_for_instance};

use crate::dto::vault::{VaultInstanceSummary, VaultItemDetail, VaultVariantSummary};
use crate::error::ApiError;
use crate::float_view::FloatViewFields;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::{optional_viewer, sku_not_found};
use crate::state::AppState;

use super::shared::summary_for;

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
